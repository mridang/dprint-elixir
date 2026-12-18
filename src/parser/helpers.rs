//! The token cursor and the Erlang helpers that shape statements and literals: `build_block`,
//! `annotate_eoe`, `handle_literal` and the `newlines` family.

use super::{kv, loc, token_meta, with_newlines, Class, Cx, Ex, Res};
use crate::quoted::{Args, Meta, MetaValue, Q};
use crate::tokenizer::{Tok, Token};

/// The depth limit for nested expressions, so that deep input is an error, not a stack overflow.
const MAX_DEPTH: u32 = 400;

pub struct Parser {
    pub toks: Vec<Token>,
    pub pos: usize,
    depth: u32,
}

impl Parser {
    pub fn new(toks: Vec<Token>) -> Self {
        Parser { toks, pos: 0, depth: 0 }
    }

    pub fn peek(&self) -> Option<&Token> {
        self.toks.get(self.pos)
    }

    pub fn peek_tok(&self) -> Option<&Tok> {
        self.peek().map(|t| &t.tok)
    }

    pub fn peek_ahead(&self, k: usize) -> Option<&Token> {
        self.toks.get(self.pos + k)
    }

    pub fn bump(&mut self) -> Option<Token> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    pub fn at_punct(&self, p: &str) -> bool {
        matches!(self.peek_tok(), Some(Tok::Punct(q)) if q == p)
    }

    pub fn eat_punct(&mut self, p: &str) -> Option<Token> {
        if self.at_punct(p) {
            self.bump()
        } else {
            None
        }
    }

    pub fn expect_punct(&mut self, p: &str) -> Res<Token> {
        match self.eat_punct(p) {
            Some(t) => Ok(t),
            None => self.error(&format!("syntax error: expected '{p}'")),
        }
    }

    pub fn error<T>(&self, msg: &str) -> Res<T> {
        match self.peek() {
            Some(t) => Err(format!("{}:{}: {msg} near {:?}", t.line, t.column, t.tok)),
            None => Err(format!("end of file: {msg}")),
        }
    }

    /// Consumes an `eol` token and returns its newline count.
    pub fn eat_eol(&mut self) -> Option<u32> {
        match self.peek() {
            Some(t) if matches!(&t.tok, Tok::Punct(p) if p == "eol") => {
                let count = t.meta.newlines.unwrap_or(0);
                self.pos += 1;
                Some(count)
            }
            _ => None,
        }
    }

    /// `next_is_eol/2`: a token followed by an `eol` takes the eol's count, and the eol is consumed.
    pub fn with_eol(&mut self, mut token: Token) -> Token {
        if let Some(count) = self.eat_eol() {
            token.meta.newlines = Some(count);
        }
        token
    }

    /// Counts a nesting level; errors past the limit so that deep input cannot overflow the stack.
    pub fn enter(&mut self) -> Res<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("expression is nested too deeply".to_string());
        }
        Ok(())
    }

    pub fn leave(&mut self) {
        self.depth -= 1;
    }

    /// Whether the cursor is at an end-of-expression separator.
    pub fn at_eoe(&self) -> bool {
        matches!(self.peek_tok(), Some(Tok::Punct(p)) if p == "eol" || p == ";")
    }

    /// `eoe` (`eol`, `;` or `eol ;`): consumes the separator and returns its first token.
    pub fn eat_eoe(&mut self) -> Option<Token> {
        let first = match self.peek_tok() {
            Some(Tok::Punct(p)) if p == "eol" || p == ";" => self.bump()?,
            _ => return None,
        };
        while let Some(Tok::Punct(p)) = self.peek_tok() {
            if p == "eol" || p == ";" {
                self.pos += 1;
            } else {
                break;
            }
        }
        Some(first)
    }

    /// `grammar`: the file's expressions, with their end-of-expression annotations.
    pub fn grammar(&mut self) -> Res<Vec<Q>> {
        let mut exprs: Vec<Q> = Vec::new();
        loop {
            if let Some(eoe) = self.eat_eoe() {
                if let Some(last) = exprs.last_mut() {
                    annotate_eoe(&eoe, last);
                }
                continue;
            }
            if self.peek().is_none() {
                break;
            }
            let Ex { q, .. } = self.expr(0, Cx::TOP)?;
            exprs.push(q);
            if self.peek().is_some() && !self.at_eoe() {
                return self.error("syntax error before");
            }
        }
        Ok(exprs)
    }
}

