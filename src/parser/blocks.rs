//! `do` blocks, the clauses (`->`) of `fn` and parenthesised groups, and the block keywords
//! (`else`, `after`, `rescue`, `catch`).

use super::helpers::{annotate_eoe, build_block, handle_literal, op_meta};
use super::{kv, token_meta, with_closing, Class, Cx, Parser, Res};
use crate::quoted::{Args, Meta, MetaValue, Q};
use crate::tokenizer::{OpKind, Tok, Token};

/// One item of a stab body: a clause (`args -> body`), or a plain expression.
pub enum Item {
    Arrow { meta: Meta, left: Vec<Q>, body: Q },
    Expr(Q),
}

impl Item {
    /// The item as an expression, for a body that is not a clause list.
    pub fn into_q(self) -> Q {
        match self {
            Item::Arrow { meta, left, body } => Q::node("->", meta, vec![Q::List(left), body]),
            Item::Expr(q) => q,
        }
    }
}

/// `collect_stab/3`: the clauses of a stab, each with the plain expressions after its arrow as its body.
pub fn collect_stab(items: Vec<Item>) -> Vec<Q> {
    let mut clauses: Vec<(Meta, Vec<Q>, Vec<Q>)> = Vec::new();
    for item in items {
        match item {
            Item::Arrow { meta, left, body } => clauses.push((meta, left, vec![body])),
            Item::Expr(q) => {
                if let Some((_, _, body)) = clauses.last_mut() {
                    body.push(q);
                }
            }
        }
    }
    clauses
        .into_iter()
        .map(|(meta, left, exprs)| {
            let body = build_block(exprs, Meta::default(), false);
            Q::node("->", meta, vec![Q::List(left), body])
        })
        .collect()
}

impl Parser {
    /// `stab`: the items of a body, up to a terminator (`end`, a block keyword or `)`).
    pub fn stab_items(&mut self) -> Res<Vec<Item>> {
        let mut items: Vec<Item> = Vec::new();
        loop {
            if self.at_body_end() {
                break;
            }
            let item = self.stab_item()?;
            items.push(item);
            if self.eat_eoe_annotating(&mut items) {
                continue;
            }
            break;
        }
        Ok(items)
    }

    /// Whether the body ends here: `end`, a block keyword, or a closing parenthesis.
    pub fn at_body_end(&self) -> bool {
        match self.peek_tok() {
            None => true,
            Some(Tok::BlockIdentifier(_)) => true,
            Some(Tok::Punct(p)) => matches!(p.as_str(), "end" | ")" | "]" | "}" | ">>"),
            _ => false,
        }
    }

    /// Consumes a separator after an item, annotating the item it follows, and tells whether
    /// the body continues.
    fn eat_eoe_annotating(&mut self, items: &mut [Item]) -> bool {
        let Some(eoe) = self.eat_eoe() else {
            return false;
        };
        if let Some(last) = items.last_mut() {
            match last {
                Item::Arrow { body, .. } => annotate_eoe(&eoe, body),
                Item::Expr(q) => annotate_eoe(&eoe, q),
            }
        }
        !self.at_body_end()
    }

    /// One item: `->` with no arguments, `args -> body`, or a plain expression.
    fn stab_item(&mut self) -> Res<Item> {
        if self.peek_tok().is_some_and(|t| matches!(t, Tok::Op(OpKind::StabOp, _))) {
            let arrow = self.bump().expect("arrow");
            return self.arrow_body(arrow, Vec::new());
        }
        if self.at_parens_clause() {
            let paren_open = self.bump().expect("open paren");
            let (args, paren_close) = self.clause_parens(&paren_open)?;
            let parens_meta = super::with_closing(&paren_open, &paren_close);
            // `stab_parens_many`: several arguments, or a lone keyword list, take the parens on the arrow.
            let many = args.len() != 1 || matches!(args.first(), Some(Q::List(_)));
            let args = if many { args } else { vec![build_block(args, parens_meta.clone(), true)] };
            let (left, arrow) = match self.peek_tok().cloned() {
                Some(Tok::Op(OpKind::WhenOp, _)) => {
                    let when = self.bump().expect("when");
                    let rhs = self.expr(0, Cx::TOP)?;
                    let mut when_args = args;
                    when_args.push(rhs.q);
                    let when_node = Q::node("when", token_meta(&when), when_args);
                    let arrow = self.expect_arrow()?;
                    (vec![when_node], arrow)
                }
                _ => {
                    let arrow = self.expect_arrow()?;
                    (args, arrow)
                }
            };
            let mut item = self.arrow_body_with_meta(arrow, left)?;
            if let (true, Item::Arrow { meta, .. }) = (many, &mut item) {
                meta.0.insert(0, kv("parens", MetaValue::Kw(parens_meta)));
            }
            return Ok(item);
        }
        let (args, class) = self.clause_args()?;
        if self.peek_tok().is_some_and(|t| matches!(t, Tok::Op(OpKind::StabOp, _))) {
            let arrow = self.bump().expect("arrow");
            let arrow = self.with_eol(arrow);
            let left = unwrap_when(args);
            return self.arrow_body_with_meta(arrow, left);
        }
        let _ = class;
        if args.len() == 1 {
            return Ok(Item::Expr(args.into_iter().next().expect("one")));
        }
        self.error("syntax error: expected -> in a clause")
    }

