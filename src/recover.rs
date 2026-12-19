//! Recovery for the constructs the tree-sitter grammar rejects but `Code.string_to_quoted/2` accepts.
//!
//! The source is rewritten in place, one token at a time, so that the grammar accepts it. Every
//! rewrite replaces a span with text of the same length, which keeps every offset (lines, columns,
//! comments, blank lines) valid. The original text of each rewritten span is kept by offset, and
//! `ast` reads it back to build the node Elixir builds:
//!
//! - `//` used as a unary operator after another operator (`7 > //?\n`) is read as `+ `, the unary
//!   `+` the grammar takes, and the operator is put back.
//! - `@` used as a bare name before an operator (`@@/x`, the inner `@` is `@` the variable) is read as
//!   `a`, and the name is put back.
//! - `.` in `f.(args)` is read as `_`, so `f_(args)` takes the `do` block the grammar rejects after
//!   an anonymous call (a space would parse `(a, b)` as a block); the call becomes `f.(args)` again.
//! - The brackets of `expr[key: value]` are read as parentheses, a keyword call, and the access is
//!   built again.
//! - `in` at the start of a name (`invalid`) is read as the operator `in` followed by `valid`; the
//!   name is written `__valid` and read back as `invalid`.
//!
//! A rewritten source is used only if it parses without errors.

use std::collections::BTreeMap;
use tree_sitter::{Node, Tree};

/// The original text of each rewritten span, by byte offset of the span.
pub type Swaps = BTreeMap<usize, String>;

/// One rewrite: the offset, the original text and its replacement of the same length.
type Edit = (usize, String, String);

/// Rewrites `src` so that it parses, and returns the rewritten source with the original text of each
/// span it replaced. `None` when no construct is recognised.
pub fn recover(src: &str, tree: &Tree) -> Option<(String, Swaps)> {
    let mut edits = Vec::new();
    collect(tree.root_node(), src, &mut edits);
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|(pos, _, _)| *pos);
    edits.dedup_by_key(|(pos, _, _)| *pos);
    let mut bytes = src.as_bytes().to_vec();
    let mut swaps = Swaps::new();
    for (pos, original, replacement) in edits {
        debug_assert_eq!(original.len(), replacement.len());
        // A zero-width node the grammar inserted (a missing `]`, say) has no text to rewrite.
        if bytes.get(pos..pos + original.len()) != Some(original.as_bytes()) {
            continue;
        }
        bytes[pos..pos + original.len()].copy_from_slice(replacement.as_bytes());
        swaps.insert(pos, original);
    }
    if swaps.is_empty() {
        return None;
    }
    Some((String::from_utf8(bytes).ok()?, swaps))
}

