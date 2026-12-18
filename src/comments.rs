//! Comment attachment: places the comments that `Code.string_to_quoted_with_comments/2` reports
//! onto the quoted form, the way `Code.Formatter` expects them.

use crate::quoted::{Args, Meta, MetaValue, Q};
use crate::tokenizer::Comment;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Assoc {
    Left,
    Right,
}

fn binary_op(name: &str) -> Option<Assoc> {
    use Assoc::{Left, Right};
    Some(match name {
        "<-" | "\\\\" => Left,
        "when" | "::" | "|" | "=" => Right,
        "||" | "|||" | "or" | "&&" | "&&&" | "and" => Left,
        "==" | "!=" | "=~" | "===" | "!==" => Left,
        "<" | "<=" | ">=" | ">" => Left,
        "|>" | "<<<" | ">>>" | "<~" | "~>" | "<<~" | "~>>" | "<~>" | "<|>" => Left,
        "in" | "^^^" => Left,
        "++" | "--" | ".." | "<>" | "+++" | "---" => Right,
        "+" | "-" | "*" | "/" | "**" | "." => Left,
        _ => return None,
    })
}

type Comments = Vec<Comment>;
/// `{leading, trailing}` comments collected from a subtree.
type Info = (Comments, Comments);

fn no_info() -> Info {
    (Vec::new(), Vec::new())
}

fn merge_info(a: Info, b: Info) -> Info {
    let (mut leading, mut trailing) = a;
    leading.extend(b.0);
    trailing.extend(b.1);
    (leading, trailing)
}

/// `Enum.split_while/2` on the sorted comment list: removes and returns the leading run.
fn split_while(comments: &mut Comments, pred: impl Fn(&Comment) -> bool) -> Comments {
    let n = comments.iter().take_while(|c| pred(c)).count();
    comments.drain(..n).collect()
}

/// `Keyword.put/3`: the key moves to the front of the metadata. Empty lists leave it alone.
fn put_comments(meta: &mut Meta, key: &str, comments: Comments) {
    if comments.is_empty() {
        return;
    }
    meta.delete(key);
    meta.0.insert(0, (key.to_string(), MetaValue::Comments(comments)));
}

fn pop_comments(meta: &mut Meta, key: &str) -> Comments {
    let found = match meta.get(key) {
        Some(MetaValue::Comments(c)) => c.clone(),
        _ => Vec::new(),
    };
    meta.delete(key);
    found
}

