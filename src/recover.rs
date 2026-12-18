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
//!
//! Recovery only runs when the source does not parse, and its result is used only if the rewritten
//! source parses without errors.

use std::collections::BTreeMap;
use tree_sitter::{Node, Tree};

/// The original text of each rewritten span, by byte offset of the span.
pub type Swaps = BTreeMap<usize, String>;

/// One rewrite: the offset, the original text and its replacement of the same length.
type Edit = (usize, &'static str, &'static str);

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
        bytes[pos..pos + original.len()].copy_from_slice(replacement.as_bytes());
        swaps.insert(pos, original.to_string());
    }
    Some((String::from_utf8(bytes).ok()?, swaps))
}

fn collect(n: Node, src: &str, edits: &mut Vec<Edit>) {
    let parent_is_error = n.parent().is_some_and(|p| p.kind() == "ERROR");
    match n.kind() {
        // `f.(args)`: the anonymous call of an identifier.
        "dot" if n.child_by_field_name("right").is_none() => {
            let left_is_name = n.child_by_field_name("left").is_some_and(|l| l.kind() == "identifier");
            if let (true, Some(op)) = (left_is_name, n.child_by_field_name("operator")) {
                if src.as_bytes().get(op.end_byte()) == Some(&b'(') {
                    edits.push((op.start_byte(), ".", "_"));
                }
            }
        }
        // `//` as a unary operator after another operator, which the grammar leaves in an error.
        "ERROR" if &src[n.byte_range()] == "//" => {
            edits.push((n.start_byte(), "//", "+ "));
        }
        // `@` as a bare name before an operator: the `@` just before the operator in the error.
        "operator_identifier" if parent_is_error => {
            if let Some(at) = src[..n.start_byte()].trim_end_matches([' ', '\t']).len().checked_sub(1) {
                if src.as_bytes()[at] == b'@' {
                    edits.push((at, "@", "a"));
                }
            }
        }
        // `expr[key: value]`: the brackets of an access whose key does not parse.
        "access_call" if n.has_error() => {
            let kids = children(n);
            if let (Some(open), Some(close)) = (kids.iter().find(|c| c.kind() == "["), kids.iter().rev().find(|c| c.kind() == "]")) {
                edits.push((open.start_byte(), "[", "("));
                edits.push((close.start_byte(), "]", ")"));
            }
        }
        _ => {}
    }
    let mut cursor = n.walk();
    for child in n.children(&mut cursor) {
        collect(child, src, edits);
    }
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
        parser.set_language(&tree_sitter_elixir::LANGUAGE.into()).unwrap();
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
        assert_eq!(rewritten("callback.(a, b) do :ok end").as_deref(), Some("callback_(a, b) do :ok end"));
    }

    #[test]
    fn brackets_of_an_access_with_keywords_are_rewritten_to_parens() {
        assert_eq!(rewritten("expr[foo: bar]").as_deref(), Some("expr(foo: bar)"));
    }

    #[test]
    fn valid_source_has_nothing_to_recover() {
        assert_eq!(rewritten("foo(bar)"), None);
    }
}
