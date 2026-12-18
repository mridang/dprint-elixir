//! Calls: parenthesised arguments, no-parens arguments (`call_args_no_parens_*`), the callee forms
//! `build_call/2` accepts, and `do` blocks that attach to a call.

use super::{kv, newlines_pair, token_meta, Class, Cx, Parser, Res};
use crate::quoted::{Args, Meta, MetaValue, Q};
use crate::tokenizer::{Tok, Token};

/// A callee, as the grammar's `dot_*_identifier` and `build_call/2` see it.
pub enum Callee {
    /// `name` at a location: an identifier or an operator identifier.
    Ident { name: String, at: Token, op: bool },
    /// `left.name`: the dot's location, the identifier's location, and the target.
    Dot { dot: Token, id: Meta, left: Q, name: String },
    /// `left.(...)`: the dot-call's location and the target.
    DotCall { dot: Token, left: Q },
}

/// The argument list of a parenthesised call: its metadata and its arguments.
pub struct ParenArgs {
    pub meta: Meta,
    pub args: Vec<Q>,
}

/// The `do` block of a call: its metadata and the keyword list `[{do: body}, {else: body}, ...]`.
pub struct DoBlock {
    pub meta: Meta,
    pub pairs: Vec<Q>,
}

/// `build_call/2`: the form, metadata and arguments of a call.
pub fn build_call(callee: Callee, args: Vec<Q>) -> (Q, Meta, Vec<Q>) {
    match callee {
        Callee::Ident { name, at, op } => {
            let mut meta = token_meta(&at);
            if op && args.len() == 1 {
                meta.0.insert(0, kv("ambiguous_op", MetaValue::Nil));
            }
            (Q::Atom(name), meta, args)
        }
        Callee::Dot { dot, id, left, name } => {
            let form = Q::node(".", token_meta(&dot), vec![left, Q::Atom(name)]);
            (form, id, args)
        }
        Callee::DotCall { dot, left } => {
            let meta = token_meta(&dot);
            let form = Q::node(".", meta.clone(), vec![left]);
            (form, meta, args)
        }
    }
}

/// `build_identifier/1`: a callee that takes no arguments, as a variable or a `no_parens` call.
pub fn build_identifier(callee: Callee) -> Q {
    match callee {
        Callee::Ident { name, at, .. } => Q::var(&name, token_meta(&at), "nil"),
        Callee::Dot { dot, id, left, name } => {
            let mut meta = Meta(vec![kv("no_parens", MetaValue::Bool(true))]);
            meta.0.extend(id.0);
            let form = Q::node(".", token_meta(&dot), vec![left, Q::Atom(name)]);
            Q::Node { form: Box::new(form), meta, args: Args::List(vec![]) }
        }
        Callee::DotCall { dot, left } => {
            let meta = Meta(vec![kv("no_parens", MetaValue::Bool(true))]);
            let form = Q::node(".", token_meta(&dot), vec![left]);
            Q::Node { form: Box::new(form), meta, args: Args::List(vec![]) }
        }
    }
}

/// Builds the call with the arguments of `call_args_parens`, and the do block when one follows.
pub fn build_parens(callee: Callee, paren: ParenArgs, block: Option<DoBlock>) -> Q {
    let (form, meta, mut args) = build_call(callee, paren.args);
    let (block_meta, block_args) = match block {
        Some(b) => (b.meta, b.pairs),
        None => (Meta::default(), Vec::new()),
    };
    if !block_args.is_empty() {
        args.push(Q::List(block_args));
    }
    let mut out = block_meta;
    out.0.extend(paren.meta.0);
    out.0.extend(meta.0);
    Q::Node { form: Box::new(form), meta: out, args: Args::List(args) }
}

/// Builds a no-parens call with its arguments and an optional do block.
pub fn build_no_parens(callee: Callee, mut args: Vec<Q>, block: Option<DoBlock>) -> Q {
    let (block_meta, block_args) = match block {
        Some(b) => (b.meta, b.pairs),
        None => (Meta::default(), Vec::new()),
    };
    if !block_args.is_empty() {
        args.push(Q::List(block_args));
    }
    let (form, meta, args) = build_call(callee, args);
    let mut out = block_meta;
    out.0.extend(meta.0);
    Q::Node { form: Box::new(form), meta: out, args: Args::List(args) }
}

/// Whether a token can begin an argument of a no-parens call.
pub fn starts_argument(tok: &Tok) -> bool {
    match tok {
        Tok::Identifier(_)
        | Tok::Alias(_)
        | Tok::ParenIdentifier(_)
        | Tok::BracketIdentifier(_)
        | Tok::DoIdentifier(_)
        | Tok::OpIdentifier(_)
        | Tok::CaptureInt(_)
        | Tok::KwIdentifier(_)
        | Tok::KwIdentifierInterp(_)
        | Tok::Atom(_)
        | Tok::AtomQuoted(_)
        | Tok::AtomInterp(_)
        | Tok::Char(_)
        | Tok::Int(_)
        | Tok::Float(_)
        | Tok::String(..)
        | Tok::Sigil { .. } => true,
        Tok::Op(kind, _) => matches!(
            kind,
            crate::tokenizer::OpKind::UnaryOp | crate::tokenizer::OpKind::AtOp | crate::tokenizer::OpKind::CaptureOp | crate::tokenizer::OpKind::EllipsisOp
        ),
        Tok::Punct(p) => matches!(
            p.as_str(),
            "(" | "[" | "{" | "<<" | "%{}" | "%" | "fn" | "true" | "false" | "nil"
        ),
        _ => false,
    }
}

