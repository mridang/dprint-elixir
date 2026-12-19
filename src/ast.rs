//! Adapter from the tree-sitter-elixir concrete syntax tree to the shape of
//! Elixir's quoted AST as consumed by `Code.Formatter`.
//!
//! Every node carries the metadata the formatter reads (see [`Meta`]), and
//! comments come back separately with the eol counts `Code.string_to_quoted_with_comments`
//! derives from the token stream. Operator precedence and associativity are not
//! re-implemented here: the grammar already nests operands the way
//! `elixir_parser.yrl` does, so the concrete tree is walked as it is.

use crate::formatter::augmented_binary_op;
use crate::recover::{self, Swaps};
use tree_sitter::{Node, Parser, Tree};

/// A 1-based line and 1-based character column, as Elixir reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pos {
    pub line: u32,
    pub column: u32,
}

/// The `:format` metadata value the formatter checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Keyword list without brackets (`foo a: 1`) or a keyword key (`a:`).
    Keyword,
}

/// `end_of_expression` metadata: the newlines (or `;`) that end an expression
/// followed by another expression in the same body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndOfExpression {
    pub newlines: u32,
    pub pos: Pos,
}

/// Metadata the formatter reads. Keys that do not occur in the formatter are not kept.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Meta {
    /// `:line` and `:column` of the first token of the node. For operators this is the operator.
    pub pos: Pos,
    /// `:closing`: the closing delimiter of call parens, lists, tuples, bitstrings, maps,
    /// parenthesised blocks, parenthesised stab arguments and access brackets.
    /// Present exactly when the construct has brackets or parens.
    pub closing: Option<Pos>,
    /// `:end` of `fn` and `do` blocks.
    pub end: Option<Pos>,
    /// `:end_of_expression`, only on expressions followed by another expression in a body.
    pub end_of_expression: Option<EndOfExpression>,
    /// True for calls and remote names written without parentheses.
    pub no_parens: bool,
    /// `:delimiter` of strings, charlists, sigils and heredocs: `"`, `"""`, `'`, `'''`, `/`, ...
    pub delimiter: Option<String>,
    /// `:token`: source text of integers, floats and chars. Atoms carry no token in Elixir.
    pub token: Option<String>,
    /// `:format`.
    pub format: Option<Format>,
    /// `:newlines`: line breaks directly after the operator (binary operators, `->`, `fn`), or after the
    /// opening bracket, brace, paren or `fn` of a container or call with a line break before its first item.
    pub newlines: u32,
    /// Heredoc indentation: the number of columns before the closing delimiter.
    pub indentation: Option<u32>,
    /// Alias only: `:last` position, the start of the last segment (`Bar` in `Foo.Bar`).
    pub last: Option<Pos>,
    /// Position of the opening bracket of access `[`, map `{` (after `%`), or the `[`/`{` of a list.
    pub open: Option<Pos>,
    /// `:assoc` of the key of a `key => value` pair: the position of the `=>` operator.
    pub assoc: Option<Pos>,
}

/// One part of a quoted literal: raw source text (escapes are not decoded, so the
/// formatter can reprint the literal as written) or an interpolation.
#[derive(Debug, Clone, PartialEq)]
pub enum StrPart {
    Text(String),
    /// `#{expr}`. `begin` is the position of the `#`, `end` the position of the `}`.
    /// `exprs` is empty for `#{}`, and holds every expression of the interpolation otherwise.
    Interpolation {
        begin: Pos,
        end: Pos,
        exprs: Vec<Ast>,
    },
}

/// The formatter-facing AST. Literal nodes that Elixir wraps in `{:__block__, meta, [literal]}`
/// are dedicated variants that carry the same metadata on `meta`.
#[derive(Debug, Clone, PartialEq)]
pub enum Ast {
    /// Identifier, or an operator used as a bare name (`&+/2`, `..`).
    Var {
        meta: Meta,
        name: String,
    },
    /// `Foo` or `Foo.Bar`, with one entry per segment.
    Alias {
        meta: Meta,
        segments: Vec<String>,
    },
    Integer {
        meta: Meta,
    },
    Float {
        meta: Meta,
    },
    Char {
        meta: Meta,
    },
    /// `:foo`, `:+`, and keyword keys (`foo:`, with `format: Keyword`).
    Atom {
        meta: Meta,
    },
    Bool {
        meta: Meta,
        value: bool,
    },
    Nil {
        meta: Meta,
    },
    /// `"..."` and heredocs; `meta.delimiter` is the quote, `meta.indentation` set for heredocs.
    Str {
        meta: Meta,
        parts: Vec<StrPart>,
    },
    /// `:"..."` and keyword keys written `"foo":`.
    QuotedAtom {
        meta: Meta,
        parts: Vec<StrPart>,
    },
    /// `'...'` and `'''...'''`.
    Charlist {
        meta: Meta,
        parts: Vec<StrPart>,
    },
    /// `~name<delim>...<delim>modifiers`. `name` is the sigil letters without `sigil_`.
    Sigil {
        meta: Meta,
        name: String,
        parts: Vec<StrPart>,
        modifiers: String,
    },
    /// `[...]`, or an unbracketed keyword list (`format: Keyword`, no `closing`).
    List {
        meta: Meta,
        items: Vec<Ast>,
    },
    Tuple {
        meta: Meta,
        items: Vec<Ast>,
    },
    Bitstring {
        meta: Meta,
        items: Vec<Ast>,
    },
    /// `%{...}` (`name` is `None`) and `%Name{...}`.
    Map {
        meta: Meta,
        name: Option<Box<Ast>>,
        items: Vec<Ast>,
    },
    /// A keyword pair `key: value`, or a `key => value` association in a map.
    Pair {
        meta: Meta,
        key: Box<Ast>,
        value: Box<Ast>,
    },
    /// `(a; b)` or `(clauses)`.
    Block {
        meta: Meta,
        body: Body,
    },
    /// Calls with or without parens, optionally with a `do ... end` block.
    Call {
        meta: Meta,
        callee: Callee,
        args: Vec<Ast>,
        do_block: Option<DoBlock>,
    },
    /// Binary operator; `meta.pos` is the operator position. Includes `|>`, `..`, `//`, `when`, `::`, `|`, `\\`.
    Binary {
        meta: Meta,
        op: String,
        left: Box<Ast>,
        right: Box<Ast>,
    },
    /// Unary operator including `&`, `@`, `!`, `not`, `^`, and capture `&1`.
    Unary {
        meta: Meta,
        op: String,
        operand: Box<Ast>,
    },
    /// `target[key]`.
    Access {
        meta: Meta,
        target: Box<Ast>,
        key: Box<Ast>,
    },
    /// `fn ... end`.
    Fn {
        meta: Meta,
        clauses: Vec<Clause>,
    },
}

/// What a call is invoked on.
#[derive(Debug, Clone, PartialEq)]
pub enum Callee {
    /// `foo(...)`.
    Local(String),
    /// `Mod.fun(...)`, `mod.fun`, `Mod."quoted"(...)`. `name` is a `Var`, `Str` or `Charlist`.
    Remote {
        target: Box<Ast>,
        dot: Pos,
        name: Box<Ast>,
    },
    /// `f.(...)`.
    Anonymous { target: Box<Ast>, dot: Pos },
    /// Calling the result of another call, as in `f(1)(2)`.
    Expr(Box<Ast>),
    /// `target.{A, B}`: the container alias form. `dot` is the position of the `.`.
    /// The entries are the call's arguments.
    Container { target: Box<Ast>, dot: Pos },
}

/// A stab clause `args when guard -> body`. `meta.pos` is the position of `->`.
#[derive(Debug, Clone, PartialEq)]
pub struct Clause {
    pub meta: Meta,
    pub args: Vec<Ast>,
    pub guard: Option<Box<Ast>>,
    /// Position of the `when` operator when there is a guard.
    pub when_pos: Option<Pos>,
    /// The `newlines` of the `when` operator, counted as for binary operators.
    pub when_newlines: u32,
    pub body: Vec<Ast>,
}

/// The body of a block or a `do` section: plain expressions or stab clauses.
#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Exprs(Vec<Ast>),
    Clauses(Vec<Clause>),
}

/// `do ... [after|rescue|catch|else ...] end`. `meta.pos` is the `do` keyword and `meta.end` the `end`.
#[derive(Debug, Clone, PartialEq)]
pub struct DoBlock {
    pub meta: Meta,
    pub sections: Vec<Section>,
}

/// One keyword section of a `do` block. `meta.pos` is the keyword position.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub meta: Meta,
    pub keyword: String,
    pub body: Body,
}

/// A comment, as `Code.string_to_quoted_with_comments/2` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub line: u32,
    pub column: u32,
    pub previous_eol_count: u32,
    pub next_eol_count: u32,
    /// The comment text from `#` up to, not including, the line break.
    pub text: String,
}

impl Ast {
    pub fn meta(&self) -> &Meta {
        match self {
            Ast::Var { meta, .. }
            | Ast::Alias { meta, .. }
            | Ast::Integer { meta }
            | Ast::Float { meta }
            | Ast::Char { meta }
            | Ast::Atom { meta }
            | Ast::Bool { meta, .. }
            | Ast::Nil { meta }
            | Ast::Str { meta, .. }
            | Ast::QuotedAtom { meta, .. }
            | Ast::Charlist { meta, .. }
            | Ast::Sigil { meta, .. }
            | Ast::List { meta, .. }
            | Ast::Tuple { meta, .. }
            | Ast::Bitstring { meta, .. }
            | Ast::Map { meta, .. }
            | Ast::Pair { meta, .. }
            | Ast::Block { meta, .. }
            | Ast::Call { meta, .. }
            | Ast::Binary { meta, .. }
            | Ast::Unary { meta, .. }
            | Ast::Access { meta, .. }
            | Ast::Fn { meta, .. } => meta,
        }
    }

