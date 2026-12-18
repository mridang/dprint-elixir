//! Comment handling: `format_comment(s)`, `pop_comments`, `add_comments_to_acc`,
//! `merge_algebra_with_comments`, `quoted_to_algebra_with_comments` and the helpers that
//! attach comments to documents (formatter.ex, "Quoted helpers for comments" and below).

use super::*;

/// Operands and quoted expressions that comments can be popped from.
pub trait Commented: Clone {
    /// `pop_comments/1`: the formatted leading and trailing comments, and the value without them.
    fn pop_formatted(&self) -> (Vec<FComment>, Vec<FComment>, Self);
}

impl Commented for Q {
    fn pop_formatted(&self) -> (Vec<FComment>, Vec<FComment>, Q) {
        let (leading, trailing, quoted) = pop_comments_raw(self, true, true);
        (format_comments(&leading, Position::Leading), format_comments(&trailing, Position::Trailing), quoted)
    }
}

impl Commented for Operand {
    fn pop_formatted(&self) -> (Vec<FComment>, Vec<FComment>, Operand) {
        let (leading, trailing, arg) = self.arg.pop_formatted();
        (leading, trailing, Operand { kind: self.kind.clone(), context: self.context, arg })
    }
}

/// `format_comment/1`: comments are zero-width so they never break the surrounding groups.
fn format_comment_one(comment: &Comment) -> FComment {
    FComment {
        line: comment.line,
        previous_eol_count: comment.previous_eol_count,
        next_eol_count: comment.next_eol_count,
        text: string_with_length(&format_comment_text(&comment.text), 0),
    }
}

/// `format_comment/3`.
fn format_comment(comment: &Comment, position: Position, rest: &[Comment]) -> FComment {
    let mut comment = comment.clone();
    // An end-of-line comment moved before its expression keeps its
    // previous_eol_count of 0, so add_previous_to_acc keeps the newlines before the expression
    if comment.previous_eol_count == 0 && position == Position::Leading && rest.is_empty() {
        comment.next_eol_count = 1;
    }
    format_comment_one(&comment)
}

/// `format_comment_text/1`.
fn format_comment_text(text: &str) -> String {
    if text == "#" {
        return "#".to_string();
    }
    if let Some(rest) = text.strip_prefix("#!") {
        return format!("#!{rest}");
    }
    if let Some(rest) = text.strip_prefix("##") {
        return format!("#{}", format_comment_text(&format!("#{rest}")));
    }
    if let Some(rest) = text.strip_prefix("# ") {
        return format!("# {rest}");
    }
    if let Some(rest) = text.strip_prefix('#') {
        return format!("# {rest}");
    }
    text.to_string()
}

/// `format_comments/2`.
pub fn format_comments(comments: &[Comment], position: Position) -> Vec<FComment> {
    let mut out = Vec::with_capacity(comments.len());
    let mut index = 0;
    while index < comments.len() {
        let comment = &comments[index];
        let rest = &comments[index + 1..];
        // If there is a no new line before, we can't gather all followup comments.
        if comment.previous_eol_count == 0 && position == Position::Trailing {
            let mut formatted = format_comment(comment, position, rest);
            formatted.previous_eol_count = 2;
            out.push(formatted);
            index += 1;
            continue;
        }
        let formatted = format_comment(comment, position, rest);
        let (next_eol_count, consumed, text) =
            format_followup_comments(formatted.line + 1, formatted.next_eol_count, rest, formatted.text.clone(), position);
        out.push(FComment { next_eol_count, text, ..formatted });
        index += 1 + consumed;
    }
    out
}

/// `format_followup_comments/5`: returns the next_eol_count, how many comments were consumed,
/// and the document with the followup comments appended.
fn format_followup_comments(
    mut line: u32,
    next_eol_count: u32,
    comments: &[Comment],
    mut doc: Doc,
    position: Position,
) -> (u32, usize, Doc) {
    let mut next_eol_count = next_eol_count;
    let mut consumed = 0;
    while let Some(comment) = comments.get(consumed) {
        if comment.line != line || !(comment.previous_eol_count != 0 || position == Position::Leading) {
            break;
        }
        let formatted = format_comment(comment, position, &comments[consumed + 1..]);
        next_eol_count = formatted.next_eol_count;
        doc = line_between(doc, formatted.text);
        line += 1;
        consumed += 1;
    }
    (next_eol_count, consumed, doc)
}

/// `add_previous_to_acc/2`: the accumulator is a list with the most recent item first.
fn add_previous_to_acc(mut acc: Vec<Item>, previous: u32) -> Vec<Item> {
    if let Some(head) = acc.first_mut() {
        head.2 = if previous == 0 { head.2.max(1) } else { previous };
    }
    acc
}