    /// The first argument of a clause expression, with the `do`-block flag of a block item.
    fn clause_args(&mut self) -> Res<(Vec<Q>, Class)> {
        // `call_args_no_parens_kw`: a clause head may open with keyword pairs.
        if self.at_kw() {
            return Ok((vec![Q::List(self.kw_list(Cx::ARG_FIRST)?)], Class::Matched));
        }
        let first = self.expr(0, Cx::TOP)?;
        if first.class == Class::NoParens {
            return Ok((vec![first.q], Class::NoParens));
        }
        let mut args = vec![first.q];
        let mut many = false;
        while self.eat_punct(",").is_some() {
            many = true;
            if self.at_kw() {
                args.push(Q::List(self.kw_list(Cx::ARG_REST)?));
                break;
            }
            args.push(self.expr(0, Cx::ARG_REST)?.q);
        }
        Ok((args, if many { Class::NoParens } else { Class::Matched }))
    }

    /// Whether a parenthesised group at the cursor is a clause's argument list: a balanced group
    /// followed by `->` or `when`.
    fn at_parens_clause(&self) -> bool {
        if !self.at_punct("(") {
            return false;
        }
        let mut depth = 0i32;
        let mut k = 0;
        loop {
            let Some(tok) = self.peek_ahead(k) else {
                return false;
            };
            match &tok.tok {
                Tok::Punct(p) if p == "(" || p == "[" || p == "{" || p == "<<" || p == "%{}" || p == "%" => depth += 1,
                Tok::ParenIdentifier(_) | Tok::BracketIdentifier(_) => depth += 1,
                // `stab_parens_many` holds arguments only: an arrow inside the group makes it a clause list.
                Tok::Op(OpKind::StabOp, _) if depth == 1 => return false,
                Tok::Punct(p) if p == ")" || p == "]" || p == "}" || p == ">>" => {
                    depth -= 1;
                    if depth == 0 {
                        return matches!(self.peek_ahead(k + 1).map(|t| &t.tok), Some(Tok::Op(OpKind::StabOp, _) | Tok::Op(OpKind::WhenOp, _)));
                    }
                }
                _ => {}
            }
            k += 1;
        }
    }

    /// `( args )` of a clause: the arguments and the closing token.
    fn clause_parens(&mut self, open: &Token) -> Res<(Vec<Q>, Token)> {
        let mut args = Vec::new();
        // `open_paren` and `close_paren` may each have a newline inside them.
        self.eat_eol();
        if let Some(close) = self.eat_close_paren() {
            return Ok((args, close));
        }
        loop {
            self.eat_eol();
            if self.at_kw() {
                // `call_args_no_parens_kw_expr`: a keyword value may be a call without parentheses.
                args.push(Q::List(self.kw_list(Cx::ARG_FIRST)?));
            } else {
                args.push(self.expr(0, Cx::CONTAINER)?.q);
            }
            if self.eat_punct(",").is_none() {
                break;
            }
        }
        self.eat_eol();
        let close = self.expect_punct(")")?;
        let _ = open;
        Ok((args, close))
    }

    fn eat_close_paren(&mut self) -> Option<Token> {
        self.eat_punct(")")
    }

    fn expect_arrow(&mut self) -> Res<Token> {
        match self.peek_tok() {
            Some(Tok::Op(OpKind::StabOp, _)) => {
                let tok = self.bump().expect("arrow");
                Ok(self.with_eol(tok))
            }
            _ => self.error("syntax error: expected ->"),
        }
    }

    /// The body after an arrow, or `nil` when the arrow ends the clause.
    fn arrow_body(&mut self, arrow: Token, left: Vec<Q>) -> Res<Item> {
        let arrow = self.with_eol(arrow);
        self.arrow_body_with_meta(arrow, left)
    }

    fn arrow_body_with_meta(&mut self, arrow: Token, left: Vec<Q>) -> Res<Item> {
        let meta = op_meta(arrow.line, arrow.column, arrow.meta.newlines.unwrap_or(0));
        let body = if self.at_body_end() || self.at_eoe() {
            handle_literal(Q::Atom("nil".into()), &arrow, Meta::default())
        } else {
            self.expr(0, Cx::TOP)?.q
        };
        Ok(Item::Arrow { meta, left, body })
    }