    pub fn meta_mut(&mut self) -> &mut Meta {
        match self {
            Ast::Var { meta, .. }
            | Ast::Alias { meta, .. }
            | Ast::Integer { meta }
            | Ast::Float { meta }
            | Ast::Char { meta }
            | Ast::Atom { meta }
            | Ast::Bool { meta, .. }
            | Ast::Nil { meta }
            | Ast::Str { meta, .. }
            | Ast::QuotedAtom { meta, .. }
            | Ast::Charlist { meta, .. }
            | Ast::Sigil { meta, .. }
            | Ast::List { meta, .. }
            | Ast::Tuple { meta, .. }
            | Ast::Bitstring { meta, .. }
            | Ast::Map { meta, .. }
            | Ast::Pair { meta, .. }
            | Ast::Block { meta, .. }
            | Ast::Call { meta, .. }
            | Ast::Binary { meta, .. }
            | Ast::Unary { meta, .. }
            | Ast::Access { meta, .. }
            | Ast::Fn { meta, .. } => meta,
        }
    }
}

/// The operand of an `@` the grammar applied the bracket access above: `@@x[1]` and `@(a)[1]`. Elixir
/// takes the bracket for the operand, so the operator goes above the access of it.
fn bracket_operand(n: Node) -> Option<Node> {
    if n.kind() != "unary_operator" || n.child_by_field_name("operator")?.kind() != "@" {
        return None;
    }
    let operand = n.child_by_field_name("operand")?;
    let takes_bracket = match operand.kind() {
        "block" => true,
        "unary_operator" => operand.child_by_field_name("operator")?.kind() == "@",
        _ => false,
    };
    takes_bracket.then_some(operand)
}

/// Parses `src` and returns the formatter AST plus the comments in source order.
///
/// The AST is the expression itself when the file holds one expression, a `Block`
/// holding every top-level expression otherwise, and an empty `Block` for an empty file.
pub fn parse(src: &str) -> Result<(Ast, Vec<Comment>), String> {
    let tree = parse_tree(src)?;
    let root = tree.root_node();
    // The grammar rejects, or misreads, some constructs Elixir accepts: rewrite them to the shape it
    // takes, and read the original text back from the rewritten offsets.
    if let Some((rewritten, swaps)) = recover::recover(src, &tree) {
        let rewritten_tree = parse_tree(&rewritten)?;
        if !rewritten_tree.root_node().has_error() {
            return build(&rewritten, swaps, rewritten_tree.root_node());
        }
    }
    if root.has_error() {
        return Err(syntax_error(&Conv::new(src, Swaps::new()), root));
    }
    build(src, Swaps::new(), root)
}

fn parse_tree(src: &str) -> Result<Tree, String> {
    let mut parser = Parser::new();
    parser
        .set_language(&tree_sitter_elixir::LANGUAGE.into())
        .map_err(|e| e.to_string())?;
    parser
        .parse(src, None)
        .ok_or_else(|| "parse failed".to_string())
}

fn syntax_error(conv: &Conv, root: Node) -> String {
    let at = first_error(root)
        .map(|n| conv.pos(n.start_byte()))
        .unwrap_or_default();
    format!("syntax error at {}:{}", at.line, at.column)
}

fn build(src: &str, swaps: Swaps, root: Node) -> Result<(Ast, Vec<Comment>), String> {
    let conv = Conv::new(src, swaps);
    let ast = conv.source(root)?;
    let comments = conv.comments(root);
    Ok((ast, comments))
}

/// Elixir's `&` binds tighter than the operators that are looser than it (`\\`, `<-`, `when`, `::`,
/// `|` and `=>`), so `&a \\ &b` is `&a \\ &b` with each capture over its own operand. The grammar
/// binds the capture over the whole right-hand chain, so the capture is moved over the chain.
fn capture_of(meta: Meta, operand: Ast) -> Ast {
    match operand {
        Ast::Binary {
            meta: bm,
            op,
            left,
            right,
        } if is_looser_than_capture(&op) => Ast::Binary {
            meta: bm,
            op,
            left: Box::new(capture_of(meta, *left)),
            right,
        },
        other => Ast::Unary {
            meta,
            op: "&".to_string(),
            operand: Box::new(other),
        },
    }
}

fn is_looser_than_capture(op: &str) -> bool {
    matches!(op, "\\\\" | "<-" | "when" | "::" | "|" | "=>")
}

/// `\\` is left-associative: a right operand that is itself a `\\` chain is read as the left one.
fn left_assoc(ast: Ast) -> Ast {
    match ast {
        Ast::Binary {
            meta,
            op,
            left,
            right,
        } if op == "\\\\" => match *right {
            Ast::Binary {
                meta: inner_meta,
                op: inner_op,
                left: inner_left,
                right: inner_right,
            } if inner_op == op => {
                let head = Ast::Binary {
                    meta,
                    op: op.clone(),
                    left,
                    right: inner_left,
                };
                left_assoc(Ast::Binary {
                    meta: inner_meta,
                    op: inner_op,
                    left: Box::new(head),
                    right: inner_right,
                })
            }
            other => Ast::Binary {
                meta,
                op,
                left,
                right: Box::new(other),
            },
        },
        other => other,
    }
}

/// A capture `&operand` the grammar may have bound tighter than the operators around it. `&1` written
/// without a space is the argument capture, which binds to the integer.
fn is_capture(ast: &Ast) -> bool {
    match ast {
        Ast::Unary { meta, op, operand } if op == "&" => match operand.as_ref() {
            Ast::Integer { meta: int } => {
                int.pos.line != meta.pos.line || int.pos.column != meta.pos.column + 1
            }
            _ => true,
        },
        _ => false,
    }
}

/// Moves `wrap` inside a capture: `&(operand)` becomes `&(wrap(operand))`.
fn capture_over(capture: Ast, wrap: impl FnOnce(Ast) -> Ast) -> Ast {
    let Ast::Unary { meta, op, operand } = capture else {
        unreachable!("checked by is_capture")
    };
    Ast::Unary {
        meta,
        op,
        operand: Box::new(wrap(*operand)),
    }
}

/// Elixir's `&` is a unary operator at precedence 90, so its operand runs over every operator
/// that binds tighter: `&(1 + 2).foo/1` is `&((1 + 2).foo / 1)`. The grammar binds the capture
/// to the first operand instead, so each capture is lifted over the access, call and binary
/// operators above it, bottom-up, until it is at the root of the chain.
fn pull_up_capture(ast: Ast) -> Ast {
    match ast {
        Ast::Binary {
            meta,
            op,
            left,
            right,
        } if augmented_binary_op(&op).is_some_and(|(_, p)| p > 90) => {
            let left = pull_up_capture(*left);
            if is_capture(&left) {
                capture_over(left, |operand| Ast::Binary {
                    meta,
                    op,
                    left: Box::new(operand),
                    right,
                })
            } else {
                Ast::Binary {
                    meta,
                    op,
                    left: Box::new(left),
                    right,
                }
            }
        }
        Ast::Access { meta, target, key } => {
            let target = pull_up_capture(*target);
            if is_capture(&target) {
                capture_over(target, |operand| Ast::Access {
                    meta,
                    target: Box::new(operand),
                    key,
                })
            } else {
                Ast::Access {
                    meta,
                    target: Box::new(target),
                    key,
                }
            }
        }
        Ast::Call {
            meta,
            callee: Callee::Remote { target, dot, name },
            args,
            do_block,
        } => {
            let target = pull_up_capture(*target);
            if is_capture(&target) {
                capture_over(target, |operand| Ast::Call {
                    meta,
                    callee: Callee::Remote {
                        target: Box::new(operand),
                        dot,
                        name,
                    },
                    args,
                    do_block,
                })
            } else {
                Ast::Call {
                    meta,
                    callee: Callee::Remote {
                        target: Box::new(target),
                        dot,
                        name,
                    },
                    args,
                    do_block,
                }
            }
        }
        other => other,
    }
}

fn children<'t>(n: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = n.walk();
    n.children(&mut cursor).collect()
}

/// Named children, without comments.
fn content<'t>(n: Node<'t>) -> Vec<Node<'t>> {
    let mut cursor = n.walk();
    n.named_children(&mut cursor)
        .filter(|c| c.kind() != "comment")
        .collect()
}

fn field<'t>(n: Node<'t>, name: &str) -> Result<Node<'t>, String> {
    n.child_by_field_name(name)
        .ok_or_else(|| format!("`{}` has no `{name}` field", n.kind()))
}

fn first_error(n: Node) -> Option<Node> {
    if n.is_error() || n.is_missing() {
        return Some(n);
    }
    if !n.has_error() {
        return None;
    }
    children(n).into_iter().find_map(first_error)
}

fn collect_comments<'t>(n: Node<'t>, out: &mut Vec<Node<'t>>) {
    if n.kind() == "comment" {
        out.push(n);
        return;
    }
    let mut cursor = n.walk();
    for child in n.children(&mut cursor) {
        collect_comments(child, out);
    }
}

/// A `key => value` node, as it is written in a map.
fn is_assoc(n: Node, conv: &Conv) -> bool {
    n.child_by_field_name("operator")
        .is_some_and(|op| conv.text(op) == "=>")
}

/// An operator node whose left operand is a `key => value` pair.
fn is_assoc_left(n: Node, conv: &Conv) -> bool {
    n.child_by_field_name("left")
        .is_some_and(|left| left.kind() == "binary_operator" && is_assoc(left, conv))
}

/// Identifiers and unquoted atoms are NFKC-normalised by the tokenizer, so the formatter prints
/// the normalised name (`µs` becomes `μs`).
fn normalize_identifier(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    if text.is_ascii() {
        text.to_string()
    } else {
        text.nfkc().collect()
    }
}

fn with_token(mut meta: Meta, text: &str) -> Meta {
    meta.token = Some(text.to_string());
    meta
}