/// `add_comments_to_acc/2`.
pub fn add_comments_to_acc(mut acc: Vec<Item>, comments: Vec<FComment>) -> Vec<Item> {
    for comment in comments {
        acc = add_previous_to_acc(acc, comment.previous_eol_count);
        acc.insert(0, (comment.text, empty(), comment.next_eol_count));
    }
    acc
}

/// `merge_algebra_with_comments/2`: the line rules of the formatter. Items are in order.
pub fn merge_algebra_with_comments(items: Vec<Item>, left: Doc) -> Vec<Doc> {
    let mut out = Vec::with_capacity(items.len());
    let count = items.len();
    let mut left = left;
    for (index, (doc, next_line, newlines)) in items.into_iter().enumerate() {
        let right = if newlines >= 2 { line() } else { next_line };
        let doc = if left != empty() { concat(left.clone(), doc) } else { doc };
        let doc = if index + 1 < count && right != empty() {
            concat(doc, concat(collapse_lines(2), right.clone()))
        } else {
            doc
        };
        out.push(group(doc));
        left = right;
    }
    out
}

/// `pop_comments/3` on quoted expressions, returning the raw comments.
pub fn pop_comments_raw(quoted: &Q, pop_leading: bool, pop_trailing: bool) -> (Vec<Comment>, Vec<Comment>, Q) {
    match quoted {
        Q::Node { form, meta, args } => {
            let mut meta = meta.clone();
            let leading = pop_comment_metadata(&mut meta, "leading_comments", pop_leading);
            let trailing = pop_comment_metadata(&mut meta, "trailing_comments", pop_trailing);

            let (leading, form, args) = if !pop_leading || !leading.is_empty() {
                (leading, (**form).clone(), args.clone())
            } else if binary_operator(quoted) {
                let Args::List(list) = args else { unreachable!("binary operators have arguments") };
                let (leading, list) = pop_left_operand_comments(list);
                (leading, (**form).clone(), Args::List(list))
            } else {
                pop_call_target_comments(form, args)
            };
            (leading, trailing, Q::Node { form: Box::new(form), meta, args })
        }
        Q::Tuple2(left, right) => {
            let (leading, trailing, left) = pop_comments_raw(left, pop_leading, pop_trailing);
            let (right_leading, right_trailing, right) = pop_comments_raw(
                right,
                pop_leading && leading.is_empty(),
                pop_trailing && trailing.is_empty(),
            );
            let mut all_leading = leading;
            all_leading.extend(right_leading);
            let mut all_trailing = trailing;
            all_trailing.extend(right_trailing);
            (all_leading, all_trailing, Q::Tuple2(Box::new(left), Box::new(right)))
        }
        Q::List(items) => {
            let mut leading = Vec::new();
            let mut trailing = Vec::new();
            let mut popped = Vec::with_capacity(items.len());
            for item in items {
                let (new_leading, new_trailing, item) = pop_comments_raw(item, pop_leading, pop_trailing);
                leading.extend(new_leading);
                trailing.extend(new_trailing);
                popped.push(item);
            }
            (leading, trailing, Q::List(popped))
        }
        other => (Vec::new(), Vec::new(), other.clone()),
    }
}

/// `pop_comment_metadata/3`: `Keyword.pop(meta, key, [])` when `pop` is true.
fn pop_comment_metadata(meta: &mut Meta, key: &str, pop: bool) -> Vec<Comment> {
    if !pop {
        return Vec::new();
    }
    let comments = meta.comments(key).cloned().unwrap_or_default();
    meta.delete(key);
    comments
}

/// `pop_left_operand_comments/1`: the left operand of an operator is written first,
/// so its leading comments are written before the whole operator.
fn pop_left_operand_comments(args: &[Q]) -> (Vec<Comment>, Vec<Q>) {
    match args.split_first() {
        Some((left @ Q::Node { .. }, right)) => {
            let (leading, _trailing, left) = pop_comments_raw(left, true, false);
            let mut out = vec![left];
            out.extend_from_slice(right);
            (leading, out)
        }
        _ => (Vec::new(), args.to_vec()),
    }
}

/// `pop_call_target_comments/2`: the target of an access, remote call, or anonymous function
/// call is written first, so its leading comments are written before the whole call.
fn pop_call_target_comments(form: &Q, args: &Args) -> (Vec<Comment>, Q, Args) {
    if let (Some((module, fun)), Args::List(list)) = (remote_parts(form), args) {
        if is_atom(module, "Access") && is_atom(fun, "get") {
            if let [target, arg] = list.as_slice() {
                let (leading, _trailing, target) = pop_comments_raw(target, true, false);
                return (leading, form.clone(), Args::List(vec![target, arg.clone()]));
            }
        }
    }
    if let Q::Node { form: dot, meta: dot_meta, args: Args::List(dot_args) } = form {
        if is_atom(dot, ".") {
            if let Some((target, rest)) = dot_args.split_first() {
                let (leading, _trailing, target) = pop_comments_raw(target, true, false);
                let mut new_args = vec![target];
                new_args.extend_from_slice(rest);
                let form = Q::Node { form: dot.clone(), meta: dot_meta.clone(), args: Args::List(new_args) };
                return (leading, form, args.clone());
            }
        }
    }
    (Vec::new(), form.clone(), args.clone())
}