impl Parser {
    /// `call_args_parens`: `( args )` with keyword arguments as a last list.
    pub fn call_args_parens(&mut self) -> Res<ParenArgs> {
        let open = self.expect_punct("(")?;
        let open = self.with_eol(open);
        let mut args: Vec<Q> = Vec::new();
        let mut kw: Vec<Q> = Vec::new();
        let close = loop {
            if let Some(close) = self.eat_close(")") {
                break close;
            }
            if self.at_kw() {
                kw = self.kw_list(Cx::CONTAINER)?;
            } else {
                args.push(self.expr(0, Cx::CONTAINER)?.q);
            }
            if self.eat_punct(",").is_some() {
                continue;
            }
            let close = self.expect_close(")")?;
            break close;
        };
        if !kw.is_empty() {
            args.push(Q::List(kw));
        }
        Ok(ParenArgs { meta: newlines_pair(&open, &close), args })
    }

    /// Consumes a closing token, with an `eol` in front of it, when the next token is that closer.
    pub fn eat_close(&mut self, closer: &str) -> Option<Token> {
        if self.at_punct(closer) {
            return self.bump();
        }
        None
    }

    /// Like `eat_close`, but an `eol` may precede the closer, which is then the closer's token.
    pub fn expect_close(&mut self, closer: &str) -> Res<Token> {
        if self.eat_eol().is_some() {
            return self.expect_punct(closer);
        }
        self.expect_punct(closer)
    }

    /// Whether the cursor is at a keyword key (`key:` or a quoted `"key":`).
    pub fn at_kw(&self) -> bool {
        matches!(self.peek_tok(), Some(Tok::KwIdentifier(_) | Tok::KwIdentifierInterp(_)))
    }

    /// `kw_base`: `key: value` pairs, separated by commas, with `container_expr` values. A comma
    /// is taken only when another keyword follows it, so a trailing comma stays for the caller.
    pub fn kw_list(&mut self, cx: Cx) -> Res<Vec<Q>> {
        let mut pairs = Vec::new();
        loop {
            let key = self.kw_key()?;
            let value = self.expr(0, cx)?;
            pairs.push(Q::Tuple2(Box::new(key), Box::new(value.q)));
            let next_is_kw = matches!(self.peek_ahead(1).map(|t| &t.tok), Some(Tok::KwIdentifier(_) | Tok::KwIdentifierInterp(_)));
            if !(self.at_punct(",") && next_is_kw) {
                break;
            }
            self.bump();
        }
        Ok(pairs)
    }

    /// The key of a keyword pair, with its `eol`, as `kw_eol` builds it.
    pub fn kw_key(&mut self) -> Res<Q> {
        let Some(tok) = self.bump() else {
            return self.error("syntax error: expected a keyword");
        };
        self.eat_eol();
        let mut meta = Meta::default();
        if tok.meta.delimiter.is_some() {
            meta.0.push(kv("delimiter", MetaValue::Str(tok.meta.delimiter.clone().unwrap_or_default())));
        }
        meta.0.push(kv("format", MetaValue::Atom("keyword".into())));
        let atom = match &tok.tok {
            Tok::KwIdentifier(name) => Q::Atom(name.clone()),
            _ => return Err(format!("{}:{}: syntax error: expected a keyword", tok.line, tok.column)),
        };
        Ok(super::helpers::handle_literal(atom, &tok, meta))
    }

    /// `call_args_no_parens_*`: the arguments of a call written without parentheses. A single
    /// first argument that is itself a no-parens call takes the commas (`class` is `NoParens`).
    pub fn no_parens_args(&mut self) -> Res<(Vec<Q>, Class)> {
        if self.at_kw() {
            let pairs = self.kw_list(Cx::ARG_FIRST)?;
            return Ok((vec![Q::List(pairs)], Class::Matched));
        }
        let first = self.expr(0, Cx::ARG_FIRST)?;
        if first.class == Class::NoParens {
            return Ok((vec![first.q], Class::NoParens));
        }
        let mut args = vec![first.q];
        let mut many = false;
        while self.eat_punct(",").is_some() {
            many = true;
            if self.at_kw() {
                let pairs = self.kw_list(Cx::ARG_REST)?;
                args.push(Q::List(pairs));
                break;
            }
            args.push(self.expr(0, Cx::ARG_REST)?.q);
        }
        Ok((args, if many { Class::NoParens } else { Class::Matched }))
    }

    /// Whether the next token is a `do` that can start a block.
    pub fn at_do(&self) -> bool {
        self.at_punct("do")
    }

    /// A no-parens call's argument start check at the cursor.
    pub fn can_start_no_parens(&self) -> bool {
        self.peek_tok().is_some_and(starts_argument)
    }

}

#[cfg(test)]
mod tests {
    use super::super::one;
    use crate::quoted::{Q, MetaValue};

    #[test]
    fn operator_identifier_with_one_argument_is_ambiguous() {
        let Q::Node { meta, .. } = one("x -1") else { panic!("expected a call") };
        assert_eq!(meta.get("ambiguous_op"), Some(&MetaValue::Nil));
    }

    #[test]
    fn operator_identifier_in_a_no_parens_call_is_ambiguous() {
        let Q::Node { meta, .. } = one("mod -13") else { panic!("expected a call") };
        assert_eq!(meta.get("ambiguous_op"), Some(&MetaValue::Nil));
    }
}
