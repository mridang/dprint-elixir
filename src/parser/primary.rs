//! Primary expressions and their postfix forms: identifiers and their calls, literals and strings,
//! parentheses, access with `[]`, and `.` calls and aliases.

use super::calls::{build_identifier, build_no_parens, build_parens, Callee, ParenArgs};
use super::expr::{build_nullary, DOT_PREC};
use super::helpers::{handle_literal, handle_number, build_block};
use super::{kv, loc, newlines_pair, token_meta, with_closing, Class, Cx, Ex, Parser, Res};
use crate::quoted::{Args, Meta, MetaValue, Q};
use crate::tokenizer::{OpKind, StrKind, Tok, Token};

/// The metadata of a keyword-free `Alias` segment: `[last: [line:, column:], line:, column:]`.
fn alias_meta(tok: &Token) -> Meta {
    let mut m = token_meta(tok);
    m.0.insert(0, kv("last", MetaValue::Kw(token_meta(tok))));
    m
}

/// `build_dot/3`'s identifier metadata: the quote of a quoted name as `delimiter`, then the location.
fn dot_id_meta(tok: &Token) -> Meta {
    let mut meta = loc(tok.line, tok.column);
    if let Some(delim) = &tok.meta.delimiter {
        meta.0.insert(0, kv("delimiter", MetaValue::Str(delim.clone())));
    }
    meta
}

impl Parser {
    /// A primary expression, then its postfix forms that bind at least as tightly as `min`.
    pub fn primary(&mut self, min: u32, cx: Cx) -> Res<Ex> {
        let Some(tok) = self.peek().cloned() else {
            return self.error("syntax error: unexpected end of file");
        };
        let ex = match &tok.tok {
            Tok::Identifier(name) => {
                self.bump();
                let callee = Callee::Ident { name: name.clone(), at: tok.clone(), op: false };
                self.no_parens_or_var(callee, cx)?
            }
            Tok::DoIdentifier(name) => {
                self.bump();
                let callee = Callee::Ident { name: name.clone(), at: tok.clone(), op: false };
                if cx.d && self.at_do() {
                    let block = self.do_block()?;
                    Ex { q: build_no_parens(callee, Vec::new(), Some(block)), class: Class::Unmatched }
                } else {
                    Ex { q: build_identifier(callee), class: Class::Matched }
                }
            }
            Tok::OpIdentifier(name) => {
                self.bump();
                let callee = Callee::Ident { name: name.clone(), at: tok.clone(), op: true };
                let (args, class) = self.no_parens_args()?;
                let block = if cx.d && self.at_do() { Some(self.do_block()?) } else { None };
                let class = if block.is_some() { Class::Unmatched } else { class };
                Ex { q: build_no_parens(callee, args, block), class }
            }
            Tok::ParenIdentifier(name) => {
                self.bump();
                let callee = Callee::Ident { name: name.clone(), at: tok.clone(), op: false };
                self.paren_call(callee, cx)?
            }
            Tok::BracketIdentifier(name) => {
                self.bump();
                let callee = Callee::Ident { name: name.clone(), at: tok.clone(), op: false };
                let base = build_identifier(callee);
                // Under `@` the bracket belongs to the attribute, so the operand leaves it alone.
                if min > DOT_PREC {
                    Ex { q: base, class: Class::Matched }
                } else {
                    let access = self.bracket_access(base)?;
                    Ex { q: access, class: Class::Matched }
                }
            }
            Tok::Alias(name) => {
                self.bump();
                Ex { q: Q::node("__aliases__", alias_meta(&tok), vec![Q::Atom(name.clone())]), class: Class::Matched }
            }
            Tok::Op(OpKind::RangeOp | OpKind::EllipsisOp, _) => {
                self.bump();
                build_nullary(&tok)
            }
            Tok::CaptureInt(_) => {
                self.bump();
                let Some(int) = self.bump() else {
                    return self.error("syntax error: expected an integer after &");
                };
                let text = match &int.tok {
                    Tok::Int(t) => t.clone(),
                    _ => return self.error("syntax error: expected an integer after &"),
                };
                Ex { q: Q::node("&", loc(tok.line, tok.column), vec![Q::Integer(text)]), class: Class::Matched }
            }
            _ => {
                let q = self.literal_or_group(min)?;
                Ex { q, class: Class::Matched }
            }
        };
        self.postfix(ex, min, cx)
    }