/// `formatted_trailing_comments/1`.
pub fn formatted_trailing_comments(meta: &Meta) -> Vec<FComment> {
    format_comments(meta.comments("trailing_comments").map(Vec::as_slice).unwrap_or(&[]), Position::Trailing)
}

/// `formatted_closing_leading_comments/1`.
pub fn formatted_closing_leading_comments(meta: &Meta) -> Vec<FComment> {
    let comments = meta.kw("closing").and_then(|closing| closing.comments("leading_comments"));
    format_comments(comments.map(Vec::as_slice).unwrap_or(&[]), Position::Trailing)
}

/// `append_comments/2` (takes the raw comments of the metadata).
pub fn append_comments(doc: Doc, comments: Vec<Comment>) -> Doc {
    if comments.is_empty() {
        return doc;
    }
    let acc = if doc == empty() { Vec::new() } else { vec![(doc, empty(), 1)] };
    let mut acc = add_comments_to_acc(acc, format_comments(&comments, Position::Trailing));
    acc.reverse();
    fold_line(merge_algebra_with_comments(acc, empty()))
}

/// `prepend_comments/2`.
pub fn prepend_comments(doc: Doc, comments: Vec<FComment>) -> Doc {
    if comments.is_empty() {
        return doc;
    }
    let mut acc = add_comments_to_acc(Vec::new(), comments);
    if doc != empty() {
        acc.insert(0, (doc, empty(), 1));
    }
    acc.reverse();
    fold_line(merge_algebra_with_comments(acc, empty()))
}

/// `Enum.reduce(docs, &line(&2, &1))`: a left fold of mandatory line breaks.
pub fn fold_line(docs: Vec<Doc>) -> Doc {
    docs.into_iter().reduce(line_between).unwrap_or_else(empty)
}

/// `quoted_to_algebra_with_comments/5`. `fun` receives each popped item and the items after it.
pub fn quoted_to_algebra_with_comments<T: Commented>(
    args: Vec<T>,
    acc: Vec<Item>,
    trailing_comments: Vec<FComment>,
    state: State,
    mut fun: impl FnMut(&T, &[T], State) -> (Item, State),
) -> (Vec<Doc>, bool, State) {
    let (reverse_docs, comments, state) = each_quoted_to_algebra_with_comments(&args, acc, state, false, &mut fun);
    let has_trailing = !trailing_comments.is_empty();
    let reverse_docs = add_comments_to_acc(reverse_docs, trailing_comments);
    let mut ordered = reverse_docs;
    ordered.reverse();
    (merge_algebra_with_comments(ordered, empty()), comments || has_trailing, state)
}

/// `each_quoted_to_algebra_with_comments/5`.
fn each_quoted_to_algebra_with_comments<T: Commented>(
    args: &[T],
    mut acc: Vec<Item>,
    mut state: State,
    mut comments: bool,
    fun: &mut impl FnMut(&T, &[T], State) -> (Item, State),
) -> (Vec<Item>, bool, State) {
    for (index, arg) in args.iter().enumerate() {
        let (leading, trailing, arg) = arg.pop_formatted();
        acc = add_comments_to_acc(acc, leading.clone());
        let (doc_triplet, next_state) = fun(&arg, &args[index + 1..], state);
        state = next_state;
        acc.insert(0, doc_triplet);
        acc = add_comments_to_acc(acc, trailing.clone());
        comments = comments || !leading.is_empty() || !trailing.is_empty();
    }
    (acc, comments, state)
}

/// `comments?/1`: the quoted expression has leading or trailing comments.
pub fn has_comments(quoted: &Q) -> bool {
    let (leading, trailing, _) = pop_comments_raw(quoted, true, true);
    !leading.is_empty() || !trailing.is_empty()
}

/// `operand_leading_comments?/1`.
pub fn operand_leading_comments(quoted: &Q) -> bool {
    let (leading, _trailing, _) = pop_comments_raw(quoted, true, false);
    !leading.is_empty()
}

/// `prepend_binary_operand_comments/2`.
pub fn prepend_binary_operand_comments(doc: Doc, state: State, comments: Vec<FComment>) -> (Doc, State) {
    (prepend_comments(doc, comments), state)
}
