//! Container literals: lists, tuples, bitstrings, maps and structs, with their keyword and
//! association elements.

use super::{kv, newlines_pair, token_meta, Class, Cx, Ex, Parser, Res};
use crate::quoted::{MetaValue, Q};
use crate::tokenizer::{OpKind, Tok, Token};

/// The precedence that keeps `|` and `=>` out of a map key or base: they are handled by the map.
const ABOVE_PIPE: u32 = 71;

impl Parser {
    /// `container_args` up to a closing `}`, with the closing token.
    pub fn container_args_braced(&mut self, open: &Token) -> Res<(Vec<Q>, Token)> {
        let _ = open;
        let mut items = Vec::new();
        loop {
            if self.eat_eol().is_some() && self.at_punct("}") {
                let close = self.bump().expect("closer");
                return Ok((items, close));
            }
            if self.at_punct("}") {
                let close = self.bump().expect("closer");
                return Ok((items, close));
            }
            if self.at_kw() {
                items.push(Q::List(self.kw_list(Cx::CONTAINER)?));
            } else {
                items.push(self.expr(0, Cx::CONTAINER)?.q);
            }
            if self.eat_punct(",").is_none() {
                self.eat_eol();
                let close = self.expect_punct("}")?;
                return Ok((items, close));
            }
        }
    }

    /// `[ ... ]`: a list literal, wrapped as the literal encoder wraps it.
    pub fn list(&mut self) -> Res<Q> {
        let open = self.expect_punct("[")?;
        let open = self.with_eol(open);
        let mut items = Vec::new();
        let close = loop {
            if self.eat_eol().is_some() && self.at_punct("]") {
                break self.bump().expect("closer");
            }
            if self.at_punct("]") {
                break self.bump().expect("closer");
            }
            if self.at_kw() {
                items.extend(self.kw_list(Cx::CONTAINER)?);
            } else {
                items.push(self.expr(0, Cx::CONTAINER)?.q);
            }
            if self.eat_punct(",").is_none() {
                self.eat_eol();
                break self.expect_punct("]")?;
            }
        };
        let mut meta = newlines_pair(&open, &close);
        meta.0.extend(token_meta(&open).0);
        Ok(Q::literal(meta, Q::List(items)))
    }

    /// `{ ... }`: a 2-tuple literal, or a `{}` call for any other arity.
    pub fn tuple(&mut self) -> Res<Q> {
        let open = self.expect_punct("{")?;
        let open = self.with_eol(open);
        let (items, close) = self.container_args_braced(&open)?;
        // `tuple -> open_curly kw_data '}'` in elixir_parser.yrl: a keyword list alone is refused.
        if let [Q::List(_)] = items.as_slice() {
            return Err(format!("{}:{}: unexpected keyword list inside tuple", open.line, open.column));
        }
        let mut meta = newlines_pair(&open, &close);
        meta.0.extend(token_meta(&open).0);
        if let [a, b] = items.as_slice() {
            let pair = Q::Tuple2(Box::new(a.clone()), Box::new(b.clone()));
            return Ok(Q::literal(meta, pair));
        }
        Ok(Q::node("{}", meta, items))
    }

    /// `<< ... >>`: a bitstring, with its segments as arguments.
    pub fn bitstring(&mut self) -> Res<Q> {
        let open = self.expect_punct("<<")?;
        let open = self.with_eol(open);
        let (items, close) = self.container_args_braced_as(&open, "<<", ">>")?;
        let mut meta = newlines_pair(&open, &close);
        meta.0.extend(token_meta(&open).0);
        Ok(Q::node("<<>>", meta, items))
    }

    fn container_args_braced_as(&mut self, open: &Token, _start: &str, end: &str) -> Res<(Vec<Q>, Token)> {
        let _ = open;
        let mut items = Vec::new();
        loop {
            self.eat_eol();
            if self.at_punct(end) {
                let close = self.bump().expect("closer");
                return Ok((items, close));
            }
            if self.at_kw() {
                // `container_args_base ',' kw_data`: a bitstring's keyword pairs are one list item.
                items.push(Q::List(self.kw_list(Cx::CONTAINER)?));
            } else {
                items.push(self.expr(0, Cx::CONTAINER)?.q);
            }
            if self.eat_punct(",").is_none() {
                self.eat_eol();
                let close = self.expect_punct(end)?;
                return Ok((items, close));
            }
        }
    }