/// Removes heredoc indentation from the text of one heredoc chunk. Chunks are split by
/// interpolations, so the state says whether the chunk starts a line.
struct HeredocLines {
    width: Option<usize>,
    at_line_start: bool,
    opening: bool,
}

impl HeredocLines {
    fn strip(&mut self, text: &str) -> String {
        let Some(width) = self.width else {
            return text.to_string();
        };
        let mut text = text;
        if self.opening {
            self.opening = false;
            // The rest of the line that opens the heredoc is blank, spaces and tabs included.
            if let Some(end) = text
                .find('\n')
                .filter(|end| text[..*end].trim_matches([' ', '\t', '\r']).is_empty())
            {
                text = &text[end + 1..];
            }
        }
        let mut out = String::with_capacity(text.len());
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            if i > 0 || self.at_line_start {
                let spaces = line.bytes().take(width).take_while(|b| *b == b' ').count();
                out.push_str(&line[spaces..]);
            } else {
                out.push_str(line);
            }
            self.at_line_start = false;
        }
        if !text.is_empty() {
            self.at_line_start = text.ends_with('\n');
        }
        out
    }
}

fn push_text(parts: &mut Vec<StrPart>, text: &str) {
    if let Some(StrPart::Text(last)) = parts.last_mut() {
        last.push_str(text);
    } else {
        parts.push(StrPart::Text(text.to_string()));
    }
}

struct Conv<'a> {
    src: &'a str,
    line_starts: Vec<usize>,
    /// The original text of the spans `recover` rewrote, by offset.
    swaps: Swaps,
}

impl<'a> Conv<'a> {
    fn new(src: &'a str, swaps: Swaps) -> Self {
        let mut line_starts = vec![0];
        line_starts.extend(src.match_indices('\n').map(|(i, _)| i + 1));
        Conv {
            src,
            line_starts,
            swaps,
        }
    }

    /// The original text of a span `recover` rewrote at `byte`, if it rewrote one there.
    fn swapped(&self, byte: usize) -> Option<&str> {
        self.swaps.get(&byte).map(String::as_str)
    }

    /// The source text of a node, with the spans `recover` rewrote put back.
    fn original_text(&self, n: Node) -> String {
        let range = n.byte_range();
        let mut text = self.src[range.clone()].to_string();
        for (pos, original) in self.swaps.range(range.clone()) {
            let at = pos - range.start;
            text.replace_range(at..at + original.len(), original);
        }
        text
    }

