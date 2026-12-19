//! Port of Elixir's `Inspect.Algebra` (lib/elixir/lib/inspect/algebra.ex).
//!
//! The document model and the layout engine (`format`, `fits?`) follow the
//! Elixir implementation clause by clause, including the `:strict` and `:flex`
//! breaks, the optimistic/pessimistic groups, `force_unfit`, `next_break_fits`,
//! `collapse_lines`, the limit node and the container helpers.
//!
//! Differences from Elixir that follow from the host language:
//! - `Width` is `Option<usize>`, where `None` stands for `:infinity`.
//! - Binaries are `&str`/`String`; byte sizes use `len()`.
//! - `string/1` measures grapheme clusters, as `String.length/1` does.
//! - `color_doc/3` takes already formatted ANSI escape strings instead of
//!   `IO.ANSI` color atoms.
//! - `container_doc` callbacks return a `Doc` only; they cannot return an updated
//!   `Inspect.Opts`, so the remaining limit is threaded by the helper itself.

use unicode_segmentation::UnicodeSegmentation;

/// Maximum width. `None` is `:infinity`.
pub type Width = Option<usize>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakKind {
    Strict,
    Flex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupMode {
    Normal,
    Optimistic,
    Pessimistic,
    Inherit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitsMode {
    Enabled,
    Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nesting {
    Level(usize),
    Cursor,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NestMode {
    Always,
    Break,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doc {
    /// `[]` in Elixir: nothing.
    Nil,
    /// `:doc_line`: a mandatory line break.
    Line,
    /// A binary, measured by its byte size.
    Text(String),
    /// `{:doc_string, s, length}`: measured by the given length.
    Str(String, usize),
    /// `[left | right]`.
    Cons(Box<Doc>, Box<Doc>),
    Break(String, BreakKind),
    Nest(Box<Doc>, Nesting, NestMode),
    Group(Box<Doc>, GroupMode),
    Fits(Box<Doc>, FitsMode),
    Force(Box<Doc>),
    Collapse(usize),
    Color(Box<Doc>, String),
    Limit(Box<Doc>, Width),
}

impl From<&str> for Doc {
    fn from(s: &str) -> Doc {
        Doc::Text(s.to_string())
    }
}

impl From<usize> for Nesting {
    fn from(level: usize) -> Nesting {
        Nesting::Level(level)
    }
}

// Algebra API

pub fn empty() -> Doc {
    Doc::Nil
}

/// `string/1`: the length is the number of grapheme clusters, as `String.length/1` counts them.
pub fn string(s: &str) -> Doc {
    string_with_length(s, s.graphemes(true).count())
}

/// `string/2`: the given length is used when deciding if the document fits.
pub fn string_with_length(s: &str, length: usize) -> Doc {
    Doc::Str(s.to_string(), length)
}

pub fn concat(left: Doc, right: Doc) -> Doc {
    Doc::Cons(Box::new(left), Box::new(right))
}

/// `concat/1`: concatenates a list of documents.
pub fn concat_all(docs: Vec<Doc>) -> Doc {
    fold(docs, concat)
}

/// Disables any rendering limit while rendering the given document.
pub fn no_limit(doc: Doc) -> Doc {
    Doc::Limit(Box::new(doc), None)
}

/// Colors a document with the given color, preceding the document itself.
pub fn color(doc: Doc, color: &str) -> Doc {
    Doc::Color(Box::new(doc), color.to_string())
}

/// Nests the document. `Nesting::Level(0)` returns the document unchanged.
pub fn nest(doc: Doc, level: Nesting, mode: NestMode) -> Doc {
    match level {
        Nesting::Level(0) => doc,
        _ => Doc::Nest(Box::new(doc), level, mode),
    }
}

/// `break/1`: a break rendered as a newline or as `s`, depending on the mode.
pub fn break_(s: &str) -> Doc {
    Doc::Break(s.to_string(), BreakKind::Strict)
}

/// `collapse_lines/1`: collapses newlines and whitespace following this node,
/// emitting up to `max` newlines.
pub fn collapse_lines(max: usize) -> Doc {
    assert!(max > 0, "collapse_lines/1 expects a positive integer");
    Doc::Collapse(max)
}

/// `next_break_fits/2` (deprecated in Elixir in favour of `group` modes).
pub fn next_break_fits(doc: Doc, mode: FitsMode) -> Doc {
    Doc::Fits(Box::new(doc), mode)
}

/// `force_unfit/1`: forces the current group to be unfit.
pub fn force_unfit(doc: Doc) -> Doc {
    Doc::Force(Box::new(doc))
}

/// `flex_break/1`: like `break_/1` but re-evaluated when rendered.
pub fn flex_break(s: &str) -> Doc {
    Doc::Break(s.to_string(), BreakKind::Flex)
}

/// `flex_glue/3`: glues two documents with a flex break in between.
pub fn flex_glue(left: Doc, s: &str, right: Doc) -> Doc {
    concat(left, concat(flex_break(s), right))
}

/// `glue/3`: glues two documents with a strict break in between.
pub fn glue(left: Doc, s: &str, right: Doc) -> Doc {
    concat(left, concat(break_(s), right))
}

/// `group/1` in the default `:normal` mode.
pub fn group(doc: Doc) -> Doc {
    group_with(doc, GroupMode::Normal)
}

/// `group/2` with an explicit mode.
pub fn group_with(doc: Doc, mode: GroupMode) -> Doc {
    Doc::Group(Box::new(doc), mode)
}

/// `space/2`: inserts a mandatory single space between two documents.
pub fn space(left: Doc, right: Doc) -> Doc {
    concat(left, concat(Doc::from(" "), right))
}

/// `line/0`: a mandatory line break.
pub fn line() -> Doc {
    Doc::Line
}

/// `line/2`: a mandatory line break between two documents.
pub fn line_between(left: Doc, right: Doc) -> Doc {
    concat(left, concat(Doc::Line, right))
}

/// `fold/2`: folds documents from the right, using the last one as the initial
/// accumulator.
pub fn fold(docs: Vec<Doc>, f: impl Fn(Doc, Doc) -> Doc) -> Doc {
    let mut iter = docs.into_iter().rev();
    let Some(mut acc) = iter.next() else {
        return Doc::Nil;
    };
    for doc in iter {
        acc = f(doc, acc);
    }
    acc
}

/// `color_doc/3`: colors a document if `key` has a color in `syntax_colors`.
/// Colors are already formatted ANSI escape sequences. The `reset` entry, when
/// present, is used after the document, otherwise `\x1b[0m` is used.
pub fn color_doc(doc: Doc, key: &str, syntax_colors: &[(&str, &str)]) -> Doc {
    match lookup(syntax_colors, key) {
        Some(precolor) => {
            let postcolor = lookup(syntax_colors, "reset").unwrap_or("\x1b[0m");
            concat(color(doc, precolor), color(Doc::Nil, postcolor))
        }
        None => doc,
    }
}

fn lookup<'a>(colors: &[(&str, &'a str)], key: &str) -> Option<&'a str> {
    colors.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

// Containers

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerBreak {
    Strict,
    Flex,
    Maybe,
}

#[derive(Debug, Clone, Copy)]
pub struct ContainerOpts<'a> {
    pub separator: &'a str,
    pub break_mode: ContainerBreak,
}

impl Default for ContainerOpts<'_> {
    fn default() -> Self {
        ContainerOpts {
            separator: ",",
            break_mode: ContainerBreak::Maybe,
        }
    }
}