    /// An identifier that may begin a no-parens call: `foo a` or `foo a, b`, a `do` block when
    /// the context allows one, or a variable.
    fn no_parens_or_var(&mut self, callee: Callee, cx: Cx) -> Res<Ex> {
        if self.can_start_no_parens() {
            let (args, class) = self.no_parens_args()?;
            if cx.d && self.at_do() {
                let block = self.do_block()?;
                return Ok(Ex { q: build_no_parens(callee, args, Some(block)), class: Class::Unmatched });
            }
            return Ok(Ex { q: build_no_parens(callee, args, None), class });
        }
        Ok(Ex { q: build_identifier(callee), class: Class::Matched })
    }

    /// `name(args)`, with a do block after it when the context allows one.
    pub fn paren_call(&mut self, callee: Callee, cx: Cx) -> Res<Ex> {
        let paren = self.call_args_parens()?;
        self.nested_parens(callee, paren, cx)
    }

    /// `callee(args)(more)`: a second argument list calls the result of the first.
    fn nested_parens(&mut self, callee: Callee, paren: ParenArgs, cx: Cx) -> Res<Ex> {
        if !self.at_punct("(") {
            let block = if cx.d && self.at_do() { Some(self.do_block()?) } else { None };
            let class = if block.is_some() { Class::Unmatched } else { Class::Matched };
            return Ok(Ex { q: build_parens(callee, paren, block), class });
        }
        let identifier = build_parens(callee, paren, None);
        let Q::Node { meta: id_meta, .. } = &identifier else {
            return Ok(Ex { q: identifier, class: Class::Matched });
        };
        let location: Vec<(String, MetaValue)> =
            id_meta.0.iter().filter(|(k, _)| k == "line" || k == "column").cloned().collect();
        let second = self.call_args_parens()?;
        let block = if cx.d && self.at_do() { Some(self.do_block()?) } else { None };
        let class = if block.is_some() { Class::Unmatched } else { Class::Matched };
        let block_meta = block.as_ref().map(|b| b.meta.clone()).unwrap_or_default();
        let mut meta = block_meta;
        meta.0.extend(second.meta.0);
        meta.0.extend(location);
        let mut args = second.args;
        if let Some(b) = block {
            if !b.pairs.is_empty() {
                args.push(Q::List(b.pairs));
            }
        }
        Ok(Ex { q: Q::Node { form: Box::new(identifier), meta, args: Args::List(args) }, class })
    }

    /// The postfix forms: `.name`, `.Alias`, `.{...}`, `.(...)`, `.name(...)`, and `[...]` access.
    pub fn postfix(&mut self, mut ex: Ex, min: u32, cx: Cx) -> Res<Ex> {
        loop {
            if self.at_punct("[") && min <= DOT_PREC {
                let base = ex.q;
                ex = Ex { q: self.bracket_access(base)?, class: Class::Matched };
                continue;
            }
            if DOT_PREC < min {
                break;
            }
            match self.peek_tok() {
                Some(Tok::DotCallOp) => {
                    let dot = self.bump().expect("dot call");
                    let callee = Callee::DotCall { dot, left: ex.q };
                    let paren = self.call_args_parens()?;
                    ex = self.nested_parens(callee, paren, cx)?;
                }
                Some(Tok::Punct(p)) if p == "." => {
                    let dot = self.bump().expect("dot");
                    self.eat_eol();
                    ex = self.dot_segment(dot, ex, cx)?;
                }
                _ => break,
            }
        }
        Ok(ex)
    }