    /// `%{ ... }`, `%{base | ...}`: a map, or a map update of a base.
    pub fn map(&mut self) -> Res<Q> {
        let marker = self.expect_punct("%{}")?;
        let _ = marker;
        self.eat_eol();
        let open = self.expect_punct("{")?;
        let open = self.with_eol(open);
        self.map_body(open)
    }

    /// A struct's base (`map_base_expr`): a name without call arguments, an alias, or a unary
    /// operator applied to one of those.
    fn struct_base(&mut self) -> Res<Ex> {
        let Some(tok) = self.peek().cloned() else {
            return self.error("syntax error: expected a struct name");
        };
        match &tok.tok {
            Tok::Identifier(name) => {
                self.bump();
                Ok(Ex { q: Q::var(name, token_meta(&tok), "nil"), class: Class::Matched })
            }
            Tok::Op(kind, _) if matches!(kind, crate::tokenizer::OpKind::AtOp | crate::tokenizer::OpKind::UnaryOp) => {
                self.bump();
                let operand = self.struct_base()?;
                Ok(super::expr::build_unary(tok, operand))
            }
            _ => self.primary(0, Cx::CONTAINER),
        }
    }

    /// The body of a map after `{`: pairs, keywords, or an update.
    fn map_body(&mut self, open: Token) -> Res<Q> {
        self.eat_eol();
        if self.at_punct("}") {
            let close = self.bump().expect("closer");
            let mut meta = newlines_pair(&open, &close);
            meta.0.extend(token_meta(&open).0);
            return Ok(Q::node("%{}", meta, vec![]));
        }
        if self.at_kw() {
            let pairs = self.map_kw_data()?;
            let close = self.expect_close("}")?;
            return Ok(map_node(&open, &close, pairs));
        }
        let first = self.expr(ABOVE_PIPE, Cx::CONTAINER)?;
        if let Some(pipe) = self.eat_pipe() {
            if self.at_kw() {
                let pairs = self.map_kw_data()?;
                return self.map_update(&open, first, &pipe, pairs);
            }
            let second = self.expr(ABOVE_PIPE, Cx::CONTAINER)?;
            if self.peek_binary().is_some() {
                // `x | a :: b => 1` is the pair `(x | a) :: b`, not an update.
                let joined = super::expr::build_op(first, pipe, second)?;
                let key = self.continue_expr(joined, 0, Cx::CONTAINER)?;
                return self.map_pairs(&open, key);
            }
            let pairs = self.map_pairs_after_base(second)?;
            return self.map_update(&open, first, &pipe, pairs);
        }
        // A key may go on through the operators looser than `|`, such as `::` and `when`.
        let key = self.continue_expr(first, 0, Cx::CONTAINER)?;
        self.map_pairs(&open, key)
    }

    /// The pairs of a map from its first key on, the key having been parsed.
    fn map_pairs(&mut self, open: &Token, first: Ex) -> Res<Q> {
        let mut pairs = Vec::new();
        let mut key = first;
        loop {
            if self.at_assoc() {
                let assoc = self.expect_assoc()?;
                let value = self.expr(0, Cx::CONTAINER)?;
                pairs.push(Q::Tuple2(Box::new(with_assoc(key.q, &assoc)), Box::new(value.q)));
            } else {
                pairs.push(key.q);
            }
            if self.eat_punct(",").is_none() {
                break;
            }
            self.eat_eol();
            if self.at_punct("}") {
                break;
            }
            if self.at_kw() {
                pairs.extend(self.map_kw_data()?);
                break;
            }
            key = self.expr(0, Cx::CONTAINER)?;
        }
        let close = self.expect_close("}")?;
        Ok(map_node(open, &close, pairs))
    }

    /// `base | items`: a map update, its `|` recording the newlines after it.
    fn map_update(&mut self, open: &Token, base: Ex, pipe: &Token, pairs: Vec<Q>) -> Res<Q> {
        let close = self.expect_close("}")?;
        let pipe_meta = super::helpers::op_meta(pipe.line, pipe.column, pipe.meta.newlines.unwrap_or(0));
        let update = Q::node("|", pipe_meta, vec![base.q, Q::List(pairs)]);
        Ok(map_node(open, &close, vec![update]))
    }

    /// `kw_data` in a map: keyword pairs that may end in one comma before the closing brace.
    fn map_kw_data(&mut self) -> Res<Vec<Q>> {
        let pairs = self.kw_list(Cx::CONTAINER)?;
        if self.at_punct(",") {
            self.bump();
            self.eat_eol();
        }
        Ok(pairs)
    }