fn node_meta_comments(q: &Q, key: &str) -> Comments {
    match q {
        Q::Node { meta, .. } => meta.comments(key).cloned().unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// `node_column/1`: the column of a node, or of the target of a remote call.
fn node_column(q: &Q) -> Option<i64> {
    match q {
        Q::Node { form, meta, .. } => {
            if let Q::Node { form: dot, args: Args::List(parts), .. } = &**form {
                if dot.atom_name() == Some(".") {
                    if let Some(target) = parts.first() {
                        return node_column(target);
                    }
                }
            }
            meta.int("column")
        }
        _ => None,
    }
}

fn is_atom_named(q: &Q, name: &str) -> bool {
    q.atom_name() == Some(name)
}

/// `attach_comments/2` from `lib/elixir/lib/code.ex`: places each comment on the node it leads or
/// trails, as `format_string!/2` does before the formatter reads the quoted form. `comments` must
/// be in source order. With no comments the quoted form is returned unchanged.
pub fn attach_comments(quoted: Q, comments: Vec<Comment>) -> Q {
    if comments.is_empty() {
        return quoted;
    }
    let (quoted, comments, _) = attach_to(quoted, comments, None, false);
    let comments = separate_trailing(&quoted, comments);
    append_comments_block(quoted, comments)
}

fn attach_to(q: Q, comments: Comments, boundary: Option<i64>, collect: bool) -> (Q, Comments, Info) {
    match q {
        Q::Node { form, meta, args } => attach_node(*form, meta, args, comments, boundary, collect),
        Q::Tuple2(left, right) => {
            let (left, comments, left_info) = attach_to(*left, comments, None, collect);
            let (right, comments, right_info) = attach_to(*right, comments, boundary, collect);
            (Q::Tuple2(Box::new(left), Box::new(right)), comments, merge_info(left_info, right_info))
        }
        Q::List(items) => {
            let (items, comments, info) = attach_list(items, comments, boundary, collect);
            (Q::List(items), comments, info)
        }
        other => (other, comments, no_info()),
    }
}

/// The keyword and line of a do-block section, `{{:__block__, meta, [key]}, body}`.
fn section_key(q: &Q) -> Option<(&str, Option<i64>)> {
    let Q::Tuple2(key, _) = q else { return None };
    let Q::Node { form, meta, args: Args::List(items) } = &**key else { return None };
    if !is_atom_named(form, "__block__") {
        return None;
    }
    match items.as_slice() {
        [Q::Atom(name)] => Some((name.as_str(), meta.int("line"))),
        _ => None,
    }
}

/// A `do` section followed by a later section gives the earlier one the line of the next keyword.
fn section_boundary(cur: &Q, next: &Q) -> Option<i64> {
    let (key, _) = section_key(cur)?;
    if !matches!(key, "do" | "rescue" | "catch" | "else" | "after") {
        return None;
    }
    let (next_key, next_line) = section_key(next)?;
    if matches!(next_key, "rescue" | "catch" | "else" | "after") {
        next_line
    } else {
        None
    }
}

/// `attach_comments_to_quoted/4` over a list. Each item but the last gets no boundary, the last
/// one gets the outer boundary, and a do-section gets the line of the section after it.
fn attach_list(items: Vec<Q>, comments: Comments, boundary: Option<i64>, collect: bool) -> (Vec<Q>, Comments, Info) {
    let mut out = Vec::with_capacity(items.len());
    let mut info = no_info();
    let mut comments = comments;
    let mut iter = items.into_iter().peekable();
    while let Some(cur) = iter.next() {
        let own_boundary = match iter.peek() {
            Some(next) => section_boundary(&cur, next),
            None => boundary,
        };
        let (cur, rest, cur_info) = attach_to(cur, comments, own_boundary, collect);
        comments = rest;
        info = merge_info(info, cur_info);
        out.push(cur);
    }
    (out, comments, info)
}

fn attach_node(
    form: Q,
    meta: Meta,
    args: Args,
    comments: Comments,
    boundary: Option<i64>,
    collect: bool,
) -> (Q, Comments, Info) {
    let mut meta = meta;
    let comments = maybe_attach_leading(&form, &mut meta, &args, comments);
    let (form, comments, form_info) = attach_to(form, comments, None, collect);
    let (child_boundary, node_boundary) = comments_boundaries(&form, &meta, boundary);
    let collect_children = collect || interpolated(&form, &meta);
    let (args, comments, args_info) = match args {
        Args::List(items) => {
            let (items, comments, info) = attach_list(items, comments, child_boundary, collect_children);
            (Args::List(items), comments, info)
        }
        Args::Context(context) => (Args::Context(context), comments, no_info()),
    };
    let comments = attach_closing_leading(&form, &mut meta, comments);
    let (nested_leading, nested_trailing) = merge_info(form_info, args_info);
    put_comments(&mut meta, "leading_comments", nested_leading);
    put_comments(&mut meta, "trailing_comments", nested_trailing);
    let (meta, mut args) = promote_binary_left_leading(&form, meta, args);
    promote_nested_binary_leading(&form, &mut args);
    let (meta, args, comments) = attach_trailing(&form, meta, args, comments, node_boundary);
    collect_node(Q::Node { form: Box::new(form), meta, args }, comments, collect)
}

/// `maybe_attach_leading_comments/2`: a node takes the comments above its line, except a stab
/// clause with arguments and a binary operator, which take theirs from their operands.
fn maybe_attach_leading(form: &Q, meta: &mut Meta, args: &Args, comments: Comments) -> Comments {
    if is_atom_named(form, "->") {
        if let Args::List(items) = args {
            if let [Q::List(first), _] = items.as_slice() {
                if !first.is_empty() {
                    return comments;
                }
            }
        }
    }
    if let (Some(name), Args::List(items)) = (form.atom_name(), args) {
        if items.len() == 2 && binary_op(name).is_some() {
            return comments;
        }
    }
    attach_leading(form, meta, args, comments)
}

/// `attach_leading_comments/2`: the comments whose line is at or above the node's line.
fn attach_leading(form: &Q, meta: &mut Meta, args: &Args, comments: Comments) -> Comments {
    if is_atom_named(form, "__block__") && matches!(args, Args::List(items) if items.is_empty()) {
        return comments;
    }
    let Some(line) = meta.int("line") else {
        return comments;
    };
    let mut comments = comments;
    let leading = split_while(&mut comments, |c| (c.line as i64) <= line);
    put_comments(meta, "leading_comments", leading);
    comments
}

fn comments_boundaries(form: &Q, meta: &Meta, boundary: Option<i64>) -> (Option<i64>, Option<i64>) {
    if is_atom_named(form, ".") || is_atom_named(form, "->") {
        return (boundary, boundary);
    }
    match comments_end_line(meta, &["end", "closing"]) {
        None => (None, boundary),
        Some(line) => (Some(boundary.map_or(line, |b| b.min(line))), boundary),
    }
}

/// The largest `line` of the keyword lists stored under `keys`.
fn comments_end_line(meta: &Meta, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .filter_map(|key| match meta.get(key) {
            Some(MetaValue::Kw(inner)) => inner.int("line"),
            _ => None,
        })
        .max()
}

/// Strings, charlists, quoted atoms and sigils with an interpolation hand the comments of the
/// interpolation up to the literal.
fn interpolated(form: &Q, meta: &Meta) -> bool {
    if meta.get("delimiter").is_none() {
        return false;
    }
    match form {
        Q::Atom(name) => name == "<<>>" || name.starts_with("sigil_"),
        Q::Node { form: dot, args: Args::List(parts), .. } => {
            dot.atom_name() == Some(".")
                && matches!(
                    parts.as_slice(),
                    [Q::Atom(module), Q::Atom(func)]
                        if (module == "Elixir.List" && func == "to_charlist")
                            || (module == "erlang" && func == "binary_to_atom")
                )
        }
        _ => false,
    }
}

/// `attach_closing_leading_comments/3`: comments above the closing delimiter go to `closing`.
fn attach_closing_leading(form: &Q, meta: &mut Meta, comments: Comments) -> Comments {
    if is_atom_named(form, ".") {
        return comments;
    }
    let Some(line) = comments_end_line(meta, &["closing"]) else {
        return comments;
    };
    let mut comments = comments;
    let leading = split_while(&mut comments, |c| (c.line as i64) < line);
    if let Some(MetaValue::Kw(mut inner)) = meta.get("closing").cloned() {
        put_comments(&mut inner, "leading_comments", leading);
        meta.put("closing", MetaValue::Kw(inner));
    }
    comments
}

fn attach_trailing(
    form: &Q,
    meta: Meta,
    args: Args,
    comments: Comments,
    boundary: Option<i64>,
) -> (Meta, Args, Comments) {
    let Some(line) = boundary else {
        return (meta, args, comments);
    };
    let mut comments = comments;
    let mut meta = meta;
    let attached = split_while(&mut comments, |c| (c.line as i64) < line);
    let empty_block = is_atom_named(form, "__block__") && matches!(&args, Args::List(items) if items.is_empty());
    let key = if empty_block { "leading_comments" } else { "trailing_comments" };
    put_comments(&mut meta, key, attached);
    (meta, args, comments)
}

/// `collect_node_comments/3`: with `collect`, a node inside an interpolation hands its comments
/// up; inline trailing comments (no newline before them) join the leading ones.
fn collect_node(node: Q, comments: Comments, collect: bool) -> (Q, Comments, Info) {
    let Q::Node { form, mut meta, args } = node else {
        return (node, comments, no_info());
    };
    if !collect {
        return (Q::Node { form, meta, args }, comments, no_info());
    }
    let mut leading = pop_comments(&mut meta, "leading_comments");
    let trailing = pop_comments(&mut meta, "trailing_comments");
    let (inline, trailing): (Comments, Comments) = trailing.into_iter().partition(|c| c.previous_eol_count == 0);
    leading.extend(inline);
    (Q::Node { form, meta, args }, comments, (leading, trailing))
}

/// `promote_binary_left_leading_comments/3`: comments above the left operand of a binary operator
/// move to the operator when they are preceded by a blank line, or, for left-associative
/// operators, sit on the operand's line-start column or further left.
fn promote_binary_left_leading(form: &Q, meta: Meta, args: Args) -> (Meta, Args) {
    let promoted = match (form.atom_name(), &args) {
        (Some(name), Args::List(items)) => match (binary_op(name), items.as_slice()) {
            (Some(assoc), [left, _]) => {
                let comments = node_meta_comments(left, "leading_comments");
                match comments.first() {
                    Some(first) => {
                        let column = node_column(left);
                        let promote = first.previous_eol_count > 1
                            || (assoc == Assoc::Left
                                && first.previous_eol_count == 1
                                && column.is_some_and(|col| (first.column as i64) <= col));
                        promote.then_some(comments)
                    }
                    None => None,
                }
            }
            _ => None,
        },
        _ => None,
    };
    let Some(comments) = promoted else {
        return (meta, args);
    };
    let mut meta = meta;
    let mut args = args;
    if let Args::List(items) = &mut args {
        if let Some(Q::Node { meta: left_meta, .. }) = items.first_mut() {
            left_meta.delete("leading_comments");
        }
    }
    put_comments(&mut meta, "leading_comments", comments);
    (meta, args)
}

/// `promote_nested_binary_leading_comments/2`: for `a op1 (b op2 c)`, comments above `b` that are at
/// or left of `b`'s column (or not preceded by a blank line) move onto the nested operator.
fn promote_nested_binary_leading(form: &Q, args: &mut Args) {
    let Some(name) = form.atom_name() else { return };
    let Args::List(items) = args else { return };
    let [_, right] = items.as_mut_slice() else { return };
    let Q::Node { form: nested_form, meta: nested_meta, args: Args::List(nested_items) } = right else {
        return;
    };
    let Some(nested_name) = nested_form.atom_name() else { return };
    if nested_name == name || binary_op(name).is_none() || binary_op(nested_name).is_none() {
        return;
    }
    let [nested_left, _] = nested_items.as_mut_slice() else { return };
    let column = node_column(nested_left);
    let comments = node_meta_comments(nested_left, "leading_comments");
    if comments.is_empty() {
        return;
    }
    let (moved, kept): (Comments, Comments) = comments.into_iter().partition(|c| {
        c.previous_eol_count != 0 && column.map_or(true, |col| (c.column as i64) <= col)
    });
    if moved.is_empty() {
        return;
    }
    if let Q::Node { meta, .. } = nested_left {
        meta.delete("leading_comments");
        put_comments(meta, "leading_comments", kept);
    }
    put_comments(nested_meta, "leading_comments", moved);
}

/// `separate_trailing_comments/2`: the first comment after a node without parentheses, or after a
/// block whose last expression has none, starts a new paragraph.
fn separate_trailing(quoted: &Q, comments: Comments) -> Comments {
    let mut comments = comments;
    if let Some(first) = comments.first_mut() {
        if is_trailing_separator(quoted) && first.previous_eol_count > 0 {
            first.previous_eol_count = first.previous_eol_count.max(2);
        }
    }
    comments
}

fn is_trailing_separator(q: &Q) -> bool {
    match q {
        Q::Node { form, args: Args::List(items), .. } if is_atom_named(form, "__block__") => {
            items.last().is_some_and(is_trailing_separator)
        }
        Q::Node { meta, args: Args::List(_), .. } => meta.get("closing").is_none(),
        _ => false,
    }
}

/// `append_comments_block/2`: comments after the last expression become trailing comments of the
/// file's node, or of a `__block__` wrapping a bare literal.
fn append_comments_block(quoted: Q, comments: Comments) -> Q {
    if comments.is_empty() {
        return quoted;
    }
    match quoted {
        Q::Node { form, mut meta, args } => {
            match meta.get("trailing_comments").cloned() {
                Some(MetaValue::Comments(mut existing)) => {
                    existing.extend(comments);
                    meta.put("trailing_comments", MetaValue::Comments(existing));
                }
                _ => meta.0.push(("trailing_comments".to_string(), MetaValue::Comments(comments))),
            }
            Q::Node { form, meta, args }
        }
        other => Q::node(
            "__block__",
            Meta(vec![("trailing_comments".to_string(), MetaValue::Comments(comments))]),
            vec![other],
        ),
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::quoted::MetaValue;

    fn at(line: i64, column: i64) -> Meta {
        Meta(vec![("line".to_string(), MetaValue::Int(line)), ("column".to_string(), MetaValue::Int(column))])
    }

    #[test]
    fn a_comment_above_an_expression_becomes_its_leading_comment() {
        let quoted = Q::var("foo", at(2, 1), "nil");
        let comment = Comment { line: 1, column: 1, previous_eol_count: 1, next_eol_count: 1, text: "# note".into() };
        let out = format!("{:?}", attach_comments(quoted, vec![comment]));
        assert!(out.contains("leading_comments") && out.contains("# note"), "{out}");
    }

    #[test]
    fn no_comments_leave_the_quoted_form_unchanged() {
        let quoted = Q::var("foo", at(2, 1), "nil");
        assert_eq!(attach_comments(quoted.clone(), Vec::new()), quoted);
    }
}