/// `build_sequence/2`: a file or an interpolation as one expression.
pub fn build_sequence(exprs: Vec<Q>, meta: Meta) -> Q {
    if exprs.len() == 1 {
        build_block(exprs, Meta::default(), false)
    } else {
        build_block(exprs, meta, false)
    }
}

/// `build_block/3`: one expression stands for itself, with `parens` metadata when parenthesised;
/// several expressions make a `__block__`.
pub fn build_block(mut exprs: Vec<Q>, block_meta: Meta, parens: bool) -> Q {
    // A lone `unquote_splicing(x)` is wrapped in a block, whether or not it is parenthesised.
    if let [Q::Node { form, args: Args::List(items), .. }] = exprs.as_slice() {
        if matches!(form.as_ref(), Q::Atom(a) if a == "unquote_splicing") && items.len() == 1 {
            return Q::node("__block__", block_meta, exprs);
        }
    }
    if exprs.len() == 1 {
        let q = exprs.pop().expect("one expression");
        return match q {
            Q::Node { form, mut meta, args } => {
                if parens {
                    meta.0.insert(0, kv("parens", MetaValue::Kw(block_meta)));
                }
                Q::Node { form, meta, args }
            }
            other => other,
        };
    }
    Q::node("__block__", block_meta, exprs)
}

/// `annotate_eoe/2`: the expression before a separator records where it ends.
pub fn annotate_eoe(eoe: &Token, q: &mut Q) {
    let mut end = vec![kv("newlines", MetaValue::Int(eoe.meta.newlines.unwrap_or(0) as i64))];
    end.extend(token_meta(eoe).0);
    let entry = kv("end_of_expression", MetaValue::Kw(Meta(end)));
    if let Q::Node { form, meta, args } = q {
        if matches!(form.as_ref(), Q::Atom(a) if a == "->") {
            if let Args::List(items) = args {
                if let Some(Q::Node { meta: body_meta, .. }) = items.get_mut(1) {
                    body_meta.0.insert(0, entry);
                }
            }
            return;
        }
        meta.0.insert(0, entry);
    }
}

/// `handle_literal/3`: the literal encoder wraps a literal as `{:__block__, meta, [literal]}`.
pub fn handle_literal(lit: Q, token: &Token, extra: Meta) -> Q {
    let mut meta = extra;
    meta.0.extend(token_meta(token).0);
    Q::literal(meta, lit)
}

/// `handle_number/3`: a number carries its source text as `token:`.
pub fn handle_number(lit: Q, token: &Token, text: &str) -> Q {
    handle_literal(lit, token, Meta(vec![kv("token", MetaValue::Str(text.to_string()))]))
}

/// `newlines_op/1` followed by `meta_from_location/1`: an operator's metadata.
pub fn op_meta(line: u32, column: u32, newlines: u32) -> Meta {
    with_newlines(newlines, loc(line, column))
}

/// The class of a combined expression, from the classes of its operands (`build_op` in the grammar).
pub fn combine_class(left: Class, right: Class) -> Class {
    match (left, right) {
        (_, Class::NoParens) if left == Class::Matched => Class::NoParens,
        (_, Class::NoParens) | (_, Class::Unmatched) | (Class::Unmatched, _) => Class::Unmatched,
        (Class::NoParens, _) => Class::NoParens,
        (Class::Matched, Class::Matched) => Class::Matched,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{one, sexp};

    #[test]
    fn a_lone_unquote_splicing_is_wrapped_in_a_block() {
        assert_eq!(sexp(&one("quote do\n  unquote_splicing(x)\nend")), "(quote [{(__block__ do) (__block__ (unquote_splicing x))}])");
    }

    #[test]
    fn a_lone_unquote_splicing_in_parentheses_is_wrapped_in_a_block() {
        assert_eq!(sexp(&one("(unquote_splicing(x))")), "(__block__ (unquote_splicing x))");
    }
}