    /// `do ... end` with its `else`, `after`, `rescue` and `catch` clauses.
    pub fn do_block(&mut self) -> Res<super::calls::DoBlock> {
        let do_tok = self.expect_punct("do")?;
        self.eat_eoe();
        let items = self.stab_items()?;
        let mut pairs = vec![Q::Tuple2(
            Box::new(handle_literal(Q::Atom("do".into()), &do_tok, Meta::default())),
            Box::new(self.body_of(items, token_meta(&do_tok), true)),
        )];
        while let Some(Tok::BlockIdentifier(name)) = self.peek_tok().cloned() {
            let tok = self.bump().expect("block identifier");
            let key = handle_literal(Q::Atom(name.clone()), &tok, Meta::default());
            self.eat_eoe();
            let body = if self.at_body_end() {
                Q::node("__block__", token_meta(&tok), vec![])
            } else {
                let block_items = self.stab_items()?;
                self.body_of(block_items, Meta::default(), false)
            };
            pairs.push(Q::Tuple2(Box::new(key), Box::new(body)));
        }
        let end = self.expect_punct("end")?;
        let meta = Meta(vec![kv("do", MetaValue::Kw(token_meta(&do_tok))), kv("end", MetaValue::Kw(token_meta(&end)))]);
        Ok(super::calls::DoBlock { meta, pairs })
    }

    /// `build_stab/2`: a stab's clauses, or a block of expressions.
    fn body_of(&mut self, items: Vec<Item>, meta: Meta, parens: bool) -> Q {
        if matches!(items.first(), Some(Item::Arrow { .. })) {
            return Q::List(collect_stab(items));
        }
        let exprs: Vec<Q> = items.into_iter().map(Item::into_q).collect();
        if exprs.is_empty() {
            return Q::node("__block__", meta, vec![]);
        }
        build_block(exprs, meta, parens)
    }

    /// `fn ... end`: an anonymous function of clauses.
    pub fn fn_expr(&mut self) -> Res<Q> {
        let mut fn_tok = self.expect_punct("fn")?;
        // `fn_eoe -> 'fn' eoe`: a separator after `fn` is recorded as its newlines.
        if let Some(eoe) = self.eat_eoe() {
            fn_tok.meta.newlines = eoe.meta.newlines;
        }
        let items = self.stab_items()?;
        let end = self.expect_punct("end")?;
        if !matches!(items.first(), Some(Item::Arrow { .. })) {
            return self.error("expected anonymous functions to be defined with -> inside: 'fn'");
        }
        let mut meta = op_meta(fn_tok.line, fn_tok.column, fn_tok.meta.newlines.unwrap_or(0));
        let closing = with_closing(&fn_tok, &end);
        meta.0.retain(|(k, _)| k == "newlines");
        meta.0.extend(closing.0);
        Ok(Q::node("fn", meta, collect_stab(items)))
    }
}

/// `unwrap_when/1`: a trailing `when` with two parts takes the arguments before it.
fn unwrap_when(mut args: Vec<Q>) -> Vec<Q> {
    if let Some(Q::Node { form, meta, args: Args::List(parts) }) = args.last() {
        if matches!(form.as_ref(), Q::Atom(a) if a == "when") && parts.len() == 2 {
            let meta = meta.clone();
            let parts = parts.clone();
            args.pop();
            let mut all: Vec<Q> = args;
            all.extend(parts);
            return vec![Q::node("when", meta, all)];
        }
    }
    args
}


#[cfg(test)]
mod tests {
    use super::super::{one, sexp};
    use crate::quoted::Q;

    #[test]
    fn a_newline_inside_clause_parens_is_allowed() {
        assert!(super::super::parse("fn (\n) -> 1 end").is_ok());
    }

    #[test]
    fn a_separator_after_fn_is_allowed_before_the_clauses() {
        assert!(super::super::parse("fn;\n-> 1 end").is_ok());
    }

    #[test]
    fn a_lone_keyword_head_takes_the_parens_on_its_arrow() {
        let Q::Node { args: crate::quoted::Args::List(items), .. } = one("fn (k: f a, b) -> 1 end") else {
            panic!("expected fn")
        };
        let Q::Node { meta, .. } = &items[0] else { panic!("expected a clause") };
        assert!(meta.get("parens").is_some());
    }

    #[test]
    fn a_group_holding_an_arrow_is_an_expression_not_a_clause_head() {
        assert_eq!(sexp(&one("((a, b -> 1) -> 2)")), "(__block__ [(-> [(__block__ [(-> [a b] (__block__ 1))])] (__block__ 2))])");
    }
}

#[cfg(test)]
mod keyword_head_tests {
    #[test]
    fn a_clause_head_may_open_with_keyword_pairs() {
        assert!(super::super::parse("case x do\n  file: {a, b} -> 1\nend").is_ok());
    }
}
