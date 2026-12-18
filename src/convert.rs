//! Typed AST to the quoted term that `Code.string_to_quoted_with_comments!/2` returns with
//! `literal_encoder: &{:ok, {:__block__, &2, [&1]}}`, `token_metadata: true` and `columns: true`,
//! which is what `Code.format_string!/2` hands to `Code.Formatter`.
//!
//! `Code.Normalizer.normalize/2` is not part of that pipeline: `format_string!/2` never calls it
//! (only `quoted_to_algebra/2` does), so this module produces the raw parser shape.
//!
//! Metadata key order follows `lib/elixir/src/elixir_parser.yrl`; the formatter reads keys, so the
//! order only matters for exact comparisons in the tests.
//!
//! Not converted yet: string, charlist, sigil and quoted-atom interpolation (`StrPart::Interpolation`
//! carries no positions), `%{map | ...}` updates, the `=>` association `assoc` metadata, the
//! `parens` metadata of parenthesised stab arguments, and the `newlines` of brackets and `fn`.

use crate::ast::{Ast, Body, Callee, Clause, Comment, DoBlock, Format, Meta as AstMeta, Pos, StrPart};
use crate::quoted::{Meta, MetaValue, Q};

type Kv = Vec<(String, MetaValue)>;

fn kv(key: &str, value: MetaValue) -> (String, MetaValue) {
    (key.to_string(), value)
}

fn at(p: Pos) -> Kv {
    vec![kv("line", MetaValue::Int(p.line as i64)), kv("column", MetaValue::Int(p.column as i64))]
}

fn at_kw(p: Pos) -> MetaValue {
    MetaValue::Kw(Meta(at(p)))
}

fn meta(parts: Vec<Kv>) -> Meta {
    Meta(parts.into_iter().flatten().collect())
}

fn closing(c: Option<Pos>) -> Kv {
    c.map(|p| vec![kv("closing", at_kw(p))]).unwrap_or_default()
}

fn newlines(n: u32) -> Kv {
    if n > 0 {
        vec![kv("newlines", MetaValue::Int(n as i64))]
    } else {
        Vec::new()
    }
}

fn delimiter(m: &AstMeta) -> Kv {
    m.delimiter.iter().map(|d| kv("delimiter", MetaValue::Str(d.clone()))).collect()
}

fn indentation(m: &AstMeta) -> Kv {
    m.indentation.map(|i| kv("indentation", MetaValue::Int(i as i64))).into_iter().collect()
}

fn token(m: &AstMeta) -> Kv {
    m.token.iter().map(|t| kv("token", MetaValue::Str(t.clone()))).collect()
}

fn keyword_format(m: &AstMeta) -> Kv {
    match m.format {
        Some(Format::Keyword) => vec![kv("format", MetaValue::Atom("keyword".into()))],
        None => Vec::new(),
    }
}

/// `[parens: [closing: c, line: open.line, column: open.column]]`, the entry `build_block/3` adds.
fn parens_entry(c: Pos, open: Pos) -> Kv {
    let mut inner = closing(Some(c));
    inner.extend(at(open));
    vec![kv("parens", MetaValue::Kw(Meta(inner)))]
}

fn raw_text(parts: &[StrPart]) -> String {
    parts
        .iter()
        .map(|p| match p {
            StrPart::Text(t) => t.as_str(),
            StrPart::Interpolation(_) => panic!("convert: string interpolation is not converted yet"),
        })
        .collect()
}

/// Codepoint of a `?c` character literal token.
fn char_value(tok: &str) -> i64 {
    let body = tok.strip_prefix('?').unwrap_or(tok);
    let mut chars = body.chars();
    match chars.next() {
        Some('\\') => match chars.next() {
            Some('n') => 10,
            Some('t') => 9,
            Some('r') => 13,
            Some('s') => 32,
            Some('0') => 0,
            Some('a') => 7,
            Some('b') => 8,
            Some('f') => 12,
            Some('v') => 11,
            Some('e') => 27,
            Some(c) => c as i64,
            None => 92,
        },
        Some(c) => c as i64,
        None => 0,
    }
}

/// The formatter-facing quoted form of a whole file.
pub fn to_quoted(ast: &Ast) -> Q {
    expr(ast)
}