    /// What follows `left.`: a name with its call, an alias, a `{...}` container, or bracket access.
    fn dot_segment(&mut self, dot: Token, left: Ex, cx: Cx) -> Res<Ex> {
        let Some(tok) = self.peek().cloned() else {
            return self.error("syntax error after .");
        };
        match &tok.tok {
            Tok::Alias(name) => {
                self.bump();
                let seg = Q::Atom(name.clone());
                let q = match left.q {
                    Q::Node { form, mut meta, args: Args::List(mut items) } if matches!(form.as_ref(), Q::Atom(a) if a == "__aliases__") => {
                        meta.0.retain(|(k, _)| k != "last");
                        meta.0.insert(0, kv("last", MetaValue::Kw(token_meta(&tok))));
                        items.push(seg);
                        Q::Node { form, meta, args: Args::List(items) }
                    }
                    other => {
                        let meta = token_meta(&dot);
                        let mut m = meta;
                        m.0.insert(0, kv("last", MetaValue::Kw(token_meta(&tok))));
                        Q::node("__aliases__", m, vec![other, seg])
                    }
                };
                Ok(Ex { q, class: Class::Matched })
            }
            Tok::Punct(p) if p == "{" => {
                self.bump();
                let open = self.with_eol(tok.clone());
                let (items, close) = self.container_args_braced(&open)?;
                let form = Q::node(".", token_meta(&dot), vec![left.q, Q::Atom("{}".into())]);
                let mut meta = newlines_pair(&open, &close);
                meta.0.extend(token_meta(&dot).0);
                Ok(Ex { q: Q::Node { form: Box::new(form), meta, args: Args::List(items) }, class: Class::Matched })
            }
            Tok::BracketIdentifier(name) => {
                self.bump();
                let id = Callee::Dot { dot: dot.clone(), id: dot_id_meta(&tok), left: left.q, name: name.clone() };
                let base = build_identifier(id);
                Ok(Ex { q: self.bracket_access(base)?, class: Class::Matched })
            }
            Tok::ParenIdentifier(name) => {
                self.bump();
                let callee = Callee::Dot { dot, id: dot_id_meta(&tok), left: left.q, name: name.clone() };
                self.paren_call(callee, cx)
            }
            Tok::Identifier(name) | Tok::OpIdentifier(name) | Tok::DoIdentifier(name) => {
                self.bump();
                let callee = Callee::Dot { dot, id: dot_id_meta(&tok), left: left.q, name: name.clone() };
                let op = matches!(tok.tok, Tok::OpIdentifier(_));
                if op {
                    let (args, class) = self.no_parens_args()?;
                    return Ok(Ex { q: build_no_parens(callee, args, None), class });
                }
                if matches!(tok.tok, Tok::DoIdentifier(_)) {
                    if cx.d {
                        let block = self.do_block()?;
                        return Ok(Ex { q: build_no_parens(callee, Vec::new(), Some(block)), class: Class::Unmatched });
                    }
                    return Ok(Ex { q: build_identifier(callee), class: Class::Matched });
                }
                self.no_parens_or_var(callee, cx)
            }
            _ => self.error("syntax error after ."),
        }
    }

    /// `expr[arg]`: the access call `Access.get(expr, arg)`.
    pub fn bracket_access(&mut self, base: Q) -> Res<Q> {
        let open = self.expect_punct("[")?;
        let open = self.with_eol(open);
        let arg = if self.at_kw() {
            Q::List(self.kw_list(Cx::CONTAINER)?)
        } else {
            self.expr(0, Cx::CONTAINER)?.q
        };
        self.eat_punct(",");
        let close = self.expect_close("]")?;
        let mut meta = newlines_pair(&open, &close);
        meta.0.extend(token_meta(&open).0);
        meta.0.insert(0, kv("from_brackets", MetaValue::Bool(true)));
        let form = Q::node(".", meta.clone(), vec![Q::Atom("Elixir.Access".into()), Q::Atom("get".into())]);
        Ok(Q::Node { form: Box::new(form), meta, args: Args::List(vec![base, arg]) })
    }