/// `container_doc_with_opts/6`. Wraps `items` in `left` and `right`.
///
/// `tail` is the improper tail of the list (`[x1, ..., xn | tail]`), in which
/// case the last item is joined to the tail with `" |"`. It is `None` for
/// proper lists. Returns the document and the remaining limit.
pub fn container_doc_with_limit<T>(
    left: Doc,
    items: &[T],
    tail: Option<&T>,
    right: Doc,
    limit: Width,
    mut fun: impl FnMut(&T, Width) -> Doc,
    opts: ContainerOpts<'_>,
) -> (Doc, Width) {
    if items.is_empty() {
        assert!(
            tail.is_none(),
            "an improper container needs at least one item"
        );
        return (concat(left, right), limit);
    }

    let simple_init = opts.break_mode == ContainerBreak::Maybe;
    let (docs, simple, limit) = container_each(items, tail, limit, &mut fun, simple_init);
    let flex = simple || opts.break_mode == ContainerBreak::Flex;
    let docs = fold(docs, |a, b| join(a, b, flex, opts.separator));

    let result = if flex {
        group(concat(
            concat(left, nest(docs, Nesting::Level(1), NestMode::Always)),
            right,
        ))
    } else {
        group(glue(
            nest(glue(left, "", docs), Nesting::Level(2), NestMode::Always),
            "",
            right,
        ))
    };
    (result, limit)
}

/// `container_doc/6`: like `container_doc_with_limit` but returns only the document.
pub fn container_doc<T>(
    left: Doc,
    items: &[T],
    tail: Option<&T>,
    right: Doc,
    limit: Width,
    fun: impl FnMut(&T, Width) -> Doc,
    opts: ContainerOpts<'_>,
) -> Doc {
    container_doc_with_limit(left, items, tail, right, limit, fun, opts).0
}

fn container_each<T>(
    items: &[T],
    tail: Option<&T>,
    mut limit: Width,
    fun: &mut impl FnMut(&T, Width) -> Doc,
    mut simple: bool,
) -> (Vec<Doc>, bool, Width) {
    let mut docs = Vec::with_capacity(items.len());
    for (idx, term) in items.iter().enumerate() {
        if limit == Some(0) {
            docs.push(Doc::from("..."));
            return (docs, simple, limit);
        }

        if let (Some(tail), true) = (tail, idx + 1 == items.len()) {
            let (left, after_left) = call_container_fun(fun, term, limit);
            let (right, _) = call_container_fun(fun, tail, after_left);
            simple = simple && simple_doc(&left) && simple_doc(&right);
            docs.push(join(left, right, simple, " |"));
            return (docs, simple, after_left);
        }

        let (doc, after) = call_container_fun(fun, term, limit);
        simple = simple && simple_doc(&doc);
        docs.push(doc);
        limit = after;
    }
    (docs, simple, limit)
}

