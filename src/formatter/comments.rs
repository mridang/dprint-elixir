//! Comments as Elixir 1.20.5's `Code.Formatter` handles them (formatter.ex, "Quoted helpers for
//! comments"): the comments are kept in the state, and each block or argument list emits the
//! comments that fall in its line range. Nothing is attached to the quoted expression.

use super::*;
use crate::ast::Comment;

/// `@min_line`.
pub const MIN_LINE: i64 = 0;
/// `@max_line`.
pub const MAX_LINE: i64 = 9_999_999;

/// A comment in the formatter state: `line` and the eol counts are kept for layout, and `text`
/// is the document of the comment (several adjacent comments are gathered into one document).
#[derive(Debug, Clone)]
pub struct FComment {
    pub line: i64,
    pub previous_eol_count: u32,
    pub next_eol_count: u32,
    pub text: Doc,
}

/// `line(meta)`: the line of a node, or `@max_line` when it has none.
pub fn line_of(meta: &Meta) -> i64 {
    meta.int("line").unwrap_or(MAX_LINE)
}

/// `closing_line(meta)`: the line of the closing token, or `@min_line`.
pub fn closing_line(meta: &Meta) -> i64 {
    meta.kw("closing")
        .and_then(|closing| closing.int("line"))
        .unwrap_or(MIN_LINE)
}

/// `end_line(meta)`: the line of the `end` keyword of a do block, or `@min_line`.
pub fn end_line(meta: &Meta) -> i64 {
    meta.kw("end")
        .and_then(|end| end.int("line"))
        .unwrap_or(MIN_LINE)
}

/// `traverse_line/2`: the lowest and highest line in a quoted expression, starting from `acc`.
pub trait Lines {
    fn traverse_line(&self, acc: (i64, i64)) -> (i64, i64);
}

fn traverse_all<T: Lines>(items: &[T], acc: (i64, i64)) -> (i64, i64) {
    items.iter().fold(acc, |acc, item| item.traverse_line(acc))
}

impl Lines for Q {
    fn traverse_line(&self, acc: (i64, i64)) -> (i64, i64) {
        match self {
            Q::Node { form, meta, args } => {
                let acc = match meta.int("line") {
                    Some(line) => (acc.0.min(line), acc.1.max(line)),
                    None => acc,
                };
                let acc = form.traverse_line(acc);
                match args {
                    Args::List(list) => traverse_all(list, acc),
                    Args::Context(_) => acc,
                }
            }
            Q::Tuple2(left, right) => right.traverse_line(left.traverse_line(acc)),
            Q::List(items) => traverse_all(items, acc),
            _ => acc,
        }
    }
}

impl Lines for Operand {
    /// An operand is `{{kind, context}, arg}`: only the argument carries lines.
    fn traverse_line(&self, acc: (i64, i64)) -> (i64, i64) {
        self.arg.traverse_line(acc)
    }
}

/// `to_algebra/2`: formats the comments and sets them in the state, then formats the block.
pub fn to_algebra(quoted: &Q, comments: &[Comment], state: State) -> Doc {
    let state = State {
        comments: format_comments(comments),
        ..state
    };
    block_to_algebra(quoted, MIN_LINE, MAX_LINE, state).0
}

/// `format_comment/1` then `gather_comments/1`.
fn format_comments(comments: &[Comment]) -> Vec<FComment> {
    let formatted = comments
        .iter()
        .map(|comment| FComment {
            line: i64::from(comment.line),
            previous_eol_count: comment.previous_eol_count,
            next_eol_count: comment.next_eol_count,
            text: Doc::Text(format_comment_text(&comment.text)),
        })
        .collect();
    gather_comments(formatted)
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
    match text.strip_prefix('#') {
        Some(rest) => format!("# {rest}"),
        None => text.to_string(),
    }
}

/// `gather_comments/1`: comments on adjacent lines become one document, joined by line breaks.
/// A comment with no newline before it is given two.
fn gather_comments(comments: Vec<FComment>) -> Vec<FComment> {
    let mut out = Vec::with_capacity(comments.len());
    let mut index = 0;
    while index < comments.len() {
        let head = comments[index].clone();
        index += 1;
        if head.previous_eol_count == 0 {
            out.push(FComment {
                previous_eol_count: 2,
                ..head
            });
            continue;
        }
        let mut line = head.line + 1;
        let mut next_eol_count = head.next_eol_count;
        let mut doc = head.text.clone();
        while index < comments.len()
            && comments[index].line == line
            && comments[index].previous_eol_count != 0
        {
            next_eol_count = comments[index].next_eol_count;
            doc = line_between(doc, comments[index].text.clone());
            line += 1;
            index += 1;
        }
        out.push(FComment {
            next_eol_count,
            text: doc,
            ..head
        });
    }
    out
}

/// `quoted_to_algebra_with_comments/6`. Returns the documents of the arguments, whether a comment
/// was emitted, and the state with the comments of this range removed.
pub fn quoted_to_algebra_with_comments<T: Lines>(
    args: &[T],
    acc: Vec<Item>,
    min_line: i64,
    max_line: i64,
    mut state: State,
    mut fun: impl FnMut(&T, &[T], State) -> (Item, State),
) -> (Vec<Doc>, bool, State) {
    // Comments before the range belong to the caller: they are put back after this range.
    let split = state
        .comments
        .iter()
        .take_while(|comment| comment.line <= min_line)
        .count();
    let rest = state.comments.split_off(split);
    let pre_comments = std::mem::replace(&mut state.comments, rest);

    let (items, comments, mut state) = if state.comments.is_empty() {
        each_quoted_to_algebra_without_comments(args, acc, state, &mut fun)
    } else {
        each_quoted_to_algebra_with_comments(args, acc, max_line, state, false, &mut fun)
    };

    let docs = merge_algebra_with_comments(&items);
    state.comments = pre_comments.into_iter().chain(state.comments).collect();
    (docs, comments, state)
}