    /// Literals, strings, sigils, parenthesised groups and the containers.
    fn literal_or_group(&mut self, _min: u32) -> Res<Q> {
        let Some(tok) = self.peek().cloned() else {
            return self.error("syntax error: unexpected end of file");
        };
        match &tok.tok {
            Tok::Int(value) => {
                self.bump();
                let text = tok.meta.text.clone().unwrap_or_else(|| value.clone());
                Ok(handle_number(Q::Integer(text.clone()), &tok, &text))
            }
            Tok::Float(_) => {
                self.bump();
                let text = tok.meta.text.clone().unwrap_or_default();
                Ok(handle_number(Q::Float(text.clone()), &tok, &text))
            }
            Tok::Char(_) => {
                self.bump();
                let text = tok.meta.text.clone().unwrap_or_default();
                Ok(handle_number(Q::Integer(text.clone()), &tok, &text))
            }
            Tok::Atom(name) => {
                self.bump();
                let extra = if matches!(name.as_str(), "true" | "false" | "nil") {
                    Meta(vec![kv("format", MetaValue::Atom("atom".into()))])
                } else {
                    Meta::default()
                };
                Ok(handle_literal(Q::Atom(name.clone()), &tok, extra))
            }
            Tok::AtomInterp(parts) => {
                self.bump();
                let binary = Q::node("<<>>", loc(tok.line, tok.column), self.string_parts(parts)?);
                let callee = Q::node(".", loc(tok.line, tok.column), vec![Q::Atom("erlang".into()), Q::Atom("binary_to_atom".into())]);
                let meta = Meta(vec![kv("delimiter", MetaValue::Str(tok.meta.delimiter.clone().unwrap_or_default()))]);
                let mut meta = meta;
                meta.0.extend(token_meta(&tok).0);
                Ok(Q::Node { form: Box::new(callee), meta, args: Args::List(vec![binary, Q::Atom("utf8".into())]) })
            }
            Tok::AtomQuoted(name) => {
                self.bump();
                let delim = tok.meta.delimiter.clone().unwrap_or_default();
                Ok(handle_literal(Q::Atom(name.clone()), &tok, Meta(vec![kv("delimiter", MetaValue::Str(delim))])))
            }
            Tok::Punct(p) if matches!(p.as_str(), "true" | "false" | "nil") => {
                self.bump();
                Ok(handle_literal(Q::Atom(p.clone()), &tok, Meta::default()))
            }
            Tok::String(kind, parts) => {
                self.bump();
                self.string_literal(*kind, parts, &tok)
            }
            Tok::Sigil { name, parts, modifiers } => {
                self.bump();
                self.sigil(name, parts, modifiers, &tok)
            }
            Tok::Punct(p) if p == "(" => self.paren_group(),
            Tok::Punct(p) if p == "[" => self.list(),
            Tok::Punct(p) if p == "{" => self.tuple(),
            Tok::Punct(p) if p == "<<" => self.bitstring(),
            Tok::Punct(p) if p == "%{}" => self.map(),
            Tok::Punct(p) if p == "%" => self.struct_literal(),
            Tok::Punct(p) if p == "fn" => self.fn_expr(),
            Tok::Punct(p) if p == "eol" => self.error("syntax error before end of line"),
            _ => self.error("syntax error"),
        }
    }

    /// `"..."`, `'...'` and their heredoc forms: a literal, or a `<<>>` of its parts.
    fn string_literal(&mut self, kind: StrKind, parts: &[crate::tokenizer::Part], tok: &Token) -> Res<Q> {
        let (delim, heredoc) = match kind {
            StrKind::Bin => ("\"", false),
            StrKind::List => ("'", false),
            StrKind::BinHeredoc => ("\"\"\"", true),
            StrKind::ListHeredoc => ("'''", true),
        };
        let mut extra = vec![kv("delimiter", MetaValue::Str(delim.into()))];
        if heredoc {
            if let Some(indent) = tok.meta.indentation {
                extra.push(kv("indentation", MetaValue::Int(indent)));
            }
        }
        let extra = Meta(extra);
        let is_list = matches!(kind, StrKind::List | StrKind::ListHeredoc);
        if let [crate::tokenizer::Part::Text(text)] = parts {
            let lit = if is_list { Q::Charlist(text.clone()) } else { Q::Binary(text.clone()) };
            return Ok(handle_literal(lit, tok, extra));
        }
        let parts_q = self.string_parts(parts)?;
        let mut meta = extra;
        meta.0.extend(token_meta(tok).0);
        if is_list {
            let form = Q::node(".", token_meta(tok), vec![Q::Atom("Elixir.List".into()), Q::Atom("to_charlist".into())]);
            return Ok(Q::Node { form: Box::new(form), meta, args: Args::List(vec![Q::List(parts_q)]) });
        }
        Ok(Q::node("<<>>", meta, parts_q))
    }

    /// The parts of an interpolated string: raw text, or `"#{expr}"` as `to_string/1` with `::binary`.
    pub fn string_parts(&mut self, parts: &[crate::tokenizer::Part]) -> Res<Vec<Q>> {
        let mut out = Vec::new();
        for part in parts {
            match part {
                crate::tokenizer::Part::Text(t) => out.push(Q::Binary(t.clone())),
                crate::tokenizer::Part::Interpolation { line, column, end_line, end_column, tokens } => {
                    let form_q = super::interpolation_form(tokens, *line, *column)?;
                    let at = loc(*line, *column);
                    let mut closing = Meta(vec![kv("closing", MetaValue::Kw(loc(*end_line, *end_column)))]);
                    closing.0.extend(at.0.clone());
                    let mut inner = Meta(vec![kv("from_interpolation", MetaValue::Bool(true))]);
                    inner.0.extend(closing.0);
                    let to_string = Q::node(".", at.clone(), vec![Q::Atom("Elixir.Kernel".into()), Q::Atom("to_string".into())]);
                    let call = Q::Node { form: Box::new(to_string), meta: inner, args: Args::List(vec![form_q]) };
                    let binary = Q::var("binary", at.clone(), "nil");
                    out.push(Q::node("::", at, vec![call, binary]));
                }
            }
        }
        Ok(out)
    }