/// Comments in the shape `Code.Formatter` reads: line, column, previous_eol_count,
/// next_eol_count and text. The typed AST already computes the eol counts the way
/// `Code.string_to_quoted_with_comments/2` does, so this is a copy. The placement of comments
/// into `leading_comments` and `trailing_comments` metadata (`Code.attach_comments/2`) is not done here.
pub fn to_comments(comments: &[Comment]) -> Vec<Comment> {
    comments.to_vec()
}

/// An expression as it appears in a body or argument list. The `end_of_expression` annotation
/// goes first in the node's metadata, as `annotate_eoe/2` prepends it.
fn expr(ast: &Ast) -> Q {
    let mut q = build(ast);
    if let Some(eoe) = &ast.meta().end_of_expression {
        let mut value = newlines(eoe.newlines);
        value.extend(at(eoe.pos));
        prepend(&mut q, kv("end_of_expression", MetaValue::Kw(meta(vec![value]))));
    }
    q
}

fn prepend(q: &mut Q, entry: (String, MetaValue)) {
    match q {
        Q::Node { meta, .. } => meta.0.insert(0, entry),
        other => panic!("convert: cannot annotate {other:?}"),
    }
}

fn build(ast: &Ast) -> Q {
    match ast {
        Ast::Var { meta: m, name } => Q::var(name, meta(vec![at(m.pos)]), "nil"),

        Ast::Alias { meta: m, segments } => {
            let last = m.last.unwrap_or(m.pos);
            let atoms = segments.iter().map(|s| Q::Atom(s.clone())).collect();
            Q::node(
                "__aliases__",
                meta(vec![vec![kv("last", at_kw(last))], at(m.pos)]),
                atoms,
            )
        }

        Ast::Integer { meta: m } => {
            Q::literal(meta(vec![token(m), at(m.pos)]), Q::Integer(m.token.clone().unwrap_or_default()))
        }
        Ast::Float { meta: m } => {
            Q::literal(meta(vec![token(m), at(m.pos)]), Q::Float(m.token.clone().unwrap_or_default()))
        }
        Ast::Char { meta: m } => {
            let value = char_value(m.token.as_deref().unwrap_or(""));
            Q::literal(meta(vec![token(m), at(m.pos)]), Q::Integer(value.to_string()))
        }

        Ast::Atom { meta: m } => {
            let tok = m.token.as_deref().unwrap_or("");
            let name = tok.strip_prefix(':').or_else(|| tok.strip_suffix(':')).unwrap_or(tok);
            let mut parts = Vec::new();
            if m.format.is_some() {
                parts.push(keyword_format(m));
            } else if tok.starts_with(':') && matches!(name, "true" | "false" | "nil") {
                parts.push(vec![kv("format", MetaValue::Atom("atom".into()))]);
            }
            parts.push(at(m.pos));
            Q::literal(meta(parts), Q::Atom(name.to_string()))
        }

        Ast::Bool { meta: m, value } => Q::literal(meta(vec![at(m.pos)]), Q::Atom(value.to_string())),
        Ast::Nil { meta: m } => Q::literal(meta(vec![at(m.pos)]), Q::Atom("nil".into())),

        Ast::Str { meta: m, parts } => {
            Q::literal(meta(vec![delimiter(m), indentation(m), at(m.pos)]), Q::Binary(raw_text(parts)))
        }
        Ast::Charlist { meta: m, parts } => {
            Q::literal(meta(vec![delimiter(m), indentation(m), at(m.pos)]), Q::Charlist(raw_text(parts)))
        }
        Ast::QuotedAtom { meta: m, parts } => {
            let name = raw_text(parts);
            Q::literal(meta(vec![delimiter(m), keyword_format(m), at(m.pos)]), Q::Atom(name))
        }

        Ast::Sigil { meta: m, name, parts, modifiers } => {
            let outer = meta(vec![delimiter(m), at(m.pos)]);
            let inner = meta(vec![indentation(m), at(m.pos)]);
            let body = if parts.is_empty() { Vec::new() } else { vec![Q::Binary(raw_text(parts))] };
            let mods = modifiers.chars().map(|c| Q::Integer((c as u32).to_string())).collect();
            Q::node(
                &format!("sigil_{name}"),
                outer,
                vec![Q::node("<<>>", inner, body), Q::List(mods)],
            )
        }

        Ast::List { meta: m, items } => {
            let items = items.iter().map(expr).collect();
            match m.closing {
                Some(c) => Q::literal(meta(vec![closing(Some(c)), at(m.pos)]), Q::List(items)),
                None => Q::List(items),
            }
        }

        Ast::Tuple { meta: m, items } => {
            let mut items: Vec<Q> = items.iter().map(expr).collect();
            let entry = meta(vec![closing(m.closing), at(m.pos)]);
            if items.len() == 2 {
                let second = items.pop().expect("two items");
                let first = items.pop().expect("two items");
                Q::literal(entry, Q::Tuple2(Box::new(first), Box::new(second)))
            } else {
                Q::node("{}", entry, items)
            }
        }

        Ast::Bitstring { meta: m, items } => {
            Q::node("<<>>", meta(vec![closing(m.closing), at(m.pos)]), items.iter().map(expr).collect())
        }

        Ast::Map { meta: m, name, items } => {
            let open = m.open.unwrap_or(m.pos);
            let entries = items.iter().map(expr).collect();
            let map = Q::node("%{}", meta(vec![closing(m.closing), at(open)]), entries);
            match name {
                None => map,
                Some(name) => Q::node("%", meta(vec![at(m.pos)]), vec![expr(name), map]),
            }
        }

        Ast::Pair { key, value, .. } => Q::Tuple2(Box::new(expr(key)), Box::new(expr(value))),

        Ast::Block { meta: m, body } => block(m, body),

        Ast::Call { meta: m, callee, args, do_block } => call(m, callee, args, do_block.as_ref()),

        Ast::Binary { meta: m, op, left, right } => Q::node(
            op,
            meta(vec![newlines(m.newlines), at(m.pos)]),
            vec![expr(left), expr(right)],
        ),

        Ast::Unary { meta: m, op, operand } => Q::node(op, meta(vec![at(m.pos)]), vec![expr(operand)]),

        Ast::Access { meta: m, target, key } => {
            let open = m.open.unwrap_or(m.pos);
            let entry = meta(vec![closing(m.closing), at(open)]);
            let dot = Q::node(".", entry.clone(), vec![Q::Atom("Elixir.Access".into()), Q::Atom("get".into())]);
            Q::node_form(dot, entry, vec![expr(target), Q::List(vec![expr(key)])])
        }

        Ast::Fn { meta: m, clauses } => Q::node(
            "fn",
            meta(vec![closing(m.end), at(m.pos)]),
            clauses.iter().map(clause).collect(),
        ),
    }
}