/// Calls the callback with the limit decremented, unless the callback returns
/// `Nil`, which costs nothing. An exhausted or infinite limit is passed as is.
fn call_container_fun<T>(
    fun: &mut impl FnMut(&T, Width) -> Doc,
    term: &T,
    limit: Width,
) -> (Doc, Width) {
    match limit {
        Some(n) if n > 0 => {
            let changed = Some(n - 1);
            let doc = fun(term, changed);
            if doc == Doc::Nil {
                (doc, limit)
            } else {
                (doc, changed)
            }
        }
        _ => (fun(term, limit), limit),
    }
}

fn join(left: Doc, right: Doc, flex: bool, separator: &str) -> Doc {
    match (left, right) {
        (Doc::Nil, Doc::Nil) => Doc::Nil,
        (left, Doc::Nil) => left,
        (Doc::Nil, right) => right,
        (left, right) if flex => flex_glue(concat(left, Doc::from(separator)), " ", right),
        (left, right) => glue(concat(left, Doc::from(separator)), " ", right),
    }
}

fn simple_doc(doc: &Doc) -> bool {
    match doc {
        Doc::Cons(left, right) => simple_doc(left) && simple_doc(right),
        Doc::Color(doc, _) => simple_doc(doc),
        Doc::Str(..) | Doc::Nil | Doc::Text(_) => true,
        _ => false,
    }
}

// Layout

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Breaks are spaces, and a break may still break.
    Flat,
    /// Breaks are newlines.
    Break,
    /// Like `Flat`, but a break is not allowed to enter break mode while fitting.
    FlatNoBreak,
    /// Like `Break`, but a break is not allowed to enter flat mode while fitting.
    BreakNoFlat,
}

/// A stack entry of the layout engine.
#[derive(Debug, Clone, Copy)]
enum Entry<'a> {
    /// A document to render with its indentation and mode.
    Item(usize, Mode, &'a Doc),
    /// Marks the end of a group during rendering.
    GroupOver,
    /// Restores a finite width once a limit node has been rendered.
    Restore(usize),
    /// Only used while fitting: restores the `b?` flag once a group is done.
    Tail(bool),
}

/// Output of the layout engine. A collapse node is kept as a marker until the
/// whole output is known: the output after it is collapsed, as Elixir's
/// recursive `format/7` does, but without recursing once per collapse.
enum Chunk {
    Text(String),
    Collapse(usize, usize),
}

/// Formats a document for the given width, as `format/2` does in Elixir.
pub fn format(doc: &Doc, width: Width) -> String {
    let mut stack = vec![Entry::Item(0, Mode::Flat, doc)];
    let mut chunks = Vec::new();
    format_stack(width, 0, &mut stack, &mut chunks, String::new());
    resolve(chunks)
}

/// Applies every collapse, innermost (last in the output) first. A collapse removes the
/// newlines and indentation that open the output after it, then emits the newlines it kept.
fn resolve(chunks: Vec<Chunk>) -> String {
    let mut rev: Vec<Chunk> = Vec::with_capacity(chunks.len());
    for chunk in chunks.into_iter().rev() {
        match chunk {
            Chunk::Text(s) => rev.push(Chunk::Text(s)),
            Chunk::Collapse(max, i) => {
                let mut count = 0;
                for later in rev.iter_mut().rev() {
                    match later {
                        Chunk::Text(s) => {
                            while s.starts_with('\n') {
                                *s = s[1..].trim_start_matches(' ').to_string();
                                count += 1;
                            }
                            if !s.is_empty() {
                                break;
                            }
                        }
                        Chunk::Collapse(..) => break,
                    }
                }
                rev.push(Chunk::Text(spaces(i)));
                rev.push(Chunk::Text(newlines(max.min(count))));
            }
        }
    }
    rev.iter().rev().fold(String::new(), |mut out, chunk| {
        if let Chunk::Text(s) = chunk {
            out.push_str(s);
        }
        out
    })
}