/// `each_quoted_to_algebra_without_comments/4`. The accumulator holds the documents in order.
fn each_quoted_to_algebra_without_comments<T>(
    args: &[T],
    mut acc: Vec<Item>,
    mut state: State,
    fun: &mut impl FnMut(&T, &[T], State) -> (Item, State),
) -> (Vec<Item>, bool, State) {
    for (index, arg) in args.iter().enumerate() {
        let (doc_triplet, next) = fun(arg, &args[index + 1..], state);
        state = next;
        acc.push(doc_triplet);
    }
    (acc, false, state)
}

/// `each_quoted_to_algebra_with_comments/6`.
fn each_quoted_to_algebra_with_comments<T: Lines>(
    args: &[T],
    mut acc: Vec<Item>,
    max_line: i64,
    mut state: State,
    mut comments_flag: bool,
    fun: &mut impl FnMut(&T, &[T], State) -> (Item, State),
) -> (Vec<Item>, bool, State) {
    for (index, arg) in args.iter().enumerate() {
        let rest = &args[index + 1..];
        let (doc_start, doc_end) = arg.traverse_line((MAX_LINE, MIN_LINE));
        if (doc_start, doc_end) == (MAX_LINE, MIN_LINE) {
            let (doc_triplet, next) = fun(arg, rest, state);
            state = next;
            acc.push(doc_triplet);
            continue;
        }

        extract_comments_before(doc_start, &mut acc, &mut state.comments, &mut comments_flag);
        let (doc_triplet, next) = fun(arg, rest, state);
        state = next;
        extract_comments_trailing(
            doc_start,
            doc_end,
            &mut acc,
            &mut state.comments,
            &mut comments_flag,
        );
        acc.push(adjust_trailing_newlines(
            doc_triplet,
            doc_end,
            &state.comments,
        ));
    }
    extract_comments_before(max_line, &mut acc, &mut state.comments, &mut comments_flag);
    (acc, comments_flag, state)
}

/// `extract_comments_before/4`: emits the comments that start before `max`.
fn extract_comments_before(
    max: i64,
    acc: &mut Vec<Item>,
    comments: &mut Vec<FComment>,
    comments_flag: &mut bool,
) {
    let count = comments
        .iter()
        .take_while(|comment| comment.line < max)
        .count();
    if count > 0 {
        *comments_flag = true;
    }
    for comment in comments.drain(..count) {
        add_previous_to_acc(acc, comment.previous_eol_count);
        acc.push((comment.text, empty(), comment.next_eol_count));
    }
}

/// `add_previous_to_acc/2`: the last document gets at least `previous` newlines before a comment.
fn add_previous_to_acc(acc: &mut [Item], previous: u32) {
    if let Some(head) = acc.last_mut() {
        if head.2 < previous {
            head.2 = previous;
        }
    }
}

/// `extract_comments_trailing/5`: emits the comments that lie within the lines of an argument.
fn extract_comments_trailing(
    min: i64,
    max: i64,
    acc: &mut Vec<Item>,
    comments: &mut Vec<FComment>,
    comments_flag: &mut bool,
) {
    let count = comments
        .iter()
        .take_while(|comment| comment.line >= min && comment.line <= max)
        .count();
    if count > 0 {
        *comments_flag = true;
    }
    for comment in comments.drain(..count) {
        acc.push((comment.text, empty(), 1));
    }
}

/// If the document is immediately followed by a comment which is followed by newlines, its
/// newlines did not consider the comment, so they are reduced to one.
fn adjust_trailing_newlines(doc_triplet: Item, doc_end: i64, comments: &[FComment]) -> Item {
    let (doc, next_line, newlines) = doc_triplet;
    match comments.first() {
        Some(comment) if newlines > 1 && comment.line == doc_end + 1 => (doc, next_line, 1),
        _ => (doc, next_line, newlines),
    }
}

/// `merge_algebra_with_comments/2`: the line rules of the formatter (`{doc, next_line, newlines}`).
pub fn merge_algebra_with_comments(items: &[Item]) -> Vec<Doc> {
    let mut out = Vec::with_capacity(items.len());
    let mut left = empty();
    for (index, (doc, next_line, newlines)) in items.iter().enumerate() {
        let right = if *newlines >= 2 {
            line()
        } else {
            next_line.clone()
        };
        let mut doc = if left != empty() {
            concat(left.clone(), doc.clone())
        } else {
            doc.clone()
        };
        if index + 1 < items.len() && right != empty() {
            doc = concat(doc, concat(collapse_lines(2), right.clone()));
        }
        out.push(group(doc));
        left = right;
    }
    out
}

/// `Enum.reduce(docs, &line(&2, &1))`: a left fold of mandatory line breaks.
pub fn fold_line(docs: Vec<Doc>) -> Doc {
    docs.into_iter().reduce(line_between).unwrap_or_else(empty)
}

/// `eol_or_comments?/2`: the expression is written over several lines, or a comment is inside it.
pub fn eol_or_comments(meta: &Meta, state: &State) -> bool {
    if eol(meta, state) {
        return true;
    }
    let min_line = line_of(meta);
    let max_line = closing_line(meta);
    state
        .comments
        .iter()
        .any(|comment| comment.line > min_line && comment.line < max_line)
}