/// A `(...)` block, or the top-level sequence of a file (which has no closing delimiter).
fn block(m: &AstMeta, body: &Body) -> Q {
    match (m.closing, body) {
        (None, Body::Exprs(exprs)) => Q::node("__block__", Meta(Vec::new()), exprs.iter().map(expr).collect()),
        (Some(c), Body::Exprs(exprs)) => match exprs.len() {
            0 => Q::node("__block__", meta(vec![parens_entry(c, m.pos), at(m.pos)]), Vec::new()),
            1 => {
                let mut q = expr(&exprs[0]);
                prepend(&mut q, parens_entry(c, m.pos).remove(0));
                q
            }
            _ => Q::node("__block__", meta(vec![closing(Some(c)), at(m.pos)]), exprs.iter().map(expr).collect()),
        },
        (Some(c), Body::Clauses(clauses)) => {
            Q::literal(meta(vec![closing(Some(c)), at(m.pos)]), Q::List(clauses.iter().map(clause).collect()))
        }
        (None, Body::Clauses(_)) => panic!("convert: stab clauses without a closing parenthesis"),
    }
}

fn call(m: &AstMeta, callee: &Callee, args: &[Ast], do_block: Option<&DoBlock>) -> Q {
    let mut qargs: Vec<Q> = args.iter().map(expr).collect();
    if let Some(d) = do_block {
        qargs.push(Q::List(do_pairs(d)));
    }
    let (form, id_pos) = match callee {
        Callee::Local(name) => (Q::Atom(name.clone()), m.pos),
        Callee::Remote { target, dot, name } => {
            let dot_node = Q::node(".", meta(vec![at(*dot)]), vec![expr(target), Q::Atom(name_text(name))]);
            (dot_node, name.meta().pos)
        }
        Callee::Anonymous { target, dot } => (Q::node(".", meta(vec![at(*dot)]), vec![expr(target)]), *dot),
        Callee::Expr(inner) => (expr(inner), m.pos),
    };
    let bare_remote = matches!(callee, Callee::Remote { .. }) && args.is_empty() && do_block.is_none();
    let call_meta = match (bare_remote && m.closing.is_none(), do_block) {
        (true, _) => meta(vec![vec![kv("no_parens", MetaValue::Bool(true))], at(id_pos)]),
        (false, Some(d)) => {
            let end = d.meta.end.unwrap_or(d.meta.pos);
            meta(vec![
                vec![kv("do", at_kw(d.meta.pos)), kv("end", at_kw(end))],
                closing(m.closing),
                at(id_pos),
            ])
        }
        (false, None) => meta(vec![closing(m.closing), at(id_pos)]),
    };
    match form {
        Q::Atom(name) => Q::node(&name, call_meta, qargs),
        other => Q::node_form(other, call_meta, qargs),
    }
}