fn format_stack<'a>(
    mut w: Width,
    mut k: usize,
    stack: &mut Vec<Entry<'a>>,
    out: &mut Vec<Chunk>,
    mut acc: String,
) {
    while let Some(entry) = stack.pop() {
        let (mut i, mut m, mut doc) = match entry {
            Entry::GroupOver | Entry::Tail(_) => continue,
            Entry::Restore(n) => {
                w = Some(n);
                continue;
            }
            Entry::Item(i, m, doc) => (i, m, doc),
        };

        loop {
            match doc {
                Doc::Nil => break,
                Doc::Line => {
                    acc.push('\n');
                    acc.push_str(&spaces(i));
                    k = i;
                    break;
                }
                Doc::Cons(x, y) => {
                    stack.push(Entry::Item(i, m, y));
                    doc = &**x;
                }
                Doc::Color(x, c) => {
                    acc.push_str(c);
                    doc = &**x;
                }
                Doc::Str(s, l) => {
                    acc.push_str(s);
                    k += l;
                    break;
                }
                Doc::Text(s) => {
                    acc.push_str(s);
                    k += s.len();
                    break;
                }
                Doc::Force(x) | Doc::Fits(x, _) => doc = &**x,
                Doc::Collapse(max) => {
                    // The rest of the document is rendered at column `i`, and its
                    // output is collapsed, as in the Elixir implementation.
                    out.push(Chunk::Text(std::mem::take(&mut acc)));
                    out.push(Chunk::Collapse(*max, i));
                    k = i;
                    break;
                }
                Doc::Break(s, BreakKind::Flex) => {
                    k += s.len();
                    if w.is_none() || m == Mode::Flat || fits(w, k, true, None, &stack[..]) {
                        acc.push_str(s);
                    } else {
                        acc.push('\n');
                        acc.push_str(&spaces(i));
                        k = i;
                    }
                    break;
                }
                Doc::Break(s, BreakKind::Strict) => {
                    if m == Mode::Break {
                        acc.push('\n');
                        acc.push_str(&spaces(i));
                        k = i;
                    } else {
                        acc.push_str(s);
                        k += s.len();
                    }
                    break;
                }
                Doc::Nest(x, j, nest_mode) => {
                    if *nest_mode == NestMode::Always
                        || (*nest_mode == NestMode::Break && m == Mode::Break)
                    {
                        i = apply_nesting(i, k, *j);
                    }
                    doc = &**x;
                }
                Doc::Group(x, GroupMode::Inherit) if m == Mode::Break => doc = &**x,
                Doc::Group(x, GroupMode::Optimistic) if m == Mode::Flat => {
                    let flat =
                        w.is_none() || fits(w, k, false, Some((i, Mode::Flat, &**x)), &stack[..]);
                    stack.push(Entry::GroupOver);
                    m = if flat { Mode::Flat } else { Mode::Break };
                    doc = &**x;
                }
                Doc::Group(x, _) => {
                    let flat = w.is_none() || fits(w, k, false, Some((i, Mode::Flat, &**x)), &[]);
                    stack.push(Entry::GroupOver);
                    m = if flat { Mode::Flat } else { Mode::Break };
                    doc = &**x;
                }
                Doc::Limit(x, None) if w.is_some() => {
                    stack.push(Entry::Restore(w.unwrap_or_default()));
                    w = None;
                    m = Mode::Flat;
                    doc = &**x;
                }
                Doc::Limit(x, limit) => {
                    w = *limit;
                    doc = &**x;
                }
            }
        }
    }
    out.push(Chunk::Text(acc));
}