fn collect(n: Node, src: &str, edits: &mut Vec<Edit>) {
    let parent_is_error = n.parent().is_some_and(|p| p.kind() == "ERROR");
    match n.kind() {
        // `f.(args)`: the anonymous call of an identifier.
        "dot" if n.child_by_field_name("right").is_none() => {
            // A name ending in `?` or `!` cannot take the `_` that stands for the dot.
            let left_is_name = n.child_by_field_name("left").is_some_and(|l| {
                l.kind() == "identifier"
                    && src
                        .as_bytes()
                        .get(l.end_byte() - 1)
                        .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
            });
            if let (true, Some(op)) = (left_is_name, n.child_by_field_name("operator")) {
                if src.as_bytes().get(op.end_byte()) == Some(&b'(') {
                    edits.push((op.start_byte(), ".".to_string(), "_".to_string()));
                }
            }
        }
        // `//` as a unary operator after another operator, which the grammar leaves in an error.
        "ERROR" if &src[n.byte_range()] == "//" => {
            edits.push((n.start_byte(), "//".to_string(), "+ ".to_string()));
        }
        // `@` as a bare name before an operator: the `@` just before the operator in the error.
        "operator_identifier" if parent_is_error => {
            if let Some(at) = src[..n.start_byte()]
                .trim_end_matches([' ', '\t'])
                .len()
                .checked_sub(1)
            {
                if src.as_bytes()[at] == b'@' {
                    edits.push((at, "@".to_string(), "a".to_string()));
                }
            }
        }
        // `\\` in a sigil body: the grammar reads the backslash as an escape of what follows, so a
        // sigil such as `~S[:\\]` runs on past its closing delimiter. The pair is read back from the source.
        "sigil" => {
            let start = n
                .child_by_field_name("quoted_start")
                .map_or(n.start_byte(), |d| d.end_byte());
            let end = n
                .child_by_field_name("quoted_end")
                .filter(|e| !e.is_missing())
                .map_or(n.end_byte(), |e| e.start_byte());
            backslash_pairs(src, start, end, edits);
        }
        // A sigil the grammar leaves in an error: its body starts after the sigil name and the opening delimiter.
        "ERROR" if children(n).iter().any(|c| c.kind() == "sigil_name") => {
            let name = children(n)
                .into_iter()
                .find(|c| c.kind() == "sigil_name")
                .expect("checked above");
            backslash_pairs(src, name.end_byte() + 1, n.end_byte(), edits);
        }
        // `in` read as the operator in the middle of a name, as in `invalid`: the keyword has no end
        // boundary in the grammar, so the name is written `__valid` and read back as `invalid`.
        "binary_operator" => {
            if let Some(op) = n.child_by_field_name("operator") {
                let after = src.as_bytes().get(op.end_byte());
                if &src[op.byte_range()] == "in"
                    && after.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                {
                    edits.push((op.start_byte(), "in".to_string(), "__".to_string()));
                }
            }
        }
        // `%name{}` whose name is not a plain alias or variable, as `%1{}` or `%(a){}`: the name is
        // written as aliases, with its line breaks moved before the brace (which the grammar accepts
        // there), and read back by `ast`, which parses the original text as an expression.
        "map" if n.has_error() => {
            if let Some((start, end)) = struct_name_span(n) {
                let text = &src[start..end];
                let name_len = text.bytes().filter(|b| !b.is_ascii_whitespace()).count();
                if name_len > 0 && !text.contains('#') {
                    let breaks = text.bytes().filter(|b| *b == b'\n').count();
                    let spaces = text.len() - name_len - breaks;
                    let replacement = format!(
                        "{}{}{}",
                        "A".repeat(name_len),
                        " ".repeat(spaces),
                        "\n".repeat(breaks)
                    );
                    edits.push((start, text.to_string(), replacement));
                }
            }
        }
        // `expr[key: value]`: the brackets of an access whose key does not parse.
        "access_call" if n.has_error() => {
            let kids = children(n);
            if let (Some(open), Some(close)) = (
                kids.iter().find(|c| c.kind() == "["),
                kids.iter().rev().find(|c| c.kind() == "]"),
            ) {
                edits.push((open.start_byte(), "[".to_string(), "(".to_string()));
                edits.push((close.start_byte(), "]".to_string(), ")".to_string()));
            }
        }
        _ => {}
    }
    let mut cursor = n.walk();
    for child in n.children(&mut cursor) {
        collect(child, src, edits);
    }
}

/// Every `\\` pair in `src[start..end]`.
fn backslash_pairs(src: &str, start: usize, end: usize, edits: &mut Vec<Edit>) {
    // The bounds of an error span need not fall on character boundaries.
    let Some(body) = src.get(start..end.max(start)) else {
        return;
    };
    let mut i = 0;
    while let Some(found) = body[i..].find("\\\\") {
        edits.push((start + i + found, "\\\\".to_string(), "aa".to_string()));
        i += found + 2;
    }
}

/// The bytes between the `%` and the `{` of a map or struct, when both are present.
fn struct_name_span(n: Node) -> Option<(usize, usize)> {
    let kids = children(n);
    let percent = kids.iter().find(|c| c.kind() == "%")?;
    let brace = kids.iter().find(|c| c.kind() == "{")?;
    (percent.end_byte() <= brace.start_byte()).then_some((percent.end_byte(), brace.start_byte()))
}

fn children<'t>(n: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = n.walk();
    n.children(&mut cursor).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewritten(src: &str) -> Option<String> {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_elixir::LANGUAGE.into())
            .unwrap();
        let tree = parser.parse(src, None).unwrap();
        recover(src, &tree).map(|(out, _)| out)
    }

    #[test]
    fn double_slash_after_an_operator_is_rewritten_to_a_unary_plus_of_the_same_length() {
        assert_eq!(rewritten("7 > //?\\n").as_deref(), Some("7 > + ?\\n"));
    }

    #[test]
    fn at_sign_before_an_operator_is_rewritten_to_a_name() {
        assert_eq!(rewritten("@@/x").as_deref(), Some("@a/x"));
    }

    #[test]
    fn dot_of_an_anonymous_call_is_rewritten_to_an_underscore() {
        assert_eq!(
            rewritten("callback.(a, b) do :ok end").as_deref(),
            Some("callback_(a, b) do :ok end")
        );
    }

    #[test]
    fn access_with_keywords_is_read_by_the_grammar_without_recovery() {
        assert_eq!(rewritten("expr[foo: bar]"), None);
    }

    #[test]
    fn struct_name_that_is_not_an_alias_is_rewritten_to_aliases() {
        assert_eq!(rewritten("x = %1{}").as_deref(), Some("x = %A{}"));
        assert_eq!(
            rewritten("x = %(\n  a\n){}").as_deref(),
            Some("x = %AAA  \n\n{}")
        );
    }

    #[test]
    fn valid_source_has_nothing_to_recover() {
        assert_eq!(rewritten("foo(bar)"), None);
    }
}
