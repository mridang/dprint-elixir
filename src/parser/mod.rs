//! A hand-written port of Elixir's parser (`lib/elixir/src/elixir_parser.yrl`) that produces the quoted
//! form `Code.string_to_quoted_with_comments/2` returns with `literal_encoder`, `token_metadata`,
//! `columns` and `unescape: false`.
//!
//! The grammar's nonterminals are methods here, and the Erlang helpers keep their names (`build_op`,
//! `build_call`, `handle_literal`, `newlines_pair`, `annotate_eoe`, and so on). Expressions carry a
//! `Class`: a matched expression may take no `do` block and no comma, an unmatched one may take a
//! `do` block, and a no-parens one takes trailing commas. `Cx` passes down the matching restrictions
//! from the grammar, so a call inside an argument list leaves its `do` block to the outer call.

mod blocks;
mod calls;
mod containers;
mod expr;
mod helpers;
mod primary;

use crate::quoted::{Meta, MetaValue, Q};
use crate::tokenizer::{self, Comment, Tok, Token};

pub use helpers::{build_sequence, Parser};

/// A parse error: the message of the Erlang error, with its position when one is known.
pub type Res<T> = Result<T, String>;

/// Parses a whole file. The comments are those `Code.string_to_quoted_with_comments/2` returns.
pub fn parse(src: &str) -> Res<(Q, Vec<Comment>)> {
    let tokenized = tokenizer::tokenize(src).map_err(|e| format!("{}:{}: {}", e.line, e.column, e.message))?;
    let mut parser = Parser::new(tokenized.tokens);
    let exprs = parser.grammar()?;
    let comments = tokenized.comments;
    Ok((build_sequence(exprs, Meta::default()), comments))
}

/// The class of an expression, as the grammar's `matched_expr`, `unmatched_expr` and `no_parens_expr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Matched,
    Unmatched,
    NoParens,
}

/// An expression and its class.
#[derive(Debug, Clone)]
pub struct Ex {
    pub q: Q,
    pub class: Class,
}

/// Context flags. `n` lets the expression end in a no-parens call that takes commas (`foo a, b`);
/// `d` lets a `do` block attach to a call in this position.
#[derive(Clone, Copy, Debug)]
pub struct Cx {
    pub n: bool,
    pub d: bool,
}

impl Cx {
    /// A position where any expression may stand: a block body, a file, a parenthesised body.
    pub const TOP: Cx = Cx { n: true, d: true };
    /// Container elements and parenthesised call arguments: no no-parens call, but do blocks.
    pub const CONTAINER: Cx = Cx { n: false, d: true };
    /// The first argument of a no-parens call: a nested no-parens call may take the commas.
    pub const ARG_FIRST: Cx = Cx { n: true, d: false };
    /// A later argument of a no-parens call: matched only.
    pub const ARG_REST: Cx = Cx { n: false, d: false };
}

/// Metadata entries as the keyword list the formatter reads.
pub fn kv(key: &str, value: MetaValue) -> (String, MetaValue) {
    (key.to_string(), value)
}

/// `[line: l, column: c]`.
pub fn loc(line: u32, column: u32) -> Meta {
    Meta(vec![kv("line", MetaValue::Int(line as i64)), kv("column", MetaValue::Int(column as i64))])
}

/// The token's location, as `meta_from_token/1` builds it.
pub fn token_meta(t: &Token) -> Meta {
    loc(t.line, t.column)
}

/// Prepends `newlines: n` when `n > 0`, as `newlines/2` does.
pub fn with_newlines(n: u32, mut meta: Meta) -> Meta {
    if n > 0 {
        meta.0.insert(0, kv("newlines", MetaValue::Int(n as i64)));
    }
    meta
}

/// `[closing: [line:, column:]] ++ meta`, as `meta_from_token_with_closing/2` builds it.
pub fn with_closing(open: &Token, close: &Token) -> Meta {
    let mut m = token_meta(open);
    m.0.insert(0, kv("closing", MetaValue::Kw(token_meta(close))));
    m
}

/// `newlines_pair/2`: the newlines of the opening token and the closing location.
pub fn newlines_pair(open: &Token, close: &Token) -> Meta {
    let count = open.meta.newlines.unwrap_or(0);
    with_newlines(count, Meta(vec![kv("closing", MetaValue::Kw(token_meta(close)))]))
}

/// The quoted form of an interpolation's tokens, as `string_tokens_parse/2` builds it.
pub fn interpolation_form(tokens: &[Token], line: u32, column: u32) -> Res<Q> {
    let mut parser = Parser::new(tokens.to_vec());
    let exprs = parser.grammar()?;
    Ok(build_sequence(exprs, loc(line, column)))
}

/// Whether a token is the end-of-expression separator.
pub fn is_eol(tok: &Tok) -> bool {
    matches!(tok, Tok::Punct(p) if p == "eol")
}

/// A compact s-expression of a quoted form, for the parser's unit tests: `(form arg ...)`, with a
/// variable or an atom as its name.
#[cfg(test)]
pub(crate) fn sexp(q: &Q) -> String {
    match q {
        Q::Node { form, args: crate::quoted::Args::List(items), .. } => {
            let mut parts = vec![sexp(form)];
            parts.extend(items.iter().map(sexp));
            format!("({})", parts.join(" "))
        }
        Q::Node { form, .. } => sexp(form),
        Q::Atom(a) => a.clone(),
        Q::Integer(t) => t.clone(),
        other => format!("{other:?}"),
    }
}

/// The single expression of a source text, without its file block.
#[cfg(test)]
pub(crate) fn one(src: &str) -> Q {
    let (q, _) = parse(src).expect("the source parses");
    match q {
        Q::Node { form, args: crate::quoted::Args::List(mut items), .. } if matches!(*form, Q::Atom(ref a) if a == "__block__") && items.len() == 1 => items.remove(0),
        other => other,
    }
}