    /// A sigil: `~name<<>>` with its modifiers as a charlist.
    fn sigil(&mut self, name: &str, parts: &[crate::tokenizer::Part], modifiers: &str, tok: &Token) -> Res<Q> {
        let parts_q = self.string_parts(parts)?;
        let mut meta = Meta(vec![kv("delimiter", MetaValue::Str(tok.meta.delimiter.clone().unwrap_or_default()))]);
        meta.0.extend(token_meta(tok).0);
        let mut body_meta = token_meta(tok);
        if let Some(indent) = tok.meta.indentation {
            body_meta.0.insert(0, kv("indentation", MetaValue::Int(indent)));
        }
        let body = Q::node("<<>>", body_meta, parts_q);
        let mods = Q::Charlist(modifiers.to_string());
        Ok(Q::node(name, meta, vec![body, mods]))
    }

    /// `(expr)`, `(a; b)`, `(a -> b)` and `()`.
    fn paren_group(&mut self) -> Res<Q> {
        let open = self.bump().expect("open paren");
        let open = self.with_eol(open);
        if let Some(close) = self.eat_close(")") {
            let meta = Meta(vec![kv("parens", MetaValue::Kw(with_closing(&open, &close)))]);
            return Ok(Q::node("__block__", meta, vec![]));
        }
        if self.eat_punct(";").is_some() {
            if let Some(close) = self.eat_close(")") {
                return Ok(Q::node("__block__", with_closing(&open, &close), vec![]));
            }
        }
        let items = self.stab_items()?;
        let close = self.expect_close(")")?;
        self.paren_stab(&open, items, &close)
    }
}

/// `build_paren_stab/3`: the body of a parenthesised group, as a block or as a clause list.
impl Parser {
    pub fn paren_stab(&mut self, open: &Token, items: Vec<super::blocks::Item>, close: &Token) -> Res<Q> {
        let is_stab = matches!(items.first(), Some(super::blocks::Item::Arrow { .. }));
        if !is_stab {
            let exprs: Vec<Q> = items.into_iter().map(super::blocks::Item::into_q).collect();
            if let [Q::Node { form, .. }] = exprs.as_slice() {
                if matches!(form.as_ref(), Q::Atom(a) if a == "!" || a == "not") {
                    return Ok(Q::node("__block__", Meta::default(), exprs));
                }
            }
            return Ok(build_block(exprs, with_closing(open, close), true));
        }
        let clauses = super::blocks::collect_stab(items);
        Ok(handle_literal(Q::List(clauses), open, newlines_pair(open, close)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{one, sexp};

    #[test]
    fn at_takes_one_bracket_of_its_own() {
        assert_eq!(sexp(&one("@x[1]")), "((. Elixir.Access get) (@ x) (__block__ 1))");
    }

    #[test]
    fn inner_at_takes_the_bracket_and_the_outer_at_wraps_it() {
        assert_eq!(sexp(&one("@@x[1]")), "(@ ((. Elixir.Access get) (@ x) (__block__ 1)))");
    }

    #[test]
    fn at_binds_tighter_than_a_dot_call() {
        assert_eq!(sexp(&one("@x.y")), "((. (@ x) y))");
    }

    #[test]
    fn quoted_dot_name_records_its_delimiter() {
        let crate::quoted::Q::Node { meta, .. } = one("x.\"q\"") else { panic!("expected a call") };
        assert_eq!(meta.get("delimiter"), Some(&crate::quoted::MetaValue::Str("\"".into())));
    }

    #[test]
    fn empty_parentheses_carry_only_their_parens_metadata() {
        let crate::quoted::Q::Node { meta, .. } = one("()") else { panic!("expected a block") };
        assert!(meta.get("line").is_none());
        assert!(meta.get("parens").is_some());
    }
}