    fn text<'t>(&self, n: Node<'t>) -> &'a str {
        let src: &'a str = self.src;
        &src[n.byte_range()]
    }

    fn pos(&self, byte: usize) -> Pos {
        let line = match self.line_starts.binary_search(&byte) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        // Elixir counts columns in grapheme clusters, so `"✂️"` is one column wide.
        let prefix = &self.src[self.line_starts[line]..byte];
        let column =
            unicode_segmentation::UnicodeSegmentation::graphemes(prefix, true).count() as u32 + 1;
        Pos {
            line: line as u32 + 1,
            column,
        }
    }

    fn meta(&self, n: Node) -> Meta {
        Meta {
            pos: self.pos(n.start_byte()),
            ..Meta::default()
        }
    }

    /// Position of a closing delimiter of `width` bytes that ends the node.
    fn closing(&self, n: Node, width: usize) -> Pos {
        self.pos(n.end_byte() - width)
    }

    /// Newlines and `;` that follow `from`, skipping spaces and comments.
    /// Returns the newline count and the position of the separator.
    /// The separator after an expression, as Elixir's tokenizer reads it: `;` gives its own position
    /// with the newlines that follow it; a line break gives an eol that starts at the first newline,
    /// or at a comment that trails the expression, and counts the newlines after the last comment.
    fn terminator_after(&self, from: usize) -> Option<(u32, usize)> {
        let bytes = self.src.as_bytes();
        let mut i = from;
        let mut newlines = 0;
        let mut start: Option<usize> = None;
        while i < bytes.len() {
            match bytes[i] {
                b' ' | b'\t' | b'\r' => {}
                b'\n' => {
                    start.get_or_insert(i);
                    newlines += 1;
                }
                b'#' => {
                    if start.is_none() {
                        start = Some(i);
                    } else {
                        newlines = 0;
                    }
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    continue;
                }
                b';' => return Some((newlines, start.unwrap_or(i))),
                _ => break,
            }
            i += 1;
        }
        match start {
            Some(at) if newlines > 0 => Some((newlines, at)),
            _ => None,
        }
    }

    /// `previous_eol_count`: newlines directly before a comment, 0 if a token touches it.
    fn previous_eol(&self, start: usize) -> u32 {
        let bytes = self.src.as_bytes();
        let mut i = start;
        let mut newlines = 0;
        while i > 0 {
            match bytes[i - 1] {
                b'\n' => newlines += 1,
                b' ' | b'\t' | b'\r' => {}
                _ => return newlines,
            }
            i -= 1;
        }
        if newlines > 0 {
            newlines
        } else {
            1
        }
    }

    /// `next_eol_count`: newlines directly after a comment.
    fn next_eol(&self, from: usize) -> u32 {
        let bytes = self.src.as_bytes();
        let mut i = from;
        let mut newlines = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\n' => newlines += 1,
                b' ' | b'\t' | b'\r' => {}
                _ => break,
            }
            i += 1;
        }
        newlines
    }

    fn comments(&self, root: Node) -> Vec<Comment> {
        let mut nodes = Vec::new();
        collect_comments(root, &mut nodes);
        let mut out: Vec<Comment> = Vec::with_capacity(nodes.len());
        for c in nodes {
            let start = c.start_byte();
            let pos = self.pos(start);
            let mut previous = self.previous_eol(start);
            if let Some(last) = out.last() {
                previous = previous.min(pos.line.saturating_sub(last.line));
            }
            out.push(Comment {
                line: pos.line,
                column: pos.column,
                text: self.original_text(c).trim_end_matches('\r').to_string(),
                previous_eol_count: previous,
                next_eol_count: self.next_eol(c.end_byte()),
            });
        }
        out
    }

    fn source(&self, root: Node) -> Result<Ast, String> {
        let nodes = content(root);
        if nodes.len() == 1 {
            let mut ast = self.expr(nodes[0])?;
            if let Some((newlines, at)) = self.terminator_after(nodes[0].end_byte()) {
                ast.meta_mut().end_of_expression = Some(EndOfExpression {
                    newlines,
                    pos: self.pos(at),
                });
            }
            return Ok(ast);
        }
        let body = self.exprs(&nodes)?;
        Ok(Ast::Block {
            meta: Meta {
                pos: Pos { line: 1, column: 1 },
                ..Meta::default()
            },
            body: Body::Exprs(body),
        })
    }

    /// Converts a body's expressions, attaching `end_of_expression` to each one that is
    /// followed by another expression.
    fn exprs(&self, nodes: &[Node]) -> Result<Vec<Ast>, String> {
        let mut out = Vec::with_capacity(nodes.len());
        for n in nodes {
            let mut ast = self.expr(*n)?;
            if let Some((newlines, at)) = self.terminator_after(n.end_byte()) {
                ast.meta_mut().end_of_expression = Some(EndOfExpression {
                    newlines,
                    pos: self.pos(at),
                });
            }
            out.push(ast);
        }
        Ok(out)
    }

    fn body_nodes(&self, nodes: &[Node]) -> Result<Body, String> {
        if nodes.iter().any(|n| n.kind() == "stab_clause") {
            let clauses = nodes
                .iter()
                .map(|n| self.clause(*n))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Body::Clauses(clauses))
        } else {
            Ok(Body::Exprs(self.exprs(nodes)?))
        }
    }

    /// Items of a list-like node. With `flatten`, a trailing keyword list becomes plain
    /// `Pair` items as in `[1, a: 2]`; otherwise it stays one keyword list, as call arguments do.
    fn items(&self, n: Node, flatten: bool) -> Result<Vec<Ast>, String> {
        let mut out = Vec::new();
        for c in content(n) {
            if flatten && c.kind() == "keywords" {
                for pair in content(c) {
                    out.push(self.expr(pair)?);
                }
            } else {
                out.push(self.expr(c)?);
            }
        }
        Ok(out)
    }

    /// Parts of a quoted literal. Heredoc bodies (`indent` set) lose their indentation and the
    /// line break that opens them, as the tokenizer removes both before the formatter sees the text.
    fn parts(&self, n: Node, indent: Option<u32>) -> Result<Vec<StrPart>, String> {
        let mut parts = Vec::new();
        let mut heredoc = HeredocLines {
            width: indent.map(|w| w as usize),
            at_line_start: indent.is_some(),
            opening: indent.is_some(),
        };
        for c in children(n) {
            match c.kind() {
                "quoted_content" => {
                    let text = heredoc.strip(&self.original_text(c));
                    if !text.is_empty() {
                        push_text(&mut parts, &text);
                    }
                }
                "escape_sequence" => {
                    heredoc.at_line_start = false;
                    push_text(&mut parts, &self.original_text(c));
                }
                "interpolation" => {
                    heredoc.at_line_start = false;
                    let exprs = self.exprs(&self.interpolated(c))?;
                    parts.push(StrPart::Interpolation {
                        begin: self.pos(c.start_byte()),
                        end: self.pos(c.end_byte() - 1),
                        exprs,
                    });
                }
                _ => {}
            }
        }
        Ok(parts)
    }

    /// The expressions of an interpolation. A line break ends an expression there, so a call without
    /// parentheses whose argument starts on a later line than its name is two expressions, as in
    /// `"#{hello\nworld}"`, which the grammar reads as `hello(world)`.
    fn interpolated(&self, n: Node<'a>) -> Vec<Node<'a>> {
        let mut out = Vec::new();
        for node in content(n) {
            let args = content(node).into_iter().find(|c| c.kind() == "arguments");
            let split = match (node.kind(), node.child_by_field_name("target"), args) {
                ("call", Some(target), Some(args))
                    if target.kind() == "identifier" && !self.text(args).starts_with('(') =>
                {
                    let first_arg = args.named_child(0);
                    first_arg
                        .filter(|a| {
                            self.pos(a.start_byte()).line > self.pos(target.end_byte()).line
                        })
                        .map(|_| (target, args))
                }
                _ => None,
            };
            match split {
                Some((target, args)) => {
                    out.push(target);
                    let mut cursor = args.walk();
                    out.extend(args.named_children(&mut cursor));
                }
                None => out.push(node),
            }
        }
        out
    }

    /// Metadata and parts of a quoted literal, sigil or quoted atom.
    fn quoted(&self, n: Node) -> Result<(Meta, Vec<StrPart>), String> {
        let mut meta = self.meta(n);
        let delimiter = self.text(field(n, "quoted_start")?).to_string();
        if delimiter == "\"\"\"" || delimiter == "'''" {
            let end = field(n, "quoted_end")?;
            meta.indentation = Some(self.pos(end.start_byte()).column - 1);
        }
        let parts = self.parts(n, meta.indentation)?;
        meta.delimiter = Some(delimiter);
        Ok((meta, parts))
    }

    fn key(&self, n: Node) -> Result<Ast, String> {
        let mut meta = self.meta(n);
        meta.format = Some(Format::Keyword);
        match n.kind() {
            "keyword" => Ok(Ast::Atom {
                meta: with_token(meta, &normalize_identifier(self.text(n).trim_end())),
            }),
            "quoted_keyword" => {
                let (meta, parts) = self.quoted(n)?;
                Ok(Ast::QuotedAtom {
                    meta: Meta {
                        format: Some(Format::Keyword),
                        ..meta
                    },
                    parts,
                })
            }
            other => Err(format!("unexpected pair key `{other}`")),
        }
    }

    fn expr(&self, n: Node) -> Result<Ast, String> {
        let meta = self.meta(n);
        let ast = match n.kind() {
            "identifier" | "operator_identifier" => {
                // The first bytes of a name rewritten by `recover` are read back: `a` is `@`, `__valid` is `invalid`.
                let name = match self.swapped(n.start_byte()) {
                    Some(original) => format!("{original}{}", &self.text(n)[original.len()..]),
                    None => normalize_identifier(self.text(n)),
                };
                Ast::Var { meta, name }
            }
            "alias" => {
                let mut meta = meta;
                let last_segment = self.text(n).rfind('.').map_or(0, |i| i + 1);
                meta.last = Some(self.pos(n.start_byte() + last_segment));
                Ast::Alias {
                    meta,
                    segments: self
                        .text(n)
                        .split('.')
                        .map(|s| s.trim().to_string())
                        .collect(),
                }
            }
            "integer" => Ast::Integer {
                meta: with_token(meta, self.text(n)),
            },
            "float" => Ast::Float {
                meta: with_token(meta, self.text(n)),
            },
            "char" => Ast::Char {
                meta: with_token(meta, &self.original_text(n)),
            },
            "atom" => Ast::Atom {
                meta: with_token(meta, &normalize_identifier(self.text(n))),
            },
            "boolean" => Ast::Bool {
                meta,
                value: self.text(n) == "true",
            },
            "nil" => Ast::Nil { meta },
            "string" => {
                let (meta, parts) = self.quoted(n)?;
                Ast::Str { meta, parts }
            }
            "charlist" => {
                let (meta, parts) = self.quoted(n)?;
                Ast::Charlist { meta, parts }
            }
            "quoted_atom" => {
                let (meta, parts) = self.quoted(n)?;
                Ast::QuotedAtom { meta, parts }
            }
            "sigil" => {
                let name = content(n)
                    .into_iter()
                    .find(|c| c.kind() == "sigil_name")
                    .map(|c| self.text(c).to_string())
                    .ok_or("sigil without name")?;
                let modifiers = content(n)
                    .into_iter()
                    .find(|c| c.kind() == "sigil_modifiers")
                    .map(|c| self.text(c).to_string())
                    .unwrap_or_default();
                let (meta, parts) = self.quoted(n)?;
                Ast::Sigil {
                    meta,
                    name,
                    parts,
                    modifiers,
                }
            }
            "keyword" => Ast::Atom {
                meta: Meta {
                    format: Some(Format::Keyword),
                    ..with_token(meta, &normalize_identifier(self.text(n).trim_end()))
                },
            },
            "list" => {
                let mut meta = meta;
                meta.closing = Some(self.closing(n, 1));
                meta.newlines = self.newlines_after(n.start_byte() + 1);
                Ast::List {
                    meta,
                    items: self.items(n, true)?,
                }
            }
            "keywords" => {
                let meta = Meta {
                    format: Some(Format::Keyword),
                    ..meta
                };
                Ast::List {
                    meta,
                    items: self.items(n, false)?,
                }
            }
            "tuple" => {
                let mut meta = meta;
                meta.closing = Some(self.closing(n, 1));
                meta.newlines = self.newlines_after(n.start_byte() + 1);
                Ast::Tuple {
                    meta,
                    items: self.items(n, false)?,
                }
            }
            "bitstring" => {
                let mut meta = meta;
                meta.closing = Some(self.closing(n, 2));
                meta.newlines = self.newlines_after(n.start_byte() + 2);
                Ast::Bitstring {
                    meta,
                    items: self.items(n, false)?,
                }
            }
            "map" => self.map(n, meta)?,
            "pair" => {
                let key = self.key(field(n, "key")?)?;
                let value = self.expr(field(n, "value")?)?;
                Ast::Pair {
                    meta,
                    key: Box::new(key),
                    value: Box::new(value),
                }
            }
            "block" => {
                let mut meta = meta;
                meta.closing = Some(self.closing(n, 1));
                let nodes = content(n);
                Ast::Block {
                    meta,
                    body: self.body_nodes(&nodes)?,
                }
            }
            "unary_operator" => {
                let op = field(n, "operator")?;
                let operand_node = field(n, "operand")?;
                let operand = if operand_node.kind() == "(" {
                    // `&(&1 + 1)`: the operand is a parenthesised expression, which the grammar
                    // leaves as the parenthesis token plus the expression as a sibling.
                    let inner = content(n)
                        .into_iter()
                        .last()
                        .ok_or("empty parenthesised operand")?;
                    let kids = children(n);
                    let close = kids.last().ok_or("unclosed parenthesised operand")?;
                    Ast::Block {
                        meta: Meta {
                            pos: self.pos(operand_node.start_byte()),
                            closing: Some(self.pos(close.start_byte())),
                            ..Meta::default()
                        },
                        body: Body::Exprs(vec![self.expr(inner)?]),
                    }
                } else {
                    self.expr(operand_node)?
                };
                // `//` read as the unary `+ ` by `recover`: Elixir reads `//x` as the division whose left
                // operand is the variable `/`, which the formatter writes in parens.
                if self.swapped(op.start_byte()) == Some("//") {
                    let meta = self.meta(op);
                    return Ok(Ast::Binary {
                        meta: meta.clone(),
                        op: "/".to_string(),
                        left: Box::new(Ast::Var {
                            meta,
                            name: "/".to_string(),
                        }),
                        right: Box::new(operand),
                    });
                }
                if self.text(op) == "&" {
                    return Ok(capture_of(self.meta(op), operand));
                }
                Ast::Unary {
                    meta: self.meta(op),
                    op: self.text(op).to_string(),
                    operand: Box::new(operand),
                }
            }
            "binary_operator" => {
                let op = field(n, "operator")?;
                if self.text(op) == "=>" {
                    return Err(format!(
                        "`=>` outside of a map at {}:{}",
                        meta.pos.line, meta.pos.column
                    ));
                }
                let right = field(n, "right")?;
                let mut meta = self.meta(op);
                meta.newlines = self.operator_newlines(field(n, "left")?, op, right);
                // `not in` is one token: the position of its `in` is kept in `last`, as Elixir records it.
                let text = self.text(op);
                if text.starts_with("not") && text.ends_with("in") {
                    meta.last = Some(self.pos(op.end_byte() - 2));
                }
                let (left, right) = (self.expr(field(n, "left")?)?, self.expr(right)?);
                left_assoc(Ast::Binary {
                    meta,
                    op: self.text(op).to_string(),
                    left: Box::new(left),
                    right: Box::new(right),
                })
            }
            "dot"
                if n.child_by_field_name("right")
                    .is_some_and(|r| r.kind() == "tuple") =>
            {
                self.container(n)?
            }
            "dot" => {
                let op = field(n, "operator")?;
                let callee = Callee::Remote {
                    target: Box::new(self.expr(field(n, "left")?)?),
                    dot: self.pos(op.start_byte()),
                    name: Box::new(self.expr(field(n, "right")?)?),
                };
                Ast::Call {
                    meta: Meta {
                        no_parens: true,
                        ..meta
                    },
                    callee,
                    args: Vec::new(),
                    do_block: None,
                }
            }
            "call" => self.call(n)?,
            "access_call" => {
                let mut meta = meta;
                meta.closing = Some(self.closing(n, 1));
                meta.open = self.child_pos(n, "[");
                meta.newlines =
                    self.newlines_after(self.child_end(n, "[").unwrap_or(n.start_byte()));
                let target = field(n, "target")?;
                let key = Box::new(self.expr(field(n, "key")?)?);
                // `@@x[1]` is `@(@x[1])` and `@(a)[1]` is `@((a)[1])`: the grammar nests the access above the
                // operator, and Elixir puts the operator above the access of its operand.
                let parenthesised = self.src.as_bytes().get(n.start_byte()) == Some(&b'(');
                if let Some(inner) = bracket_operand(target).filter(|_| !parenthesised) {
                    let access = Ast::Access {
                        meta,
                        target: Box::new(self.expr(inner)?),
                        key,
                    };
                    return Ok(Ast::Unary {
                        meta: self.meta(target),
                        op: "@".to_string(),
                        operand: Box::new(access),
                    });
                }
                Ast::Access {
                    meta,
                    target: Box::new(self.expr(target)?),
                    key,
                }
            }
            "anonymous_function" => {
                let mut meta = meta;
                meta.end = Some(self.closing(n, 3));
                meta.newlines = self.newlines_after(n.start_byte() + 2);
                let clauses = content(n)
                    .into_iter()
                    .filter(|c| c.kind() == "stab_clause")
                    .map(|c| self.clause(c))
                    .collect::<Result<Vec<_>, _>>()?;
                Ast::Fn { meta, clauses }
            }
            "struct" => {
                let inner = content(n).into_iter().next().ok_or("empty struct name")?;
                self.expr(inner)?
            }
            other => {
                return Err(format!(
                    "unsupported syntax `{other}` at {}:{}",
                    meta.pos.line, meta.pos.column
                ))
            }
        };
        Ok(match n.kind() {
            "binary_operator" | "access_call" | "dot" | "call" => pull_up_capture(ast),
            _ => ast,
        })
    }

    fn child_pos(&self, n: Node, kind: &str) -> Option<Pos> {
        children(n)
            .into_iter()
            .find(|c| c.kind() == kind)
            .map(|c| self.pos(c.start_byte()))
    }

    fn child_end(&self, n: Node, kind: &str) -> Option<usize> {
        children(n)
            .into_iter()
            .find(|c| c.kind() == kind)
            .map(|c| c.end_byte())
    }

    /// Newlines directly after byte `from`, skipping spaces, blank lines and comments. This is the
    /// count the tokenizer stores on an opening bracket or an operator followed by line breaks.
    fn newlines_after(&self, from: usize) -> u32 {
        let bytes = self.src.as_bytes();
        let mut i = from;
        let mut newlines = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\n' => newlines += 1,
                b' ' | b'\t' | b'\r' => {}
                b'#' => {
                    // A comment after a line break restarts the count, as the tokenizer's eol does.
                    if newlines > 0 {
                        newlines = 0;
                    }
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    continue;
                }
                _ => break,
            }
            i += 1;
        }
        newlines
    }

    /// `target.{A, B}`: a call on the `{}` function with the container's entries as arguments.
    fn container(&self, n: Node) -> Result<Ast, String> {
        let op = field(n, "operator")?;
        let tuple = field(n, "right")?;
        let dot = self.pos(op.start_byte());
        let mut meta = Meta {
            pos: dot,
            ..Meta::default()
        };
        meta.closing = Some(self.closing(tuple, 1));
        meta.newlines = self.newlines_after(tuple.start_byte() + 1);
        Ok(Ast::Call {
            meta,
            callee: Callee::Container {
                target: Box::new(self.expr(field(n, "left")?)?),
                dot,
            },
            args: self.items(tuple, false)?,
            do_block: None,
        })
    }

    fn newlines_between(&self, from: usize, to: usize) -> u32 {
        self.src[from..to].matches('\n').count() as u32
    }

    /// The `newlines` of a binary operator: the line breaks before it, or after it, whichever
    /// the parser keeps, as in `foo\n|> bar` and `foo |>\n  bar`.
    fn operator_newlines(&self, left: Node, op: Node, right: Node) -> u32 {
        let before = self.newlines_between(left.end_byte(), op.start_byte());
        // The tokenizer drops a line break before `//` (the unary `+` `recover` reads it as), so the
        // operand is written on the line of the operator.
        let after = if self.swapped(right.start_byte()) == Some("//") {
            0
        } else {
            self.newlines_between(op.end_byte(), right.start_byte())
        };
        before.max(after)
    }

    fn map(&self, n: Node, meta: Meta) -> Result<Ast, String> {
        let mut meta = meta;
        meta.closing = Some(self.closing(n, 1));
        meta.open = self.child_pos(n, "{");
        if let Some(end) = self.child_end(n, "{") {
            meta.newlines = self.newlines_after(end);
        }
        let mut name = None;
        let mut items = Vec::new();
        for c in content(n) {
            match c.kind() {
                "struct" => name = Some(Box::new(self.struct_name(c)?)),
                "map_content" => items = self.map_items(c)?,
                other => return Err(format!("unexpected `{other}` in map")),
            }
        }
        Ok(Ast::Map { meta, name, items })
    }

    /// The name of a struct. A name `recover` rewrote is parsed again from its original text, placed
    /// at its original line and column so that its positions are the source's.
    fn struct_name(&self, n: Node) -> Result<Ast, String> {
        let Some(original) = self.swapped(n.start_byte()) else {
            return self.expr(n);
        };
        let at = self.pos(n.start_byte());
        let padded = format!(
            "{}{}{}",
            "\n".repeat(at.line as usize - 1),
            " ".repeat(at.column as usize - 1),
            original
        );
        parse(&padded).map(|(ast, _)| ast)
    }

    /// Entries of a map: keyword pairs, `key => value` associations, and for `%{m | ...}` one
    /// `|` operator whose right side collects the entries that follow it.
    fn map_items(&self, n: Node) -> Result<Vec<Ast>, String> {
        let nodes = content(n);
        let mut out = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            if node.kind() == "binary_operator"
                && self.text(field(*node, "operator")?) == "|"
                && !is_assoc(*node, self)
                && !is_assoc_left(*node, self)
            {
                let op = field(*node, "operator")?;
                let mut entries = Vec::new();
                self.push_entries(field(*node, "right")?, &mut entries)?;
                for later in &nodes[i + 1..] {
                    self.push_entries(*later, &mut entries)?;
                }
                let mut meta = self.meta(op);
                meta.newlines =
                    self.newlines_between(op.end_byte(), field(*node, "right")?.start_byte());
                out.push(Ast::Binary {
                    meta,
                    op: "|".to_string(),
                    left: Box::new(self.expr(field(*node, "left")?)?),
                    right: Box::new(Ast::List {
                        meta: Meta::default(),
                        items: entries,
                    }),
                });
                return Ok(out);
            }
            self.push_entries(*node, &mut out)?;
        }
        Ok(out)
    }

    fn push_entries(&self, n: Node, out: &mut Vec<Ast>) -> Result<(), String> {
        match n.kind() {
            "keywords" => {
                for pair in content(n) {
                    out.push(self.expr(pair)?);
                }
            }
            "binary_operator" if self.text(field(n, "operator")?) == "=>" => {
                let op = field(n, "operator")?;
                let mut key = self.expr(field(n, "left")?)?;
                key.meta_mut().assoc = Some(self.pos(op.start_byte()));
                let value = self.expr(field(n, "right")?)?;
                out.push(Ast::Pair {
                    meta: Meta::default(),
                    key: Box::new(key),
                    value: Box::new(value),
                });
            }
            // `=>` binds loosest in a map, but the grammar may nest an operator above it, as in
            // `%{k => v | nil}`: the value is then `v | nil`.
            "binary_operator" if is_assoc_left(n, self) => {
                let assoc = field(n, "left")?;
                let assoc_op = field(assoc, "operator")?;
                let mut key = self.expr(field(assoc, "left")?)?;
                key.meta_mut().assoc = Some(self.pos(assoc_op.start_byte()));
                let op = field(n, "operator")?;
                let mut meta = self.meta(op);
                meta.newlines =
                    self.newlines_between(op.end_byte(), field(n, "right")?.start_byte());
                let value = Ast::Binary {
                    meta,
                    op: self.text(op).to_string(),
                    left: Box::new(self.expr(field(assoc, "right")?)?),
                    right: Box::new(self.expr(field(n, "right")?)?),
                };
                out.push(Ast::Pair {
                    meta: Meta::default(),
                    key: Box::new(key),
                    value: Box::new(value),
                });
            }
            // `=>` binds loosest in a map, so an operator above it takes the key before the arrow: the
            // grammar nests `k :: v => w` as `k :: (v => w)`, and Elixir reads `(k :: v) => w`.
            _ => match self.split_association(n)? {
                Some((mut key, assoc, value)) => {
                    key.meta_mut().assoc = Some(assoc);
                    out.push(Ast::Pair {
                        meta: Meta::default(),
                        key: Box::new(key),
                        value: Box::new(value),
                    });
                }
                // Any other expression is a bare entry, as in `%{hello, foo}`, which the parser accepts.
                None => out.push(self.expr(n)?),
            },
        }
        Ok(())
    }

    /// The `=>` of a map entry the grammar nested inside the operand of another operator, as in
    /// `k :: v => w`: the key is rebuilt with that operator, and the arrow's position and value are returned.
    fn split_association(&self, n: Node) -> Result<Option<(Ast, Pos, Ast)>, String> {
        if n.kind() != "binary_operator" {
            return Ok(None);
        }
        let op = field(n, "operator")?;
        if self.text(op) == "=>" {
            return Ok(Some((
                self.expr(field(n, "left")?)?,
                self.pos(op.start_byte()),
                self.expr(field(n, "right")?)?,
            )));
        }
        let right = field(n, "right")?;
        let Some((key, assoc, value)) = self.split_association(right)? else {
            return Ok(None);
        };
        let mut meta = self.meta(op);
        meta.newlines = self.newlines_between(op.end_byte(), right.start_byte());
        let key = Ast::Binary {
            meta,
            op: self.text(op).to_string(),
            left: Box::new(self.expr(field(n, "left")?)?),
            right: Box::new(key),
        };
        Ok(Some((key, assoc, value)))
    }

    fn callee(&self, t: Node) -> Result<Callee, String> {
        match t.kind() {
            // `f_(args)` with the `.` of `f.(args)` read as `_` by `recover`.
            "identifier" if self.swapped(t.end_byte() - 1) == Some(".") => Ok(Callee::Anonymous {
                target: Box::new(Ast::Var {
                    meta: self.meta(t),
                    name: normalize_identifier(&self.text(t)[..t.byte_range().len() - 1]),
                }),
                dot: self.pos(t.end_byte() - 1),
            }),
            "identifier" => Ok(Callee::Local(normalize_identifier(self.text(t)))),
            "dot"
                if t.child_by_field_name("right")
                    .is_some_and(|r| r.kind() == "tuple") =>
            {
                Err("`x.{...}` as the callee of another call is not supported".to_string())
            }
            "dot" => {
                let op = field(t, "operator")?;
                let target = Box::new(self.expr(field(t, "left")?)?);
                let dot = self.pos(op.start_byte());
                match t.child_by_field_name("right") {
                    Some(right) => Ok(Callee::Remote {
                        target,
                        dot,
                        name: Box::new(self.expr(right)?),
                    }),
                    None => Ok(Callee::Anonymous { target, dot }),
                }
            }
            "call" => Ok(Callee::Expr(Box::new(self.call(t)?))),
            other => Err(format!("unsupported callee `{other}`")),
        }
    }

    fn call(&self, n: Node) -> Result<Ast, String> {
        let mut meta = self.meta(n);
        let target = field(n, "target")?;
        let callee = self.callee(target)?;
        let arguments = content(n).into_iter().find(|c| c.kind() == "arguments");
        // `expr[key: value]` read as `expr(key: value)` by `recover`: the access is built again.
        if let (Callee::Local(name), Some(a)) = (&callee, arguments) {
            if self.swapped(a.start_byte()) == Some("[") {
                let open = self.pos(a.start_byte());
                let close = self.closing(a, 1);
                // The keywords are the key: `Access.get(expr, [key: value])`, whose brackets the formatter prints.
                let key = match self.items(a, false)?.as_slice() {
                    [keywords @ Ast::List { .. }] => keywords.clone(),
                    other => Ast::List {
                        meta: Meta {
                            pos: open,
                            closing: Some(close),
                            ..Meta::default()
                        },
                        items: other.to_vec(),
                    },
                };
                return Ok(Ast::Access {
                    meta: Meta {
                        closing: Some(close),
                        open: Some(open),
                        newlines: self.newlines_after(a.start_byte() + 1),
                        ..meta
                    },
                    target: Box::new(Ast::Var {
                        meta: self.meta(target),
                        name: name.clone(),
                    }),
                    key: Box::new(key),
                });
            }
        }
        let args = match arguments {
            Some(a) => {
                if children(a).first().is_some_and(|c| c.kind() == "(") {
                    meta.closing = Some(self.closing(a, 1));
                    meta.newlines = self.newlines_after(a.start_byte() + 1);
                } else {
                    meta.no_parens = true;
                }
                self.items(a, false)?
            }
            None => {
                meta.no_parens = true;
                Vec::new()
            }
        };
        let do_block = match content(n).into_iter().find(|c| c.kind() == "do_block") {
            Some(d) => Some(self.do_block(d)?),
            None => None,
        };
        Ok(Ast::Call {
            meta,
            callee,
            args,
            do_block,
        })
    }

    fn do_block(&self, n: Node) -> Result<DoBlock, String> {
        let mut sections = vec![self.section(n)?];
        for c in content(n) {
            if matches!(
                c.kind(),
                "after_block" | "rescue_block" | "catch_block" | "else_block"
            ) {
                sections.push(self.section(c)?);
            }
        }
        let meta = Meta {
            pos: self.pos(n.start_byte()),
            end: Some(self.closing(n, 3)),
            ..Meta::default()
        };
        Ok(DoBlock { meta, sections })
    }

    /// One keyword section (`do`, `after`, `rescue`, `catch`, `else`) and its body.
    fn section(&self, n: Node) -> Result<Section, String> {
        let keyword = children(n)
            .into_iter()
            .next()
            .ok_or("block without keyword")?;
        let nodes: Vec<Node> = content(n)
            .into_iter()
            .filter(|c| {
                !matches!(
                    c.kind(),
                    "after_block" | "rescue_block" | "catch_block" | "else_block"
                )
            })
            .collect();
        Ok(Section {
            meta: self.meta(keyword),
            keyword: self.text(keyword).to_string(),
            body: self.body_nodes(&nodes)?,
        })
    }

    fn clause(&self, n: Node) -> Result<Clause, String> {
        let arrow = field(n, "operator")?;
        let mut meta = self.meta(arrow);
        meta.newlines = self.newlines_after(arrow.end_byte());
        let mut args = Vec::new();
        let mut guard = None;
        let mut when_pos = None;
        let mut when_newlines = 0;
        if let Some(left) = n.child_by_field_name("left") {
            let (args_node, guard_node) = if left.kind() == "binary_operator" {
                when_pos = Some(self.pos(field(left, "operator")?.start_byte()));
                when_newlines = self.operator_newlines(
                    field(left, "left")?,
                    field(left, "operator")?,
                    field(left, "right")?,
                );
                (field(left, "left")?, Some(field(left, "right")?))
            } else {
                (left, None)
            };
            if children(args_node).first().is_some_and(|c| c.kind() == "(") {
                meta.closing = Some(self.closing(args_node, 1));
                meta.open = Some(self.pos(args_node.start_byte()));
            }
            args = self.items(args_node, false)?;
            // Parentheses holding only newlines are an empty head, as `()` is.
            if matches!(args.as_slice(), [Ast::Block { body: Body::Exprs(xs), .. }] if xs.is_empty())
            {
                args.clear();
            }
            if let Some(g) = guard_node {
                guard = Some(Box::new(self.expr(g)?));
            }
        }
        let body = match n.child_by_field_name("right") {
            Some(b) => self.exprs(&content(b))?,
            None => Vec::new(),
        };
        Ok(Clause {
            meta,
            args,
            guard,
            when_pos,
            when_newlines,
            body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_ok(src: &str) -> Ast {
        parse(src)
            .unwrap_or_else(|e| panic!("{src:?} failed: {e}"))
            .0
    }

    fn parse_err(src: &str) -> String {
        match parse(src) {
            Ok(_) => panic!("{src:?} should not parse"),
            Err(e) => e,
        }
    }

    fn parts_sx(parts: &[StrPart]) -> String {
        parts
            .iter()
            .map(|p| match p {
                StrPart::Text(t) => t.clone(),
                StrPart::Interpolation { exprs, .. } => format!("#{{{}}}", join(exprs, "; ")),
            })
            .collect()
    }

    fn join(items: &[Ast], sep: &str) -> String {
        items.iter().map(sx).collect::<Vec<_>>().join(sep)
    }

    fn body_sx(body: &Body) -> String {
        match body {
            Body::Exprs(xs) => xs.iter().map(sx).collect::<Vec<_>>().join("; "),
            Body::Clauses(cs) => cs.iter().map(clause_sx).collect::<Vec<_>>().join("; "),
        }
    }

    fn clause_sx(c: &Clause) -> String {
        let mut head = join(&c.args, ", ");
        if let Some(g) = &c.guard {
            head = format!("{head} when {}", sx(g));
        }
        let body = c.body.iter().map(sx).collect::<Vec<_>>().join("; ");
        if head.is_empty() {
            format!("-> {body}")
        } else {
            format!("{head} -> {body}")
        }
    }

    /// Renders an AST as a compact, Elixir-like string for assertions.
    fn sx(a: &Ast) -> String {
        match a {
            Ast::Var { name, .. } => name.clone(),
            Ast::Alias { segments, .. } => segments.join("."),
            Ast::Integer { meta }
            | Ast::Float { meta }
            | Ast::Char { meta }
            | Ast::Atom { meta } => meta.token.clone().unwrap_or_default(),
            Ast::Bool { value, .. } => value.to_string(),
            Ast::Nil { .. } => "nil".to_string(),
            Ast::Str { meta, parts } => {
                let d = meta.delimiter.clone().unwrap_or_default();
                format!("{d}{}{d}", parts_sx(parts))
            }
            Ast::Charlist { meta, parts } => {
                let d = meta.delimiter.clone().unwrap_or_default();
                format!("{d}{}{d}", parts_sx(parts))
            }
            Ast::QuotedAtom { parts, .. } => format!(":\"{}\"", parts_sx(parts)),
            Ast::Sigil {
                meta,
                name,
                parts,
                modifiers,
            } => {
                let d = meta.delimiter.clone().unwrap_or_default();
                format!("~{name}{d}{}{d}{modifiers}", parts_sx(parts))
            }
            Ast::List { meta, items } => {
                if meta.format == Some(Format::Keyword) && meta.closing.is_none() {
                    join(items, ", ")
                } else {
                    format!("[{}]", join(items, ", "))
                }
            }
            Ast::Tuple { items, .. } => format!("{{{}}}", join(items, ", ")),
            Ast::Bitstring { items, .. } => format!("<<{}>>", join(items, ", ")),
            Ast::Map { name, items, .. } => {
                let n = name.as_ref().map(|n| sx(n)).unwrap_or_default();
                format!("%{n}{{{}}}", join(items, ", "))
            }
            Ast::Pair { key, value, .. } => format!("{} {}", sx(key), sx(value)),
            Ast::Block { body, .. } => format!("({})", body_sx(body)),
            Ast::Call {
                meta,
                callee,
                args,
                do_block,
            } => {
                let head = match callee {
                    Callee::Local(n) => n.clone(),
                    Callee::Remote { target, name, .. } => format!("{}.{}", sx(target), sx(name)),
                    Callee::Anonymous { target, .. } => format!("{}.", sx(target)),
                    Callee::Expr(e) => sx(e),
                    Callee::Container { target, .. } => format!("{}.{{}}", sx(target)),
                };
                let mut out = if meta.closing.is_some() {
                    format!("{head}({})", join(args, ", "))
                } else if args.is_empty() {
                    head
                } else {
                    format!("{head} {}", join(args, ", "))
                };
                if let Some(d) = do_block {
                    let sections = d
                        .sections
                        .iter()
                        .map(|s| format!("{} {}", s.keyword, body_sx(&s.body)))
                        .collect::<Vec<_>>()
                        .join(" ");
                    out = format!("{out} {sections} end");
                }
                out
            }
            Ast::Binary {
                op, left, right, ..
            } => format!("({op} {} {})", sx(left), sx(right)),
            Ast::Unary { op, operand, .. } => format!("({op} {})", sx(operand)),
            Ast::Access { target, key, .. } => format!("access({}, {})", sx(target), sx(key)),
            Ast::Fn { clauses, .. } => {
                let cs = clauses.iter().map(clause_sx).collect::<Vec<_>>().join("; ");
                format!("fn {cs} end")
            }
        }
    }

    fn sx_of(src: &str) -> String {
        sx(&parse_ok(src))
    }

    fn binary_meta(a: &Ast) -> &Meta {
        match a {
            Ast::Binary { meta, .. } => meta,
            other => panic!("expected binary, got {other:?}"),
        }
    }

    // Captures

    #[test]
    fn capture_with_a_space_before_an_integer_takes_the_access() {
        assert_eq!(
            crate::format::format_string("& 1[:foo]\n", 98).unwrap(),
            "& 1[:foo]"
        );
        assert_eq!(
            crate::format::format_string("&1[:foo]\n", 98).unwrap(),
            "&1[:foo]"
        );
    }

    #[test]
    fn capture_takes_the_binary_operators_and_dot_calls_above_it() {
        assert_eq!(
            crate::format::format_string("&(1 + 2).foo/1\n", 98).unwrap(),
            "&(1 + 2).foo/1"
        );
        assert_eq!(
            crate::format::format_string("& a + b\n", 98).unwrap(),
            "&(a + b)"
        );
        assert_eq!(
            crate::format::format_string("&1 + 2\n", 98).unwrap(),
            "&1 + 2"
        );
    }

    // Recovered constructs
    #[test]
    fn at_sign_over_a_bracket_takes_the_access_of_its_operand() {
        assert_eq!(
            crate::format::format_string("@@x[1]\n", 98).unwrap(),
            "@@x[1]"
        );
        assert_eq!(
            crate::format::format_string("(@&1)[0]\n", 98).unwrap(),
            "(@&1)[0]"
        );
        assert_eq!(
            crate::format::format_string("(@(@true)[1])[4]\n", 98).unwrap(),
            "(@(@true)[1])[4]"
        );
    }

    #[test]
    fn association_under_an_operator_takes_the_operator_into_its_key() {
        assert_eq!(
            crate::format::format_string("x = %{k :: ey => \"r\"}\n", 98).unwrap(),
            "x = %{(k :: ey) => \"r\"}"
        );
        assert_eq!(
            crate::format::format_string("x = %{a when b => 1, c <- d => 2}\n", 98).unwrap(),
            "x = %{(a when b) => 1, (c <- d) => 2}"
        );
    }

    #[test]
    fn struct_names_that_are_not_aliases_are_formatted_as_written() {
        assert_eq!(
            crate::format::format_string("x = %1{}\n", 98).unwrap(),
            "x = %1{}"
        );
        assert_eq!(
            crate::format::format_string("x = %(\n  a\n  b\n){}\n", 98).unwrap(),
            "x = %(\n  a\n  b\n){}"
        );
    }

    #[test]
    fn double_slash_after_an_operator_is_the_division_of_a_variable() {
        assert_eq!(
            crate::format::format_string("7 > //?\\n\n", 98).unwrap(),
            "7 > (//?\\n)"
        );
    }

    #[test]
    fn at_sign_before_an_operator_is_the_at_variable() {
        assert_eq!(
            crate::format::format_string("@@/x\n", 98).unwrap(),
            "@@ / x"
        );
        assert_eq!(
            crate::format::format_string("@@@/x\n", 98).unwrap(),
            "@@@ / x"
        );
    }

    #[test]
    fn anonymous_call_takes_a_do_block() {
        assert_eq!(
            crate::format::format_string("callback.(a, b) do :ok end\n", 98).unwrap(),
            "callback. a, b do\n  :ok\nend"
        );
    }

    #[test]
    fn name_starting_with_in_is_not_the_in_operator() {
        assert_eq!(
            crate::format::format_string("invalid_keys\n", 98).unwrap(),
            "invalid_keys"
        );
        assert_eq!(
            crate::format::format_string(
                "foo do\n  a ->\n    b\n\n  invalid ->\n    invalid\nend\n",
                98
            )
            .unwrap(),
            "foo do\n  a ->\n    b\n\n  invalid ->\n    invalid\nend"
        );
    }

    #[test]
    fn parentheses_holding_only_newlines_are_an_empty_clause_head() {
        assert_eq!(
            crate::format::format_string("fn (\n) -> 1 end\n", 98).unwrap(),
            "fn -> 1 end"
        );
        assert_eq!(
            crate::format::format_string("fn (\n\n) when x -> 1 end\n", 98).unwrap(),
            "fn () when x -> 1 end"
        );
    }

    #[test]
    fn unary_operator_over_a_do_block_call_binds_before_the_operators_after_it() {
        assert_eq!(
            crate::format::format_string("!if a do\n  b\nend || c\n", 98).unwrap(),
            "!if a do\n  b\nend || c"
        );
    }

    #[test]
    fn access_with_keywords_keeps_the_brackets() {
        assert_eq!(
            crate::format::format_string("expr[foo: bar, baz: bat]\n", 98).unwrap(),
            "expr[foo: bar, baz: bat]"
        );
    }

    // Identifiers and calls

    #[test]
    fn identifier_is_var() {
        assert_eq!(sx_of("foo"), "foo");
        assert_eq!(sx_of("µs"), "μs");
        assert_eq!(sx_of("ç"), "ç");
    }

    #[test]
    fn call_with_parens_records_closing() {
        let ast = parse_ok("foo(1, 2)");
        assert_eq!(sx(&ast), "foo(1, 2)");
        match ast {
            Ast::Call { meta, .. } => {
                assert_eq!(meta.closing, Some(Pos { line: 1, column: 9 }));
                assert!(!meta.no_parens);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn call_without_parens_sets_no_parens() {
        match parse_ok("foo 1, 2") {
            Ast::Call { meta, args, .. } => {
                assert!(meta.no_parens);
                assert_eq!(args.len(), 2);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(sx_of("foo 1, 2"), "foo 1, 2");
    }

    #[test]
    fn empty_parens_call_has_closing() {
        match parse_ok("foo()") {
            Ast::Call { meta, args, .. } => {
                assert!(args.is_empty());
                assert_eq!(meta.closing, Some(Pos { line: 1, column: 5 }));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn remote_call_with_parens() {
        assert_eq!(sx_of("Foo.bar(1)"), "Foo.bar(1)");
    }

    #[test]
    fn remote_call_without_parens() {
        assert_eq!(sx_of("IO.puts \"x\""), "IO.puts \"x\"");
    }

    #[test]
    fn remote_name_without_call_is_no_parens() {
        match parse_ok("Foo.bar") {
            Ast::Call {
                meta, args, callee, ..
            } => {
                assert!(meta.no_parens);
                assert!(args.is_empty());
                assert!(matches!(callee, Callee::Remote { .. }));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(sx_of("Foo.bar"), "Foo.bar");
    }

    #[test]
    fn remote_call_with_empty_parens() {
        assert_eq!(sx_of("Foo.bar()"), "Foo.bar()");
    }

    #[test]
    fn anonymous_call() {
        assert_eq!(sx_of("f.(1)"), "f.(1)");
    }

    #[test]
    fn double_call() {
        assert_eq!(sx_of("f(1)(2)"), "f(1)(2)");
    }

    #[test]
    fn call_with_do_block_and_else() {
        assert_eq!(sx_of("if x do\n 1\nelse\n 2\nend"), "if x do 1 else 2 end");
    }

    #[test]
    fn call_with_only_do_block() {
        assert_eq!(sx_of("foo do\n 1\nend"), "foo do 1 end");
    }

    #[test]
    fn do_block_records_do_and_end_positions() {
        match parse_ok("foo do\n  1\nend") {
            Ast::Call {
                do_block: Some(d), ..
            } => {
                assert_eq!(d.meta.pos, Pos { line: 1, column: 5 });
                assert_eq!(d.meta.end, Some(Pos { line: 3, column: 1 }));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn try_with_rescue_section() {
        assert_eq!(
            sx_of("try do\n 1\nrescue\n _ -> 2\nend"),
            "try do 1 rescue _ -> 2 end"
        );
    }

    #[test]
    fn case_with_stab_clauses_in_do_block() {
        assert_eq!(sx_of("case x do\n 1 -> :a\nend"), "case x do 1 -> :a end");
    }

    #[test]
    fn keyword_argument_in_call() {
        assert_eq!(sx_of("foo a: 1"), "foo a: 1");
    }

    // Operators

    #[test]
    fn multiplication_binds_tighter_than_addition() {
        assert_eq!(sx_of("1 + 2 * 3"), "(+ 1 (* 2 3))");
    }

    #[test]
    fn subtraction_is_left_associative() {
        assert_eq!(sx_of("a - b - c"), "(- (- a b) c)");
    }

    #[test]
    fn match_is_right_associative() {
        assert_eq!(sx_of("a = b = c"), "(= a (= b c))");
    }

    #[test]
    fn pipe_operator() {
        assert_eq!(sx_of("a |> b()"), "(|> a b())");
    }

    #[test]
    fn unary_minus_and_not() {
        assert_eq!(sx_of("-x"), "(- x)");
        assert_eq!(sx_of("not a"), "(not a)");
    }

    #[test]
    fn pin_operator_in_match() {
        assert_eq!(sx_of("^x = 1"), "(= (^ x) 1)");
    }

    #[test]
    fn module_attribute() {
        assert_eq!(sx_of("@foo"), "(@ foo)");
    }

    #[test]
    fn capture_of_integer_argument() {
        assert_eq!(sx_of("&1"), "(& 1)");
    }

    #[test]
    fn capture_of_function_with_arity() {
        assert_eq!(sx_of("&foo/1"), "(& (/ foo 1))");
    }

    #[test]
    fn capture_of_remote_function_with_arity() {
        assert_eq!(sx_of("&Mod.fun/2"), "(& (/ Mod.fun 2))");
    }

    #[test]
    fn range_with_step() {
        assert_eq!(sx_of("1..10//2"), "(// (.. 1 10) 2)");
    }

    #[test]
    fn binary_operator_counts_line_breaks_around_it() {
        for (src, newlines) in [
            ("foo\n|> bar", 1),
            ("foo |>\n  bar", 1),
            ("foo\n\n|> bar", 2),
            ("foo |> bar", 0),
        ] {
            match parse_ok(src) {
                Ast::Binary { meta, .. } => assert_eq!(meta.newlines, newlines, "{src:?}"),
                other => panic!("{src:?} is not a binary operator: {other:?}"),
            }
        }
    }

    #[test]
    fn map_accepts_bare_entries() {
        let Ast::Map { items, .. } = parse_ok("%{hello, foo}") else {
            panic!("not a map")
        };
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn guard_counts_line_breaks_before_when() {
        let Ast::Call {
            do_block: Some(block),
            ..
        } = parse_ok("case x do\n  a\n  when b -> c\nend")
        else {
            panic!("not a case block")
        };
        let Body::Clauses(clauses) = &block.sections[0].body else {
            panic!("no clauses")
        };
        assert_eq!(clauses[0].when_newlines, 1);
        let Ast::Call {
            do_block: Some(block),
            ..
        } = parse_ok("case x do\n  a when b -> c\nend")
        else {
            panic!("not a case block")
        };
        let Body::Clauses(clauses) = &block.sections[0].body else {
            panic!("no clauses")
        };
        assert_eq!(clauses[0].when_newlines, 0);
    }

    #[test]
    fn in_and_not_in() {
        assert_eq!(sx_of("a in b"), "(in a b)");
        assert_eq!(sx_of("a not in b"), "(not in a b)");
    }

    #[test]
    fn cons_bar_in_list() {
        assert_eq!(sx_of("[h | t]"), "[(| h t)]");
    }

    #[test]
    fn type_operator_in_bitstring() {
        assert_eq!(sx_of("<<x::8>>"), "<<(:: x 8)>>");
    }

    #[test]
    fn default_argument_operator() {
        assert_eq!(sx_of("f(a \\\\ 1)"), "f((\\\\ a 1))");
    }

    #[test]
    fn binary_operator_records_operator_position() {
        let ast = parse_ok("\"é\" = x");
        assert_eq!(binary_meta(&ast).pos, Pos { line: 1, column: 5 });
    }

    #[test]
    fn binary_operator_records_newlines_after_operator() {
        let ast = parse_ok("a +\n\n  b");
        assert_eq!(binary_meta(&ast).newlines, 2);
    }

    // Literals

    #[test]
    fn integer_token_text_is_kept() {
        assert_eq!(sx_of("0x1F"), "0x1F");
        assert_eq!(sx_of("1_000"), "1_000");
        assert_eq!(sx_of("0b101"), "0b101");
    }

    #[test]
    fn float_token_text_is_kept() {
        assert_eq!(sx_of("1.5e3"), "1.5e3");
    }

    #[test]
    fn char_literal() {
        assert_eq!(sx_of("?a"), "?a");
        assert_eq!(sx_of("?\\n"), "?\\n");
    }

    #[test]
    fn atoms() {
        assert_eq!(sx_of(":foo"), ":foo");
        assert_eq!(sx_of(":+"), ":+");
        assert_eq!(sx_of(":\"a b\""), ":\"a b\"");
    }

    #[test]
    fn booleans_and_nil() {
        assert_eq!(sx_of("true"), "true");
        assert_eq!(sx_of("nil"), "nil");
    }

    #[test]
    fn string_with_interpolation() {
        assert_eq!(sx_of("\"a#{b}c\""), "\"a#{b}c\"");
    }

    #[test]
    fn a_line_break_before_a_double_slash_operand_is_dropped() {
        assert_eq!(
            crate::format::format_string("7>\n//?\\n\n", 98).unwrap(),
            "7 > (//?\\n)"
        );
    }

    #[test]
    fn blanks_after_a_heredoc_opening_are_dropped() {
        assert_eq!(
            crate::format::format_string("x = \"\"\" \t\nabc\n\"\"\"\n", 98).unwrap(),
            "x = \"\"\"\nabc\n\"\"\""
        );
    }

    #[test]
    fn heredoc_records_delimiter_and_indentation() {
        let ast = parse_ok("x = \"\"\"\n  hi\n  \"\"\"\n");
        match ast {
            Ast::Binary { right, .. } => match *right {
                Ast::Str { meta, .. } => {
                    assert_eq!(meta.delimiter.as_deref(), Some("\"\"\""));
                    assert_eq!(meta.indentation, Some(2));
                }
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn charlist_literal() {
        assert_eq!(sx_of("'ab'"), "'ab'");
    }

    #[test]
    fn sigil_with_modifiers() {
        assert_eq!(sx_of("~r/a+/i"), "~r/a+/i");
    }

    #[test]
    fn aliases() {
        assert_eq!(sx_of("Foo.Bar"), "Foo.Bar");
    }

    #[test]
    fn list_records_closing() {
        match parse_ok("[1]") {
            Ast::List { meta, items } => {
                assert_eq!(items.len(), 1);
                assert_eq!(meta.closing, Some(Pos { line: 1, column: 3 }));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn empty_list_and_map() {
        assert_eq!(sx_of("[]"), "[]");
        assert_eq!(sx_of("%{}"), "%{}");
    }

    #[test]
    fn keyword_list_in_brackets_flattens_pairs() {
        assert_eq!(sx_of("[a: 1, b: 2]"), "[a: 1, b: 2]");
    }

    #[test]
    fn keyword_key_carries_keyword_format() {
        match parse_ok("[a: 1]") {
            Ast::List { items, .. } => match &items[0] {
                Ast::Pair { key, .. } => {
                    assert_eq!(key.meta().format, Some(Format::Keyword));
                    assert_eq!(key.meta().token.as_deref(), Some("a:"));
                }
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn tuple() {
        assert_eq!(sx_of("{1, :a}"), "{1, :a}");
    }

    #[test]
    fn bitstring() {
        assert_eq!(sx_of("<<1, 2>>"), "<<1, 2>>");
    }

    #[test]
    fn map_and_struct() {
        assert_eq!(sx_of("%{a: 1}"), "%{a: 1}");
        assert_eq!(sx_of("%Foo{a: 1}"), "%Foo{a: 1}");
    }

    #[test]
    fn access_call() {
        assert_eq!(sx_of("a[1]"), "access(a, 1)");
    }

    // Blocks, functions and clauses

    #[test]
    fn parenthesised_block() {
        assert_eq!(sx_of("(1; 2)"), "(1; 2)");
    }

    #[test]
    fn anonymous_function_without_args() {
        assert_eq!(sx_of("fn -> 1 end"), "fn -> 1 end");
    }

    #[test]
    fn anonymous_function_with_args() {
        assert_eq!(sx_of("fn a, b -> a end"), "fn a, b -> a end");
    }

    #[test]
    fn anonymous_function_with_guard() {
        assert_eq!(
            sx_of("fn x when x > 1 -> x end"),
            "fn x when (> x 1) -> x end"
        );
    }

    #[test]
    fn anonymous_function_records_end() {
        match parse_ok("fn -> 1 end") {
            Ast::Fn { meta, .. } => assert_eq!(meta.end, Some(Pos { line: 1, column: 9 })),
            other => panic!("{other:?}"),
        }
    }

    // Expression separators and comments

    #[test]
    fn end_of_expression_counts_blank_lines() {
        match parse_ok("a\n\n\nb") {
            Ast::Block {
                body: Body::Exprs(xs),
                ..
            } => {
                assert_eq!(
                    xs[0].meta().end_of_expression,
                    Some(EndOfExpression {
                        newlines: 3,
                        pos: Pos { line: 1, column: 2 }
                    })
                );
                assert!(xs[1].meta().end_of_expression.is_none());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn semicolon_is_zero_newlines() {
        match parse_ok("a; b") {
            Ast::Block {
                body: Body::Exprs(xs),
                ..
            } => {
                assert_eq!(
                    xs[0].meta().end_of_expression.as_ref().map(|e| e.newlines),
                    Some(0)
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn single_expression_file_is_not_wrapped() {
        assert_eq!(sx_of("a\n"), "a");
    }

    #[test]
    fn empty_file_is_empty_block() {
        match parse_ok("") {
            Ast::Block {
                body: Body::Exprs(xs),
                ..
            } => assert!(xs.is_empty()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn comments_record_eol_counts() {
        let (_, comments) = parse("# one\nx # two\n\n# three\ny").unwrap();
        assert_eq!(comments.len(), 3);
        assert_eq!(
            comments[0],
            Comment {
                line: 1,
                column: 1,
                text: "# one".into(),
                previous_eol_count: 1,
                next_eol_count: 1
            }
        );
        assert_eq!(
            comments[1],
            Comment {
                line: 2,
                column: 3,
                text: "# two".into(),
                previous_eol_count: 0,
                next_eol_count: 2
            }
        );
        assert_eq!(
            comments[2],
            Comment {
                line: 4,
                column: 1,
                text: "# three".into(),
                previous_eol_count: 2,
                next_eol_count: 1
            }
        );
    }

    #[test]
    fn comments_are_not_expressions() {
        assert_eq!(sx_of("# hi\nfoo"), "foo");
    }

    // Errors

    #[test]
    fn syntax_error_is_reported_with_position() {
        assert!(parse_err("foo(").starts_with("syntax error at"));
    }
}