fn name_text(name: &Ast) -> String {
    match name {
        Ast::Var { name, .. } => name.clone(),
        Ast::Str { parts, .. } | Ast::Charlist { parts, .. } => raw_text(parts),
        other => panic!("convert: unexpected remote call name {other:?}"),
    }
}

/// The `do:`/`else:` pairs of a `do ... end` block, as the trailing argument list of the call.
fn do_pairs(d: &DoBlock) -> Vec<Q> {
    d.sections
        .iter()
        .map(|s| {
            let key = Q::literal(meta(vec![at(s.meta.pos)]), Q::Atom(s.keyword.clone()));
            Q::Tuple2(Box::new(key), Box::new(section_body(&s.body, s.meta.pos)))
        })
        .collect()
}

fn section_body(body: &Body, pos: Pos) -> Q {
    match body {
        Body::Exprs(exprs) => match exprs.len() {
            1 => expr(&exprs[0]),
            _ => Q::node("__block__", meta(vec![at(pos)]), exprs.iter().map(expr).collect()),
        },
        Body::Clauses(clauses) => Q::List(clauses.iter().map(clause).collect()),
    }
}

/// A stab clause `args when guard -> body` as `{:->, meta, [args, body]}`.
fn clause(c: &Clause) -> Q {
    let mut args: Vec<Q> = c.args.iter().map(expr).collect();
    if let Some(guard) = &c.guard {
        let when_pos = c.when_pos.unwrap_or(guard.meta().pos);
        args.push(expr(guard));
        args = vec![Q::node("when", meta(vec![at(when_pos)]), args)];
    }
    let body = match c.body.len() {
        0 => Q::literal(meta(vec![at(c.meta.pos)]), Q::Atom("nil".into())),
        1 => expr(&c.body[0]),
        _ => Q::node("__block__", meta(vec![at(c.meta.pos)]), c.body.iter().map(expr).collect()),
    };
    Q::node("->", meta(vec![at(c.meta.pos)]), vec![Q::List(args), body])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::parse;

    fn conv(src: &str) -> Q {
        let (ast, _) = parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"));
        to_quoted(&ast)
    }

    fn m(items: Vec<(&str, MetaValue)>) -> Meta {
        Meta(items.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    fn i(n: i64) -> MetaValue {
        MetaValue::Int(n)
    }

    fn s(x: &str) -> MetaValue {
        MetaValue::Str(x.to_string())
    }

    fn a(x: &str) -> MetaValue {
        MetaValue::Atom(x.to_string())
    }

    fn kw(line: i64, column: i64) -> MetaValue {
        MetaValue::Kw(m(vec![("line", i(line)), ("column", i(column))]))
    }

    fn lit(items: Vec<(&str, MetaValue)>, value: Q) -> Q {
        Q::literal(m(items), value)
    }

    fn node(form: &str, items: Vec<(&str, MetaValue)>, args: Vec<Q>) -> Q {
        Q::node(form, m(items), args)
    }

    fn var(name: &str, line: i64, column: i64) -> Q {
        Q::var(name, m(vec![("line", i(line)), ("column", i(column))]), "nil")
    }

    fn int(tok: &str, line: i64, column: i64) -> Q {
        lit(vec![("token", s(tok)), ("line", i(line)), ("column", i(column))], Q::Integer(tok.to_string()))
    }

    fn t2(first: Q, second: Q) -> Q {
        Q::Tuple2(Box::new(first), Box::new(second))
    }

    fn block_top(exprs: Vec<Q>) -> Q {
        Q::node("__block__", Meta(Vec::new()), exprs)
    }

    // Literals

    #[test]
    fn integer_literal_is_wrapped_with_its_token() {
        assert_eq!(conv("42"), int("42", 1, 1));
    }

    #[test]
    fn float_literal_is_wrapped_with_its_token() {
        assert_eq!(
            conv("1.5"),
            lit(vec![("token", s("1.5")), ("line", i(1)), ("column", i(1))], Q::Float("1.5".into()))
        );
    }

    #[test]
    fn char_literal_carries_codepoint_and_token() {
        assert_eq!(
            conv("?a"),
            lit(vec![("token", s("?a")), ("line", i(1)), ("column", i(1))], Q::Integer("97".into()))
        );
    }

    #[test]
    fn char_escape_literal_decodes_codepoint() {
        assert_eq!(
            conv("?\\n"),
            lit(vec![("token", s("?\\n")), ("line", i(1)), ("column", i(1))], Q::Integer("10".into()))
        );
    }

    #[test]
    fn atom_literal_has_no_token() {
        assert_eq!(conv(":foo"), lit(vec![("line", i(1)), ("column", i(1))], Q::Atom("foo".into())));
    }

    #[test]
    fn colon_true_atom_has_format_atom() {
        assert_eq!(
            conv(":true"),
            lit(vec![("format", a("atom")), ("line", i(1)), ("column", i(1))], Q::Atom("true".into()))
        );
    }

    #[test]
    fn operator_atom_drops_the_colon() {
        assert_eq!(conv(":+"), lit(vec![("line", i(1)), ("column", i(1))], Q::Atom("+".into())));
    }

    #[test]
    fn quoted_atom_has_delimiter() {
        assert_eq!(
            conv(":\"a b\""),
            lit(vec![("delimiter", s("\"")), ("line", i(1)), ("column", i(1))], Q::Atom("a b".into()))
        );
    }

    #[test]
    fn true_literal_is_wrapped_atom() {
        assert_eq!(conv("true"), lit(vec![("line", i(1)), ("column", i(1))], Q::Atom("true".into())));
    }

    #[test]
    fn nil_literal_is_wrapped_atom() {
        assert_eq!(conv("nil"), lit(vec![("line", i(1)), ("column", i(1))], Q::Atom("nil".into())));
    }

    #[test]
    fn double_quoted_string_has_delimiter_and_raw_binary() {
        assert_eq!(
            conv("\"abc\""),
            lit(vec![("delimiter", s("\"")), ("line", i(1)), ("column", i(1))], Q::Binary("abc".into()))
        );
    }

    #[test]
    fn single_quoted_string_is_a_charlist() {
        assert_eq!(
            conv("'abc'"),
            lit(vec![("delimiter", s("'")), ("line", i(1)), ("column", i(1))], Q::Charlist("abc".into()))
        );
    }

    #[test]
    fn sigil_wraps_raw_binary_and_modifier_codepoints() {
        assert_eq!(
            conv("~r/a/i"),
            node(
                "sigil_r",
                vec![("delimiter", s("/")), ("line", i(1)), ("column", i(1))],
                vec![
                    node("<<>>", vec![("line", i(1)), ("column", i(1))], vec![Q::Binary("a".into())]),
                    Q::List(vec![Q::Integer("105".into())]),
                ],
            )
        );
    }

    #[test]
    fn keyword_key_atom_has_format_keyword() {
        assert_eq!(
            conv("[a: 1]"),
            lit(
                vec![("closing", kw(1, 6)), ("line", i(1)), ("column", i(1))],
                Q::List(vec![t2(
                    lit(vec![("format", a("keyword")), ("line", i(1)), ("column", i(2))], Q::Atom("a".into())),
                    int("1", 1, 5),
                )]),
            )
        );
    }

    // Variables and aliases

    #[test]
    fn variable_is_a_node_with_nil_context() {
        assert_eq!(conv("foo"), var("foo", 1, 1));
    }

    #[test]
    fn alias_carries_position_of_last_segment() {
        assert_eq!(
            conv("Foo"),
            node(
                "__aliases__",
                vec![("last", kw(1, 1)), ("line", i(1)), ("column", i(1))],
                vec![Q::Atom("Foo".into())],
            )
        );
    }

    #[test]
    fn dotted_alias_lists_every_segment() {
        assert_eq!(
            conv("Foo.Bar"),
            node(
                "__aliases__",
                vec![("last", kw(1, 5)), ("line", i(1)), ("column", i(1))],
                vec![Q::Atom("Foo".into()), Q::Atom("Bar".into())],
            )
        );
    }

    // Collections

    #[test]
    fn list_is_wrapped_with_closing() {
        assert_eq!(
            conv("[1, 2]"),
            lit(
                vec![("closing", kw(1, 6)), ("line", i(1)), ("column", i(1))],
                Q::List(vec![int("1", 1, 2), int("2", 1, 5)]),
            )
        );
    }

    #[test]
    fn empty_list_is_wrapped() {
        assert_eq!(
            conv("[]"),
            lit(vec![("closing", kw(1, 2)), ("line", i(1)), ("column", i(1))], Q::List(vec![]))
        );
    }

    #[test]
    fn two_tuple_is_wrapped_as_literal() {
        assert_eq!(
            conv("{1, 2}"),
            lit(
                vec![("closing", kw(1, 6)), ("line", i(1)), ("column", i(1))],
                t2(int("1", 1, 2), int("2", 1, 5)),
            )
        );
    }

    #[test]
    fn three_tuple_is_a_braces_node() {
        assert_eq!(
            conv("{1, 2, 3}"),
            node(
                "{}",
                vec![("closing", kw(1, 9)), ("line", i(1)), ("column", i(1))],
                vec![int("1", 1, 2), int("2", 1, 5), int("3", 1, 8)],
            )
        );
    }

    #[test]
    fn bitstring_node_closes_at_double_angle() {
        assert_eq!(
            conv("<<1>>"),
            node(
                "<<>>",
                vec![("closing", kw(1, 4)), ("line", i(1)), ("column", i(1))],
                vec![int("1", 1, 3)],
            )
        );
    }

    #[test]
    fn map_node_takes_brace_position() {
        assert_eq!(
            conv("%{a: 1}"),
            node(
                "%{}",
                vec![("closing", kw(1, 7)), ("line", i(1)), ("column", i(2))],
                vec![t2(
                    lit(vec![("format", a("keyword")), ("line", i(1)), ("column", i(3))], Q::Atom("a".into())),
                    int("1", 1, 6),
                )],
            )
        );
    }

    #[test]
    fn struct_wraps_map_under_percent_node() {
        assert_eq!(
            conv("%Foo{}"),
            node(
                "%",
                vec![("line", i(1)), ("column", i(1))],
                vec![
                    node("__aliases__", vec![("last", kw(1, 2)), ("line", i(1)), ("column", i(2))], vec![Q::Atom("Foo".into())]),
                    node("%{}", vec![("closing", kw(1, 6)), ("line", i(1)), ("column", i(5))], vec![]),
                ],
            )
        );
    }

    // Blocks

    #[test]
    fn parenthesised_expression_adds_parens_to_its_literal() {
        assert_eq!(
            conv("(1)"),
            lit(
                vec![
                    ("parens", MetaValue::Kw(m(vec![("closing", kw(1, 3)), ("line", i(1)), ("column", i(1))]))),
                    ("token", s("1")),
                    ("line", i(1)),
                    ("column", i(2)),
                ],
                Q::Integer("1".into()),
            )
        );
    }

    #[test]
    fn empty_parentheses_is_an_empty_block_with_parens() {
        assert_eq!(
            conv("()"),
            node(
                "__block__",
                vec![
                    ("parens", MetaValue::Kw(m(vec![("closing", kw(1, 2)), ("line", i(1)), ("column", i(1))]))),
                    ("line", i(1)),
                    ("column", i(1)),
                ],
                vec![],
            )
        );
    }

    #[test]
    fn parenthesised_sequence_is_a_block_with_closing() {
        assert_eq!(
            conv("(1; 2)"),
            node(
                "__block__",
                vec![("closing", kw(1, 6)), ("line", i(1)), ("column", i(1))],
                vec![
                    lit(
                        vec![
                            ("end_of_expression", MetaValue::Kw(m(vec![("line", i(1)), ("column", i(3))]))),
                            ("token", s("1")),
                            ("line", i(1)),
                            ("column", i(2)),
                        ],
                        Q::Integer("1".into()),
                    ),
                    int("2", 1, 5),
                ],
            )
        );
    }

    #[test]
    fn semicolon_separated_top_level_expressions_annotate_the_first() {
        let first = Q::var(
            "a",
            m(vec![
                ("end_of_expression", MetaValue::Kw(m(vec![("line", i(1)), ("column", i(2))]))),
                ("line", i(1)),
                ("column", i(1)),
            ]),
            "nil",
        );
        assert_eq!(conv("a; b"), block_top(vec![first, var("b", 1, 4)]));
    }

    #[test]
    fn newline_separated_expressions_record_newline_count() {
        let first = Q::var(
            "a",
            m(vec![
                (
                    "end_of_expression",
                    MetaValue::Kw(m(vec![("newlines", i(1)), ("line", i(1)), ("column", i(2))])),
                ),
                ("line", i(1)),
                ("column", i(1)),
            ]),
            "nil",
        );
        assert_eq!(conv("a\nb"), block_top(vec![first, var("b", 2, 1)]));
    }

    #[test]
    fn empty_file_is_an_empty_block() {
        assert_eq!(conv(""), block_top(vec![]));
    }

    #[test]
    fn comment_only_file_is_an_empty_block() {
        assert_eq!(conv("# hi\n"), block_top(vec![]));
    }

    // Calls

    #[test]
    fn local_call_with_parens_records_closing() {
        assert_eq!(
            conv("foo(1)"),
            node(
                "foo",
                vec![("closing", kw(1, 6)), ("line", i(1)), ("column", i(1))],
                vec![int("1", 1, 5)],
            )
        );
    }

    #[test]
    fn local_call_without_parens_has_no_closing() {
        assert_eq!(
            conv("foo 1"),
            node("foo", vec![("line", i(1)), ("column", i(1))], vec![int("1", 1, 5)])
        );
    }

    #[test]
    fn empty_call_with_parens_has_no_arguments() {
        assert_eq!(
            conv("foo()"),
            node("foo", vec![("closing", kw(1, 5)), ("line", i(1)), ("column", i(1))], vec![])
        );
    }

    #[test]
    fn remote_call_uses_dot_position_and_name_position() {
        let dot = node(
            ".",
            vec![("line", i(1)), ("column", i(4))],
            vec![
                node("__aliases__", vec![("last", kw(1, 1)), ("line", i(1)), ("column", i(1))], vec![Q::Atom("Mod".into())]),
                Q::Atom("fun".into()),
            ],
        );
        assert_eq!(
            conv("Mod.fun(1)"),
            Q::node_form(
                dot,
                m(vec![("closing", kw(1, 10)), ("line", i(1)), ("column", i(5))]),
                vec![int("1", 1, 9)],
            )
        );
    }

    #[test]
    fn remote_name_without_parens_is_no_parens() {
        let dot = node(
            ".",
            vec![("line", i(1)), ("column", i(4))],
            vec![
                node("__aliases__", vec![("last", kw(1, 1)), ("line", i(1)), ("column", i(1))], vec![Q::Atom("Mod".into())]),
                Q::Atom("fun".into()),
            ],
        );
        assert_eq!(
            conv("Mod.fun"),
            Q::node_form(dot, m(vec![("no_parens", MetaValue::Bool(true)), ("line", i(1)), ("column", i(5))]), vec![])
        );
    }

    #[test]
    fn anonymous_call_uses_dot_position() {
        let dot = Q::node(".", m(vec![("line", i(1)), ("column", i(2))]), vec![var("f", 1, 1)]);
        assert_eq!(
            conv("f.(1)"),
            Q::node_form(dot, m(vec![("closing", kw(1, 5)), ("line", i(1)), ("column", i(2))]), vec![int("1", 1, 4)])
        );
    }

    #[test]
    fn keyword_arguments_become_trailing_list_of_pairs() {
        assert_eq!(
            conv("foo a: 1"),
            node(
                "foo",
                vec![("line", i(1)), ("column", i(1))],
                vec![Q::List(vec![t2(
                    lit(vec![("format", a("keyword")), ("line", i(1)), ("column", i(5))], Q::Atom("a".into())),
                    int("1", 1, 8),
                )])],
            )
        );
    }

    #[test]
    fn do_block_with_single_expression_adds_do_and_end() {
        let pairs = Q::List(vec![t2(
            lit(vec![("line", i(1)), ("column", i(5))], Q::Atom("do".into())),
            int("1", 2, 3),
        )]);
        assert_eq!(
            conv("foo do\n  1\nend"),
            node(
                "foo",
                vec![
                    ("do", kw(1, 5)),
                    ("end", kw(3, 1)),
                    ("line", i(1)),
                    ("column", i(1)),
                ],
                vec![pairs],
            )
        );
    }

    #[test]
    fn do_else_block_adds_one_pair_per_section() {
        let pairs = Q::List(vec![
            t2(lit(vec![("line", i(1)), ("column", i(5))], Q::Atom("do".into())), int("1", 2, 3)),
            t2(lit(vec![("line", i(3)), ("column", i(1))], Q::Atom("else".into())), int("2", 4, 3)),
        ]);
        assert_eq!(
            conv("foo do\n  1\nelse\n  2\nend"),
            node(
                "foo",
                vec![("do", kw(1, 5)), ("end", kw(5, 1)), ("line", i(1)), ("column", i(1))],
                vec![pairs],
            )
        );
    }

    #[test]
    fn multi_expression_do_body_is_a_block_at_the_do_keyword() {
        let body = node(
            "__block__",
            vec![("line", i(1)), ("column", i(5))],
            vec![
                Q::var(
                    "a",
                    m(vec![
                        ("end_of_expression", MetaValue::Kw(m(vec![("newlines", i(1)), ("line", i(2)), ("column", i(4))]))),
                        ("line", i(2)),
                        ("column", i(3)),
                    ]),
                    "nil",
                ),
                var("b", 3, 3),
            ],
        );
        assert_eq!(
            conv("foo do\n  a\n  b\nend"),
            node(
                "foo",
                vec![("do", kw(1, 5)), ("end", kw(4, 1)), ("line", i(1)), ("column", i(1))],
                vec![Q::List(vec![t2(
                    lit(vec![("line", i(1)), ("column", i(5))], Q::Atom("do".into())),
                    body,
                )])],
            )
        );
    }

    // Functions

    #[test]
    fn anonymous_function_clause_is_an_arrow_node() {
        assert_eq!(
            conv("fn x -> x end"),
            node(
                "fn",
                vec![("closing", kw(1, 11)), ("line", i(1)), ("column", i(1))],
                vec![node(
                    "->",
                    vec![("line", i(1)), ("column", i(6))],
                    vec![Q::List(vec![var("x", 1, 4)]), var("x", 1, 9)],
                )],
            )
        );
    }

    #[test]
    fn guard_becomes_when_node_around_the_arguments() {
        assert_eq!(
            conv("fn x when y -> x end"),
            node(
                "fn",
                vec![("closing", kw(1, 18)), ("line", i(1)), ("column", i(1))],
                vec![node(
                    "->",
                    vec![("line", i(1)), ("column", i(13))],
                    vec![
                        Q::List(vec![node(
                            "when",
                            vec![("line", i(1)), ("column", i(6))],
                            vec![var("x", 1, 4), var("y", 1, 11)],
                        )]),
                        var("x", 1, 16),
                    ],
                )],
            )
        );
    }

    // Operators

    #[test]
    fn binary_operator_is_a_node_at_the_operator() {
        assert_eq!(
            conv("1 + 2"),
            node("+", vec![("line", i(1)), ("column", i(3))], vec![int("1", 1, 1), int("2", 1, 5)])
        );
    }

    #[test]
    fn newline_after_binary_operator_is_recorded() {
        assert_eq!(
            conv("1 +\n  2"),
            node(
                "+",
                vec![("newlines", i(1)), ("line", i(1)), ("column", i(3))],
                vec![int("1", 1, 1), int("2", 2, 3)],
            )
        );
    }

    #[test]
    fn unary_operator_is_a_node_at_the_operator() {
        assert_eq!(conv("-1"), node("-", vec![("line", i(1)), ("column", i(1))], vec![int("1", 1, 2)]));
    }

    #[test]
    fn bang_operator_applies_to_variable() {
        assert_eq!(conv("!x"), node("!", vec![("line", i(1)), ("column", i(1))], vec![var("x", 1, 2)]));
    }

    #[test]
    fn access_is_dot_access_get_with_closing_at_the_bracket() {
        let entry = m(vec![("closing", kw(1, 4)), ("line", i(1)), ("column", i(2))]);
        let dot = Q::node(".", entry.clone(), vec![Q::Atom("Elixir.Access".into()), Q::Atom("get".into())]);
        assert_eq!(conv("a[1]"), Q::node_form(dot, entry, vec![var("a", 1, 1), Q::List(vec![int("1", 1, 3)])]));
    }

    // Comments

    #[test]
    fn comment_keeps_eol_counts_for_the_formatter() {
        let (_, comments) = parse("# hi\nfoo").unwrap();
        assert_eq!(
            to_comments(&comments),
            vec![Comment {
                line: 1,
                column: 1,
                text: "# hi".into(),
                previous_eol_count: 1,
                next_eol_count: 1,
            }]
        );
    }
}