    /// Consumes a `|` that separates a map base from its updates.
    fn eat_pipe(&mut self) -> Option<Token> {
        match self.peek_tok() {
            Some(Tok::Op(OpKind::PipeOp, _)) => {
                let tok = self.bump()?;
                Some(self.with_eol(tok))
            }
            _ => None,
        }
    }

    /// Whether the next token is a `=>`.
    fn at_assoc(&self) -> bool {
        matches!(self.peek_tok(), Some(Tok::Op(OpKind::AssocOp, _)))
    }

    /// Consumes a `=>` and returns it, with the eol it may carry.
    fn expect_assoc(&mut self) -> Res<Token> {
        match self.peek_tok() {
            Some(Tok::Op(OpKind::AssocOp, _)) => {
                let tok = self.bump().expect("assoc");
                Ok(self.with_eol(tok))
            }
            _ => self.error("syntax error: expected =>"),
        }
    }

    /// The items of a map update after `base |`, the first item having been parsed as `first`.
    fn map_pairs_after_base(&mut self, first: Ex) -> Res<Vec<Q>> {
        let mut pairs = Vec::new();
        let mut key = first;
        loop {
            if self.at_assoc() {
                let assoc = self.expect_assoc()?;
                let value = self.expr(0, Cx::CONTAINER)?;
                pairs.push(Q::Tuple2(Box::new(with_assoc(key.q, &assoc)), Box::new(value.q)));
            } else {
                pairs.push(key.q);
            }
            if self.eat_punct(",").is_none() {
                break;
            }
            self.eat_eol();
            if self.at_punct("}") {
                break;
            }
            if self.at_kw() {
                pairs.extend(self.map_kw_data()?);
                break;
            }
            key = self.expr(0, Cx::CONTAINER)?;
        }
        Ok(pairs)
    }

    /// `%Base{...}` and `%Base{...}` as a struct: `%` applied to its base and map.
    pub fn struct_literal(&mut self) -> Res<Q> {
        let percent = self.expect_punct("%")?;
        let base = self.struct_base()?;
        self.eat_eol();
        let open = self.expect_punct("{")?;
        let open = self.with_eol(open);
        let map = self.map_body(open)?;
        Ok(Q::node("%", token_meta(&percent), vec![base.q, map]))
    }

}

/// `build_map/3`: a `%{}` node with its pairs.
fn map_node(open: &Token, close: &Token, pairs: Vec<Q>) -> Q {
    let mut meta = newlines_pair(open, close);
    meta.0.extend(token_meta(open).0);
    Q::node("%{}", meta, pairs)
}

/// `with_assoc_meta/2`: a key records where its `=>` was.
fn with_assoc(key: Q, assoc: &Token) -> Q {
    match key {
        Q::Node { form, mut meta, args } => {
            meta.0.insert(0, kv("assoc", MetaValue::Kw(token_meta(assoc))));
            Q::Node { form, meta, args }
        }
        other => other,
    }
}


#[cfg(test)]
mod tests {
    use super::super::{one, sexp};

    #[test]
    fn map_keywords_may_end_in_a_comma() {
        assert_eq!(sexp(&one("%{a: 1,}")), "(%{} {(__block__ a) (__block__ 1)})");
    }

    #[test]
    fn map_keywords_after_pairs_may_end_in_a_comma() {
        assert_eq!(sexp(&one("%{:b => 2, a: 1,}")), "(%{} {(__block__ b) (__block__ 2)} {(__block__ a) (__block__ 1)})");
    }

    #[test]
    fn map_key_goes_on_through_type_op() {
        assert_eq!(sexp(&one("%{k :: v => 1}")), "(%{} {(:: k v) (__block__ 1)})");
    }

    #[test]
    fn map_update_takes_a_bare_call_as_its_only_item() {
        assert_eq!(sexp(&one("%{x | unquote_splicing(foo: :bar)}")), "(%{} (| x [(unquote_splicing [{(__block__ foo) (__block__ bar)}])]))");
    }

    #[test]
    fn pipe_before_a_looser_operator_is_part_of_the_key() {
        assert_eq!(sexp(&one("%{x | a :: b => 1}")), "(%{} {(:: (| x a) b) (__block__ 1)})");
    }

    #[test]
    fn bitstring_keyword_pairs_are_one_list_item() {
        assert_eq!(sexp(&one("<<a, k: 1>>")), "(<<>> a [{(__block__ k) (__block__ 1)}])");
    }
}