/// Decides whether the document fits the remaining width. The `first`
/// document is rendered in the given mode, followed by the entries of `base`
/// (the rendering stack, read from the top). Nothing is popped from `base`.
fn fits<'a>(
    mut w: Width,
    mut k: usize,
    mut b: bool,
    first: Option<(usize, Mode, &'a Doc)>,
    base: &[Entry<'a>],
) -> bool {
    let mut extra: Vec<Entry<'a>> = Vec::new();
    let mut base_pos = base.len();
    let mut cur = first;

    loop {
        // A document overflows only once a break is known to follow it: a large document
        // without breaks has no option but fitting its current line (fits?/4 in 1.20.5).
        if let Some(wv) = w {
            if b && k > wv {
                return false;
            }
        }
        let (i, m, doc) = match cur.take() {
            Some(current) => current,
            None => {
                let entry = match extra.pop() {
                    Some(entry) => entry,
                    None => {
                        if base_pos == 0 {
                            return true;
                        }
                        base_pos -= 1;
                        base[base_pos]
                    }
                };
                match entry {
                    Entry::GroupOver => return b,
                    Entry::Tail(restored) => {
                        b = restored;
                        continue;
                    }
                    Entry::Restore(n) => {
                        w = Some(n);
                        continue;
                    }
                    Entry::Item(i, m, doc) => (i, m, doc),
                }
            }
        };

        match (doc, m) {
            (Doc::Fits(x, FitsMode::Disabled), _) => cur = Some((i, Mode::FlatNoBreak, &**x)),
            (Doc::Fits(x, _), Mode::FlatNoBreak) => cur = Some((i, Mode::FlatNoBreak, &**x)),
            (Doc::Group(x, GroupMode::Pessimistic), _) => cur = Some((i, Mode::FlatNoBreak, &**x)),
            (Doc::Group(x, _), Mode::FlatNoBreak) => cur = Some((i, Mode::FlatNoBreak, &**x)),
            (Doc::Fits(x, FitsMode::Enabled), _) => cur = Some((i, Mode::BreakNoFlat, &**x)),
            (Doc::Group(x, GroupMode::Optimistic), _) => cur = Some((i, Mode::BreakNoFlat, &**x)),
            (Doc::Force(x), Mode::BreakNoFlat) => cur = Some((i, Mode::BreakNoFlat, &**x)),
            (Doc::Break(..), Mode::BreakNoFlat) => return true,
            (Doc::Line, Mode::BreakNoFlat) => return true,
            (Doc::Break(..), Mode::Break) => return true,
            (Doc::Line, Mode::Break) => return true,
            (Doc::Group(x, _), Mode::Break) => {
                extra.push(Entry::Tail(b));
                cur = Some((i, Mode::Flat, &**x));
            }
            (Doc::Line, _) => {
                k = i;
                b = false;
            }
            (Doc::Nil, _) => {}
            (Doc::Collapse(_), _) => k = i,
            (Doc::Color(x, _), _) => cur = Some((i, m, &**x)),
            (Doc::Str(_, l), _) => k += l,
            (Doc::Text(s), _) => k += s.len(),
            (Doc::Force(_), _) => return false,
            (Doc::Break(s, _), _) => {
                k += s.len();
                b = true;
            }
            (Doc::Nest(x, _, NestMode::Break), _) => cur = Some((i, m, &**x)),
            (Doc::Nest(x, j, _), _) => cur = Some((apply_nesting(i, k, *j), m, &**x)),
            (Doc::Cons(x, y), _) => {
                extra.push(Entry::Item(i, m, y));
                cur = Some((i, m, &**x));
            }
            (Doc::Group(x, _), _) => {
                extra.push(Entry::Tail(b));
                cur = Some((i, m, &**x));
            }
            (Doc::Limit(x, None), _) if w.is_some() => {
                extra.push(Entry::Restore(w.unwrap_or_default()));
                w = None;
                cur = Some((i, Mode::Flat, &**x));
            }
            (Doc::Limit(x, limit), _) => {
                w = *limit;
                cur = Some((i, m, &**x));
            }
        }
    }
}

fn apply_nesting(i: usize, k: usize, nesting: Nesting) -> usize {
    match nesting {
        Nesting::Cursor => k,
        Nesting::Reset => 0,
        Nesting::Level(n) => i + n,
    }
}

fn spaces(n: usize) -> String {
    " ".repeat(n)
}

fn newlines(n: usize) -> String {
    "\n".repeat(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    trait Pipe: Sized {
        fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
            f(self)
        }
    }

    impl<T> Pipe for T {}

    fn render(doc: Doc, limit: Width) -> String {
        format(&group(doc), limit)
    }

    fn sm(items: &[Doc], tail: Option<&Doc>) -> Doc {
        container_doc(
            Doc::from("["),
            items,
            tail,
            Doc::from("]"),
            Some(200),
            |d, _| d.clone(),
            ContainerOpts::default(),
        )
    }

    #[test]
    fn empty_doc() {
        assert_eq!(empty(), Doc::Nil);
        assert_eq!(render(empty(), Some(80)), "");
    }

    #[test]
    fn strict_break_doc() {
        assert_eq!(
            break_("break"),
            Doc::Break("break".into(), BreakKind::Strict)
        );
        assert_eq!(break_(""), Doc::Break("".into(), BreakKind::Strict));
        assert_eq!(render(break_("_"), Some(80)), "_");
        assert_eq!(
            render(
                glue("foo".into(), " ", glue("bar".into(), " ", "baz".into())),
                Some(10)
            ),
            "foo\nbar\nbaz"
        );
    }

    #[test]
    fn flex_break_doc() {
        assert_eq!(
            flex_break("break"),
            Doc::Break("break".into(), BreakKind::Flex)
        );
        assert_eq!(flex_break(""), Doc::Break("".into(), BreakKind::Flex));
        assert_eq!(render(flex_break("_"), Some(80)), "_");
        assert_eq!(
            render(
                flex_glue(
                    "foo".into(),
                    " ",
                    flex_glue("bar".into(), " ", "baz".into())
                ),
                Some(10)
            ),
            "foo bar\nbaz"
        );
    }

    #[test]
    fn glue_doc() {
        assert_eq!(
            glue("a".into(), "->", "b".into()),
            concat(
                "a".into(),
                concat(Doc::Break("->".into(), BreakKind::Strict), "b".into())
            )
        );
        assert_eq!(
            glue("a".into(), " ", "b".into()),
            glue("a".into(), " ", "b".into())
        );
    }

    #[test]
    fn flex_glue_doc() {
        assert_eq!(
            flex_glue("a".into(), "->", "b".into()),
            concat(
                "a".into(),
                concat(Doc::Break("->".into(), BreakKind::Flex), "b".into())
            )
        );
    }

    #[test]
    fn binary_doc() {
        assert_eq!(render("_".into(), Some(80)), "_");
    }

    #[test]
    fn string_doc() {
        assert_eq!(string("ólá"), Doc::Str("ólá".into(), 3));
        assert_eq!(string("e\u{301}"), Doc::Str("e\u{301}".into(), 1));
        let doc = glue(string("olá"), " ", string("mundo"));
        assert_eq!(render(doc, Some(9)), "olá mundo");
    }

    #[test]
    fn space_doc() {
        assert_eq!(
            space("a".into(), "b".into()),
            concat("a".into(), concat(" ".into(), "b".into()))
        );
    }

    #[test]
    fn always_nest_doc() {
        assert_eq!(
            nest(empty(), Nesting::Level(1), NestMode::Always),
            Doc::Nest(Box::new(Doc::Nil), Nesting::Level(1), NestMode::Always)
        );
        assert_eq!(nest(empty(), Nesting::Level(0), NestMode::Always), Doc::Nil);
        assert_eq!(
            render(
                nest("a".into(), Nesting::Level(1), NestMode::Always),
                Some(80)
            ),
            "a"
        );
        assert_eq!(
            render(
                nest(
                    glue("a".into(), " ", "b".into()),
                    Nesting::Level(1),
                    NestMode::Always
                ),
                Some(2)
            ),
            "a\n b"
        );
        assert_eq!(
            render(
                nest(
                    line_between("a".into(), "b".into()),
                    Nesting::Level(1),
                    NestMode::Always
                ),
                Some(20)
            ),
            "a\n b"
        );
    }

    #[test]
    fn break_nest_doc() {
        assert_eq!(
            nest(empty(), Nesting::Level(1), NestMode::Break),
            Doc::Nest(Box::new(Doc::Nil), Nesting::Level(1), NestMode::Break)
        );
        assert_eq!(nest(empty(), Nesting::Level(0), NestMode::Break), Doc::Nil);
        assert_eq!(
            render(
                nest("a".into(), Nesting::Level(1), NestMode::Break),
                Some(80)
            ),
            "a"
        );
        assert_eq!(
            render(
                nest(
                    glue("a".into(), " ", "b".into()),
                    Nesting::Level(1),
                    NestMode::Break
                ),
                Some(2)
            ),
            "a\n b"
        );
        assert_eq!(
            render(
                nest(
                    line_between("a".into(), "b".into()),
                    Nesting::Level(1),
                    NestMode::Break
                ),
                Some(20)
            ),
            "a\nb"
        );
    }

    #[test]
    fn cursor_nest_doc() {
        assert_eq!(
            nest(empty(), Nesting::Cursor, NestMode::Always),
            Doc::Nest(Box::new(Doc::Nil), Nesting::Cursor, NestMode::Always)
        );
        assert_eq!(
            render(
                nest("a".into(), Nesting::Cursor, NestMode::Always),
                Some(80)
            ),
            "a"
        );
        assert_eq!(
            render(
                concat(
                    "prefix ".into(),
                    nest(
                        glue("a".into(), " ", "b".into()),
                        Nesting::Cursor,
                        NestMode::Always
                    )
                ),
                Some(2)
            ),
            "prefix a\n       b"
        );
        assert_eq!(
            render(
                concat(
                    "prefix ".into(),
                    nest(
                        line_between("a".into(), "b".into()),
                        Nesting::Cursor,
                        NestMode::Always
                    )
                ),
                Some(2)
            ),
            "prefix a\n       b"
        );
    }

    #[test]
    fn reset_nest_doc() {
        assert_eq!(
            nest(empty(), Nesting::Reset, NestMode::Always),
            Doc::Nest(Box::new(Doc::Nil), Nesting::Reset, NestMode::Always)
        );
        assert_eq!(
            render(nest("a".into(), Nesting::Reset, NestMode::Always), Some(80)),
            "a"
        );
        assert_eq!(
            render(
                nest(
                    nest(
                        glue("a".into(), " ", "b".into()),
                        Nesting::Reset,
                        NestMode::Always
                    ),
                    Nesting::Level(10),
                    NestMode::Always
                ),
                Some(2)
            ),
            "a\nb"
        );
        assert_eq!(
            render(
                nest(
                    nest(
                        line_between("a".into(), "b".into()),
                        Nesting::Reset,
                        NestMode::Always
                    ),
                    Nesting::Level(10),
                    NestMode::Always
                ),
                Some(2)
            ),
            "a\nb"
        );
    }

    #[test]
    fn color_doc_test() {
        assert_eq!(color_doc(empty(), "atom", &[]), empty());
        assert_eq!(
            color_doc(empty(), "atom", &[("regex", "\x1b[31m")]),
            empty()
        );

        let colors = [("atom", "\x1b[31m")];
        let expected = concat(
            Doc::Color(Box::new("Hi".into()), "\x1b[31m".into()),
            Doc::Color(Box::new(Doc::Nil), "\x1b[0m".into()),
        );
        assert_eq!(color_doc("Hi".into(), "atom", &colors), expected);

        let colors = [("reset", "\x1b[31m")];
        assert_eq!(color_doc(empty(), "atom", &colors), empty());

        let colors = [("number", "\x1b[36m"), ("reset", "\x1b[31m")];
        let expected = concat(
            Doc::Color(Box::new("123".into()), "\x1b[36m".into()),
            Doc::Color(Box::new(Doc::Nil), "\x1b[31m".into()),
        );
        assert_eq!(color_doc("123".into(), "number", &colors), expected);

        let colors = [("atom", "\x1b[36m")];
        assert_eq!(
            render(
                glue(color_doc("AA".into(), "atom", &colors), " ", "BB".into()),
                Some(5)
            ),
            "\x1b[36mAA\x1b[0m BB"
        );
        assert_eq!(
            render(
                glue(color_doc("AA".into(), "atom", &colors), " ", "BB".into()),
                Some(3)
            ),
            "\x1b[36mAA\x1b[0m\nBB"
        );
        assert_eq!(
            render(
                glue("AA".into(), " ", color_doc("BB".into(), "atom", &colors)),
                Some(6)
            ),
            "AA \x1b[36mBB\x1b[0m"
        );
    }

    #[test]
    fn line_doc() {
        assert_eq!(
            line_between("a".into(), "b".into()),
            concat("a".into(), concat(Doc::Line, "b".into()))
        );
        assert_eq!(
            render(
                line_between(
                    glue("aaa".into(), " ", "bbb".into()),
                    glue("ccc".into(), " ", "ddd".into())
                ),
                Some(10)
            ),
            "aaa bbb\nccc ddd"
        );
    }

    #[test]
    fn group_doc() {
        assert_eq!(
            group("ab".into()),
            Doc::Group(Box::new("ab".into()), GroupMode::Normal)
        );
        assert_eq!(
            group(empty()),
            Doc::Group(Box::new(Doc::Nil), GroupMode::Normal)
        );
        let doc = concat(
            glue(
                glue(glue("hello".into(), "", "a".into()), "", "b".into()),
                "",
                "c".into(),
            ),
            "d".into(),
        );
        assert_eq!(render(group(doc), Some(5)), "hello\na\nb\ncd");
    }

    #[test]
    fn group_modes_doc() {
        let doc = glue(glue("hello".into(), " ", "a".into()), " ", "b".into());
        assert_eq!(render(doc.clone(), Some(10)), "hello a b");

        assert_eq!(
            render(glue(doc.clone(), " ", "c".into()).pipe(group), Some(10)),
            "hello\na\nb\nc"
        );
        assert_eq!(
            render(
                group(glue(group(doc.clone()), " ", "c".into())).pipe(|d| glue(d, " ", "d".into())),
                Some(10)
            ),
            "hello a b\nc\nd"
        );
        assert_eq!(
            render(
                glue(
                    group_with(doc.clone(), GroupMode::Optimistic),
                    " ",
                    "c".into()
                )
                .pipe(group)
                .pipe(|d| glue(d, " ", "d".into())),
                Some(10)
            ),
            "hello\na\nb c d"
        );
        assert_eq!(
            render(
                group_with(doc.clone(), GroupMode::Optimistic)
                    .pipe(|d| glue(d, " ", "c".into()))
                    .pipe(|d| group_with(d, GroupMode::Pessimistic))
                    .pipe(|d| glue(d, " ", "d".into())),
                Some(10)
            ),
            "hello\na\nb c\nd"
        );
    }

    #[test]
    fn optimistic_groups_fit_their_own_content_when_parent_breaks() {
        let child = glue("a".into(), " ", "b".into());
        assert_eq!(
            render(
                group(glue("hello".into(), " ", group(child.clone()))),
                Some(5)
            ),
            "hello\na b"
        );
        assert_eq!(
            render(
                group(glue(
                    "hello".into(),
                    " ",
                    group_with(child, GroupMode::Optimistic)
                )),
                Some(5)
            ),
            "hello\na b"
        );
    }

    #[test]
    fn no_limit_doc() {
        let doc = no_limit(group(glue(
            glue("hello".into(), " ", "a".into()),
            " ",
            "b".into(),
        )));
        assert_eq!(render(doc.clone(), Some(5)), "hello a b");
        assert_eq!(render(doc, None), "hello a b");
    }

    #[test]
    fn collapse_lines_test() {
        assert_eq!(collapse_lines(3), Doc::Collapse(3));

        let doc = concat_all(vec![collapse_lines(2), line(), line(), line()]);
        assert_eq!(render(doc.clone(), Some(10)), "\n\n");
        assert_eq!(
            render(nest(doc, Nesting::Level(2), NestMode::Always), Some(10)),
            "\n\n  "
        );

        let doc = concat_all(vec![collapse_lines(2), line(), line()]);
        assert_eq!(render(doc.clone(), Some(10)), "\n\n");
        assert_eq!(
            render(nest(doc, Nesting::Level(2), NestMode::Always), Some(10)),
            "\n\n  "
        );

        let doc = concat_all(vec![collapse_lines(2), line()]);
        assert_eq!(render(doc.clone(), Some(10)), "\n");
        assert_eq!(
            render(nest(doc, Nesting::Level(2), NestMode::Always), Some(10)),
            "\n  "
        );

        let doc = concat_all(vec![
            collapse_lines(2),
            line(),
            "".into(),
            line(),
            "".into(),
            line(),
        ]);
        assert_eq!(render(doc.clone(), Some(10)), "\n\n");
        assert_eq!(
            render(nest(doc, Nesting::Level(2), NestMode::Always), Some(10)),
            "\n\n  "
        );

        let doc = concat_all(vec![
            collapse_lines(2),
            line(),
            "foo".into(),
            line(),
            "bar".into(),
            line(),
        ]);
        assert_eq!(render(doc.clone(), Some(10)), "\nfoo\nbar\n");
        assert_eq!(
            render(nest(doc, Nesting::Level(2), NestMode::Always), Some(10)),
            "\n  foo\n  bar\n  "
        );
    }

    #[test]
    fn force_doc_and_cancel_doc() {
        assert_eq!(force_unfit("ab".into()), Doc::Force(Box::new("ab".into())));
        assert_eq!(force_unfit(empty()), Doc::Force(Box::new(Doc::Nil)));

        let doc = force_unfit(glue(glue("hello".into(), " ", "a".into()), " ", "b".into()));
        assert_eq!(render(doc.clone(), Some(20)), "hello\na\nb");
        assert_eq!(
            render(glue(doc.clone(), " ", "c".into()).pipe(group), Some(20)),
            "hello\na\nb\nc"
        );
        assert_eq!(
            render(
                glue(
                    group_with(doc.clone(), GroupMode::Optimistic),
                    " ",
                    "c".into()
                )
                .pipe(group)
                .pipe(|d| glue(d, " ", "d".into())),
                Some(20)
            ),
            "hello\na\nb c d"
        );
        assert_eq!(
            render(
                glue(
                    group_with(doc.clone(), GroupMode::Optimistic),
                    " ",
                    "c".into()
                )
                .pipe(|d| group_with(d, GroupMode::Pessimistic))
                .pipe(|d| glue(d, " ", "d".into())),
                Some(20)
            ),
            "hello\na\nb c\nd"
        );
    }

    #[test]
    fn formatting_groups_with_lines() {
        let doc = line_between(
            glue("a".into(), " ", "b".into()),
            glue("hello".into(), " ", "world".into()),
        );
        assert_eq!(render(group(doc.clone()), Some(5)), "a\nb\nhello\nworld");
        assert_eq!(render(group(doc), Some(100)), "a b\nhello world");
    }

    #[test]
    fn formatting_with_infinity() {
        let s = "x".repeat(50);
        let doc = group(glue(
            glue(
                glue(
                    glue(s.as_str().into(), ";", s.as_str().into()),
                    ";",
                    s.as_str().into(),
                ),
                ";",
                s.as_str().into(),
            ),
            ";",
            s.as_str().into(),
        ));
        assert_eq!(
            render(doc, None),
            [s.as_str(), ";", &s, ";", &s, ";", &s, ";", &s].concat()
        );
    }

    #[test]
    fn formatting_container_doc_with_empty() {
        assert_eq!(render(sm(&[], None), Some(80)), "[]");
        assert_eq!(render(sm(&[empty()], None), Some(80)), "[]");
        assert_eq!(render(sm(&[empty(), empty()], None), Some(80)), "[]");
        assert_eq!(render(sm(&["a".into()], None), Some(80)), "[a]");
        assert_eq!(render(sm(&["a".into(), empty()], None), Some(80)), "[a]");
        assert_eq!(render(sm(&[empty(), "a".into()], None), Some(80)), "[a]");
        assert_eq!(
            render(sm(&["a".into(), empty(), "b".into()], None), Some(80)),
            "[a, b]"
        );
        assert_eq!(
            render(sm(&[empty(), "a".into(), "b".into()], None), Some(80)),
            "[a, b]"
        );
        assert_eq!(
            render(sm(&["a".into(), "b".into(), empty()], None), Some(80)),
            "[a, b]"
        );
        assert_eq!(
            render(sm(&["a".into(), "b".into()], Some(&"c".into())), Some(80)),
            "[a, b | c]"
        );
        assert_eq!(
            render(sm(&["a".into()], Some(&"b".into())), Some(80)),
            "[a | b]"
        );
        assert_eq!(render(sm(&["a".into()], Some(&empty())), Some(80)), "[a]");
        assert_eq!(render(sm(&[empty()], Some(&"b".into())), Some(80)), "[b]");
    }

    #[test]
    fn formatting_container_doc_with_empty_and_limit() {
        let items: Vec<Doc> = vec!["a".into(), empty(), "b".into()];
        let doc = container_doc(
            "[".into(),
            &items,
            None,
            "]".into(),
            Some(2),
            |d, _| d.clone(),
            ContainerOpts::default(),
        );
        assert_eq!(render(doc, Some(80)), "[a, b]");
    }

    #[test]
    fn container_doc_examples() {
        let fun = |n: &i32, _: Width| Doc::Text(n.to_string());
        let items: Vec<i32> = (1..=5).collect();

        let doc = container_doc(
            "[".into(),
            &items,
            None,
            "]".into(),
            None,
            fun,
            ContainerOpts::default(),
        );
        assert_eq!(format(&doc, Some(5)), "[1,\n 2,\n 3,\n 4,\n 5]");

        let doc = container_doc(
            "[".into(),
            &items,
            None,
            "]".into(),
            Some(3),
            fun,
            ContainerOpts::default(),
        );
        assert_eq!(format(&doc, Some(20)), "[1, 2, 3, ...]");

        let opts = ContainerOpts {
            separator: "!",
            ..ContainerOpts::default()
        };
        let doc = container_doc("[".into(), &items, None, "]".into(), Some(3), fun, opts);
        assert_eq!(format(&doc, Some(20)), "[1! 2! 3! ...]");
    }
}

#[cfg(test)]
mod collapse_depth_tests {
    use super::*;

    #[test]
    fn collapse_over_many_statements_renders_each_statement() {
        let statement = || concat_all(vec![string("x"), collapse_lines(2), line(), line(), line()]);
        let doc = concat_all((0..5000).map(|_| statement()).collect());
        let out = format(&group(doc), None);
        assert_eq!(out.matches('x').count(), 5000);
        assert!(!out.contains("\n\n\n"));
    }
}
