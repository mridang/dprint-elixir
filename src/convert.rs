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
//! Every conversion returns `Result`: input the parser accepts but this module does not model
//! (an unsupported construct, a `=>` outside a map) is an `Err`, never a panic.
//!
//! `attach_comments` is `Code.attach_comments/2` from `lib/elixir/lib/code.ex`: it places the
//! comments into `leading_comments`, `trailing_comments` and `closing` metadata, as
//! `format_string!/2` does before handing the quoted form to the formatter.

use crate::ast::{
    Ast, Body, Callee, Clause, Comment, DoBlock, Format, Meta as AstMeta, Pos, StrPart,
};
use crate::quoted::{Args, Meta, MetaValue, Q};

type Kv = Vec<(String, MetaValue)>;
type Res<T> = Result<T, String>;

fn kv(key: &str, value: MetaValue) -> (String, MetaValue) {
    (key.to_string(), value)
}

fn at(p: Pos) -> Kv {
    vec![
        kv("line", MetaValue::Int(p.line as i64)),
        kv("column", MetaValue::Int(p.column as i64)),
    ]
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

/// The text of a quoted literal as `Code.string_to_quoted/2` returns it with `unescape: false`:
/// escapes stay as written, except the escaped delimiter, which is the plain delimiter character.
/// The interpolation-free and interpolated parts of a literal with the escaped delimiter unescaped.
fn unescape_parts(parts: &[StrPart], delimiter: Option<&str>) -> Vec<StrPart> {
    parts
        .iter()
        .map(|part| match part {
            StrPart::Text(text) => StrPart::Text(unescape_delimiter(text, delimiter)),
            other => other.clone(),
        })
        .collect()
}

fn unescape_delimiter(text: &str, delimiter: Option<&str>) -> String {
    // A one-character delimiter is escaped as `\"`, a heredoc delimiter as `\"""`.
    let Some(delimiter) = delimiter.filter(|d| d.len() == 1 || *d == "\"\"\"" || *d == "'''")
    else {
        return text.to_string();
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c != '\\' {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let after = &rest[1..];
        if let Some(tail) = after.strip_prefix(delimiter) {
            out.push_str(delimiter);
            rest = tail;
            continue;
        }
        // Any other escape is kept as written, together with the character it escapes.
        out.push('\\');
        rest = after;
        if let Some(next) = rest.chars().next() {
            out.push(next);
            rest = &rest[next.len_utf8()..];
        }
    }
    out
}

fn delimiter(m: &AstMeta) -> Kv {
    m.delimiter
        .iter()
        .map(|d| kv("delimiter", MetaValue::Str(d.clone())))
        .collect()
}

fn indentation(m: &AstMeta) -> Kv {
    m.indentation
        .map(|i| kv("indentation", MetaValue::Int(i as i64)))
        .into_iter()
        .collect()
}

fn token(m: &AstMeta) -> Kv {
    m.token
        .iter()
        .map(|t| kv("token", MetaValue::Str(t.clone())))
        .collect()
}

fn keyword_format(m: &AstMeta) -> Kv {
    match m.format {
        Some(Format::Keyword) => vec![kv("format", MetaValue::Atom("keyword".into()))],
        None => Vec::new(),
    }
}

/// `[parens: [closing: c, line: open.line, column: open.column]]`, the entry `build_block/3` and
/// `stab_parens_many` add.
fn parens_entry(c: Pos, open: Pos) -> Kv {
    let mut inner = closing(Some(c));
    inner.extend(at(open));
    vec![kv("parens", MetaValue::Kw(Meta(inner)))]
}

/// The text of a literal made of raw text only, or `None` when it holds an interpolation.
fn text_only(parts: &[StrPart]) -> Option<String> {
    parts
        .iter()
        .map(|p| match p {
            StrPart::Text(t) => Some(t.as_str()),
            StrPart::Interpolation { .. } => None,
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
pub fn to_quoted(ast: &Ast) -> Res<Q> {
    expr(ast)
}

/// Parses `src` with the tree-sitter front end and returns the quoted form with its comments, the
/// shape `Code.format_string!/2` hands to the formatter.
pub fn parse_quoted(src: &str) -> Res<(Q, Vec<Comment>)> {
    let (ast, comments) = crate::ast::parse(src)?;
    Ok((to_quoted(&ast)?, to_comments(&comments)))
}

/// Comments in the shape `Code.Formatter` reads: line, column, previous_eol_count,
/// next_eol_count and text. The typed AST already computes the eol counts the way
/// `Code.string_to_quoted_with_comments/2` does, so this is a copy. Placement is `attach_comments`.
pub fn to_comments(comments: &[Comment]) -> Vec<Comment> {
    comments.to_vec()
}

fn exprs_q(items: &[Ast]) -> Res<Vec<Q>> {
    items.iter().map(expr).collect()
}

/// An expression as it appears in a body or argument list. The `assoc` of a map key and the
/// `end_of_expression` annotation go first in the node's metadata, as the parser prepends them.
fn expr(ast: &Ast) -> Res<Q> {
    let mut q = build(ast)?;
    if let Some(pos) = ast.meta().assoc {
        prepend(&mut q, kv("assoc", at_kw(pos)))?;
    }
    if let Some(eoe) = &ast.meta().end_of_expression {
        let mut value = vec![kv("newlines", MetaValue::Int(eoe.newlines as i64))];
        value.extend(at(eoe.pos));
        prepend(
            &mut q,
            kv("end_of_expression", MetaValue::Kw(meta(vec![value]))),
        )?;
    }
    Ok(q)
}

fn prepend(q: &mut Q, entry: (String, MetaValue)) -> Res<()> {
    match q {
        Q::Node { meta, .. } => {
            meta.0.insert(0, entry);
            Ok(())
        }
        other => Err(format!("cannot annotate {other:?} with metadata")),
    }
}

/// `string_parts/1`: text stays a bare binary, and an interpolation becomes `Kernel.to_string/1`
/// wrapped in `::binary` inside strings, or the bare call inside charlists.
fn string_parts(parts: &[StrPart], charlist: bool) -> Res<Vec<Q>> {
    parts
        .iter()
        .map(|p| match p {
            StrPart::Text(t) => Ok(Q::Binary(t.clone())),
            StrPart::Interpolation { begin, end, exprs } => {
                interpolation(*begin, *end, exprs, charlist)
            }
        })
        .collect()
}

fn interpolation(begin: Pos, end: Pos, exprs: &[Ast], charlist: bool) -> Res<Q> {
    let body = match exprs {
        [] => Q::node("__block__", meta(vec![at(begin)]), Vec::new()),
        [one] => expr(one)?,
        many => Q::node("__block__", meta(vec![at(begin)]), exprs_q(many)?),
    };
    let call = Q::node_form(
        Q::node(
            ".",
            meta(vec![at(begin)]),
            vec![Q::Atom("Elixir.Kernel".into()), Q::Atom("to_string".into())],
        ),
        meta(vec![
            vec![kv("from_interpolation", MetaValue::Bool(true))],
            closing(Some(end)),
            at(begin),
        ]),
        vec![body],
    );
    if charlist {
        Ok(call)
    } else {
        Ok(Q::node(
            "::",
            meta(vec![at(begin)]),
            vec![call, Q::var("binary", meta(vec![at(begin)]), "nil")],
        ))
    }
}

/// The metadata and parts of `Ast::Str`, `Ast::Charlist` and `Ast::Sigil` literals that hold an
/// interpolation: the string becomes a `<<>>` node with the delimiter on it.
fn build(ast: &Ast) -> Res<Q> {
    Ok(match ast {
        // The nullary range, as in `(..)`, is a call with no arguments; other operators used as
        // names (`&+/2`) stay variables.
        Ast::Var { meta: m, name } if name == ".." || name == "..." => {
            Q::node(name, meta(vec![at(m.pos)]), Vec::new())
        }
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

        Ast::Integer { meta: m } => Q::literal(
            meta(vec![token(m), at(m.pos)]),
            Q::Integer(m.token.clone().unwrap_or_default()),
        ),
        Ast::Float { meta: m } => Q::literal(
            meta(vec![token(m), at(m.pos)]),
            Q::Float(m.token.clone().unwrap_or_default()),
        ),
        Ast::Char { meta: m } => {
            let value = char_value(m.token.as_deref().unwrap_or(""));
            Q::literal(
                meta(vec![token(m), at(m.pos)]),
                Q::Integer(value.to_string()),
            )
        }

        Ast::Atom { meta: m } => {
            let tok = m.token.as_deref().unwrap_or("");
            let name = tok
                .strip_prefix(':')
                .or_else(|| tok.strip_suffix(':'))
                .unwrap_or(tok);
            let mut parts = Vec::new();
            if m.format.is_some() {
                parts.push(keyword_format(m));
            } else if tok.starts_with(':') && matches!(name, "true" | "false" | "nil") {
                parts.push(vec![kv("format", MetaValue::Atom("atom".into()))]);
            }
            parts.push(at(m.pos));
            Q::literal(meta(parts), Q::Atom(name.to_string()))
        }

        Ast::Bool { meta: m, value } => {
            Q::literal(meta(vec![at(m.pos)]), Q::Atom(value.to_string()))
        }
        Ast::Nil { meta: m } => Q::literal(meta(vec![at(m.pos)]), Q::Atom("nil".into())),

        Ast::Str { meta: m, parts } => {
            let outer = meta(vec![delimiter(m), indentation(m), at(m.pos)]);
            match text_only(parts) {
                Some(text) => Q::literal(
                    outer,
                    Q::Binary(unescape_delimiter(&text, m.delimiter.as_deref())),
                ),
                None => Q::node(
                    "<<>>",
                    outer,
                    string_parts(&unescape_parts(parts, m.delimiter.as_deref()), false)?,
                ),
            }
        }
        Ast::Charlist { meta: m, parts } => {
            let outer = meta(vec![delimiter(m), indentation(m), at(m.pos)]);
            match text_only(parts) {
                Some(text) => Q::literal(
                    outer,
                    Q::Charlist(unescape_delimiter(&text, m.delimiter.as_deref())),
                ),
                None => Q::node_form(
                    Q::node(
                        ".",
                        meta(vec![at(m.pos)]),
                        vec![Q::Atom("Elixir.List".into()), Q::Atom("to_charlist".into())],
                    ),
                    outer,
                    vec![Q::List(string_parts(
                        &unescape_parts(parts, m.delimiter.as_deref()),
                        true,
                    )?)],
                ),
            }
        }
        Ast::QuotedAtom { meta: m, parts } => {
            let outer = meta(vec![delimiter(m), keyword_format(m), at(m.pos)]);
            match text_only(parts) {
                Some(name) => Q::literal(
                    outer,
                    Q::Atom(unescape_delimiter(&name, m.delimiter.as_deref())),
                ),
                None => Q::node_form(
                    Q::node(
                        ".",
                        meta(vec![at(m.pos)]),
                        vec![Q::Atom("erlang".into()), Q::Atom("binary_to_atom".into())],
                    ),
                    outer,
                    vec![
                        Q::node(
                            "<<>>",
                            meta(vec![at(m.pos)]),
                            string_parts(&unescape_parts(parts, m.delimiter.as_deref()), false)?,
                        ),
                        Q::Atom("utf8".into()),
                    ],
                ),
            }
        }

        Ast::Sigil {
            meta: m,
            name,
            parts,
            modifiers,
        } => {
            let outer = meta(vec![delimiter(m), at(m.pos)]);
            let inner = meta(vec![indentation(m), at(m.pos)]);
            // The escaped closing delimiter is the plain character, as in strings and heredocs.
            let closing = match m.delimiter.as_deref() {
                Some("(") => Some(")"),
                Some("[") => Some("]"),
                Some("{") => Some("}"),
                Some("<") => Some(">"),
                other => other,
            };
            let parts = unescape_parts(parts, closing);
            let body = if parts.is_empty() {
                Vec::new()
            } else {
                string_parts(&parts, false)?
            };
            // The modifiers are a charlist, or the empty list when there are none.
            let mods = if modifiers.is_empty() {
                Q::List(Vec::new())
            } else {
                Q::Charlist(modifiers.clone())
            };
            Q::node(
                &format!("sigil_{name}"),
                outer,
                vec![Q::node("<<>>", inner, body), mods],
            )
        }

        Ast::List { meta: m, items } => {
            let items = exprs_q(items)?;
            match m.closing {
                Some(c) => Q::literal(
                    meta(vec![newlines(m.newlines), closing(Some(c)), at(m.pos)]),
                    Q::List(items),
                ),
                None => Q::List(items),
            }
        }

        Ast::Tuple { meta: m, items } => {
            let mut items = exprs_q(items)?;
            let entry = meta(vec![newlines(m.newlines), closing(m.closing), at(m.pos)]);
            match items.len() {
                2 => {
                    let second = items.pop().ok_or("tuple lost an item")?;
                    let first = items.pop().ok_or("tuple lost an item")?;
                    Q::literal(entry, Q::Tuple2(Box::new(first), Box::new(second)))
                }
                _ => Q::node("{}", entry, items),
            }
        }

        Ast::Bitstring { meta: m, items } => Q::node(
            "<<>>",
            meta(vec![newlines(m.newlines), closing(m.closing), at(m.pos)]),
            exprs_q(items)?,
        ),

        Ast::Map {
            meta: m,
            name,
            items,
        } => {
            // `%{` carries the position of the `%`; a struct's `{` carries its own position.
            let open = match name {
                Some(_) => m.open.unwrap_or(m.pos),
                None => m.pos,
            };
            let entries = exprs_q(items)?;
            let map = Q::node(
                "%{}",
                meta(vec![newlines(m.newlines), closing(m.closing), at(open)]),
                entries,
            );
            match name {
                None => map,
                Some(name) => Q::node("%", meta(vec![at(m.pos)]), vec![expr(name)?, map]),
            }
        }
        Ast::Pair { key, value, .. } => Q::Tuple2(Box::new(expr(key)?), Box::new(expr(value)?)),

        Ast::Block { meta: m, body } => block(m, body)?,

        Ast::Call {
            meta: m,
            callee,
            args,
            do_block,
        } => call(m, callee, args, do_block.as_ref())?,

        // `left not in right` is the parser's `not(in(left, right))`.
        Ast::Binary {
            meta: m,
            op,
            left,
            right,
        } if op == "not in" => Q::node(
            "not",
            meta(vec![newlines(m.newlines), at(m.pos)]),
            vec![Q::node(
                "in",
                meta(vec![at(m.last.unwrap_or(m.pos))]),
                vec![expr(left)?, expr(right)?],
            )],
        ),
        // `!left in right` and `not left in right` are the parser's `!(in(left, right))`, the
        // deprecated rearrangement in `build_op/3`.
        Ast::Binary {
            meta: m,
            op,
            left,
            right,
        } if op == "in"
            && matches!(left.as_ref(), Ast::Unary { op: u, .. } if u == "!" || u == "not") =>
        {
            let Ast::Unary {
                meta: um,
                op: uop,
                operand,
            } = left.as_ref()
            else {
                unreachable!("guarded above")
            };
            Q::node(
                uop,
                meta(vec![at(um.pos)]),
                vec![Q::node(
                    "in",
                    meta(vec![newlines(m.newlines), at(m.pos)]),
                    vec![expr(operand)?, expr(right)?],
                )],
            )
        }
        // `first..last//step` is one three-argument `..//` call, whose metadata is the `..`.
        Ast::Binary {
            op, left, right, ..
        } if op == "//" && matches!(left.as_ref(), Ast::Binary { op: r, .. } if r == "..") => {
            let Ast::Binary {
                meta: range,
                left: first,
                right: last,
                ..
            } = left.as_ref()
            else {
                unreachable!("guarded above")
            };
            Q::node(
                "..//",
                meta(vec![newlines(range.newlines), at(range.pos)]),
                vec![expr(first)?, expr(last)?, expr(right)?],
            )
        }
        Ast::Binary {
            meta: m,
            op,
            left,
            right,
        } => Q::node(
            op,
            meta(vec![newlines(m.newlines), at(m.pos)]),
            vec![expr(left)?, expr(right)?],
        ),

        // `&1` is a capture of an argument position: the parser keeps the bare integer, not a literal.
        // `@Foo.Bar` is `(@Foo).Bar`: the attribute binds tighter than the dot.
        Ast::Unary {
            meta: m,
            op,
            operand,
        } if op == "@"
            && matches!(operand.as_ref(), Ast::Alias { segments, .. } if segments.len() > 1) =>
        {
            let Ast::Alias {
                segments,
                meta: alias_meta,
            } = operand.as_ref()
            else {
                unreachable!("guarded above")
            };
            let head = Q::node(
                "@",
                meta(vec![at(m.pos)]),
                vec![Q::node(
                    "__aliases__",
                    meta(vec![
                        vec![kv("last", at_kw(alias_meta.last.unwrap_or(alias_meta.pos)))],
                        at(alias_meta.pos),
                    ]),
                    vec![Q::Atom(segments[0].clone())],
                )],
            );
            let mut args = vec![head];
            args.extend(segments[1..].iter().map(|s| Q::Atom(s.clone())));
            Q::node("__aliases__", meta(vec![at(m.pos)]), args)
        }
        Ast::Unary {
            meta: m,
            op,
            operand,
        } => match (op.as_str(), operand.as_ref()) {
            ("&", Ast::Integer { meta: int }) => Q::node(
                op,
                meta(vec![at(m.pos)]),
                vec![Q::Integer(int.token.clone().unwrap_or_default())],
            ),
            _ => Q::node(op, meta(vec![at(m.pos)]), vec![expr(operand)?]),
        },

        Ast::Access {
            meta: m,
            target,
            key,
        } => {
            let open = m.open.unwrap_or(m.pos);
            let entry = meta(vec![
                vec![kv("from_brackets", MetaValue::Bool(true))],
                newlines(m.newlines),
                closing(m.closing),
                at(open),
            ]);
            let dot = Q::node(
                ".",
                entry.clone(),
                vec![Q::Atom("Elixir.Access".into()), Q::Atom("get".into())],
            );
            Q::node_form(dot, entry, vec![expr(target)?, expr(key)?])
        }

        Ast::Fn { meta: m, clauses } => Q::node(
            "fn",
            meta(vec![newlines(m.newlines), closing(m.end), at(m.pos)]),
            clauses.iter().map(clause).collect::<Res<Vec<_>>>()?,
        ),
    })
}

/// `unquote_splicing(x)` with one argument and no do-block.
fn is_unquote_splicing(ast: &Ast) -> bool {
    matches!(ast, Ast::Call { callee: Callee::Local(name), args, do_block: None, .. } if name == "unquote_splicing" && args.len() == 1)
}

/// A `(...)` block, or the top-level sequence of a file (which has no closing delimiter).
fn block(m: &AstMeta, body: &Body) -> Res<Q> {
    match (m.closing, body) {
        (None, Body::Exprs(exprs)) => Ok(Q::node("__block__", Meta(Vec::new()), exprs_q(exprs)?)),
        (Some(c), Body::Exprs(exprs)) => match exprs.as_slice() {
            [] => Ok(Q::node(
                "__block__",
                meta(vec![parens_entry(c, m.pos), at(m.pos)]),
                Vec::new(),
            )),
            // `(unquote_splicing(x))` stays a block, as the parser builds it.
            [one] if is_unquote_splicing(one) => Ok(Q::node(
                "__block__",
                meta(vec![closing(Some(c)), at(m.pos)]),
                vec![expr(one)?],
            )),
            [one] => {
                let mut q = expr(one)?;
                prepend(&mut q, parens_entry(c, m.pos).remove(0))?;
                Ok(q)
            }
            many => Ok(Q::node(
                "__block__",
                meta(vec![closing(Some(c)), at(m.pos)]),
                exprs_q(many)?,
            )),
        },
        (Some(c), Body::Clauses(clauses)) => Ok(Q::literal(
            meta(vec![closing(Some(c)), at(m.pos)]),
            Q::List(clauses.iter().map(clause).collect::<Res<Vec<_>>>()?),
        )),
        (None, Body::Clauses(_)) => Err("stab clauses without a closing parenthesis".to_string()),
    }
}

/// The expression inside a single pair of parentheses, or the expression itself.
fn unparenthesised(ast: &Ast) -> &Ast {
    match ast {
        Ast::Block {
            body: Body::Exprs(exprs),
            ..
        } if exprs.len() == 1 => unparenthesised(&exprs[0]),
        other => other,
    }
}

/// `expr.Name` without parens is an alias chain, so the parser builds `__aliases__` (the head
/// is the expression, or the segments of an alias). A unary operator written before an alias
/// chain takes the whole chain, as in `&(Foo).Bar` and `&Foo.Bar`, but `@` binds to its
/// operand alone, so `@Foo.Bar` is `(@Foo).Bar`.
fn alias_chain(
    m: &AstMeta,
    callee: &Callee,
    args: &[Ast],
    do_block: Option<&DoBlock>,
) -> Res<Option<Q>> {
    let Callee::Remote { target, dot, name } = callee else {
        return Ok(None);
    };
    let Ast::Alias { segments, .. } = name.as_ref() else {
        return Ok(None);
    };
    if !args.is_empty() || do_block.is_some() || m.closing.is_some() {
        return Ok(None);
    }
    if let Ast::Alias { segments: head, .. } = unparenthesised(target) {
        let atoms = head
            .iter()
            .chain(segments)
            .map(|s| Q::Atom(s.clone()))
            .collect();
        return Ok(Some(Q::node("__aliases__", meta(vec![at(m.pos)]), atoms)));
    }
    if let Ast::Unary {
        meta: op_meta,
        op,
        operand,
    } = target.as_ref()
    {
        if let (
            true,
            Ast::Alias {
                meta: alias_meta,
                segments: head,
            },
        ) = (op != "@", unparenthesised(operand))
        {
            let joined = Ast::Alias {
                meta: AstMeta {
                    last: Some(name.meta().pos),
                    ..alias_meta.clone()
                },
                segments: head.iter().chain(segments).cloned().collect(),
            };
            return Ok(Some(Q::node(
                op,
                meta(vec![at(op_meta.pos)]),
                vec![expr(&joined)?],
            )));
        }
    }
    let atoms = segments.iter().map(|s| Q::Atom(s.clone()));
    let mut args = vec![expr(target)?];
    args.extend(atoms);
    // Elixir places the alias at the dot and records the last segment's position as `last`.
    let last = vec![kv("last", at_kw(name.meta().pos))];
    Ok(Some(Q::node(
        "__aliases__",
        meta(vec![last, at(*dot)]),
        args,
    )))
}

fn call(m: &AstMeta, callee: &Callee, args: &[Ast], do_block: Option<&DoBlock>) -> Res<Q> {
    if let Some(q) = alias_chain(m, callee, args, do_block)? {
        return Ok(q);
    }
    let mut qargs = exprs_q(args)?;
    if let Some(d) = do_block {
        qargs.push(Q::List(do_pairs(d)?));
    }
    let (form, id_pos) = match callee {
        Callee::Local(name) => (Q::Atom(name.clone()), m.pos),
        Callee::Remote { target, dot, name } => {
            let dot_node = Q::node(
                ".",
                meta(vec![at(*dot)]),
                vec![expr(target)?, Q::Atom(name_text(name)?)],
            );
            (dot_node, name.meta().pos)
        }
        Callee::Anonymous { target, dot } => (
            Q::node(".", meta(vec![at(*dot)]), vec![expr(target)?]),
            *dot,
        ),
        Callee::Container { target, dot } => (
            Q::node(
                ".",
                meta(vec![at(*dot)]),
                vec![expr(target)?, Q::Atom("{}".into())],
            ),
            *dot,
        ),
        Callee::Expr(inner) => (expr(inner)?, m.pos),
    };
    let bare_remote =
        matches!(callee, Callee::Remote { .. }) && args.is_empty() && do_block.is_none();
    let quoted_name: Kv = match callee {
        Callee::Remote { name, .. } => match name.as_ref() {
            Ast::Str {
                meta: name_meta, ..
            } => delimiter(name_meta),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let call_meta = match (bare_remote && m.closing.is_none(), do_block) {
        (true, _) => meta(vec![
            vec![kv("no_parens", MetaValue::Bool(true))],
            at(id_pos),
        ]),
        (false, Some(d)) => {
            let end = d.meta.end.unwrap_or(d.meta.pos);
            meta(vec![
                vec![kv("do", at_kw(d.meta.pos)), kv("end", at_kw(end))],
                newlines(m.newlines),
                closing(m.closing),
                quoted_name.clone(),
                at(id_pos),
            ])
        }
        (false, None) => meta(vec![
            newlines(m.newlines),
            closing(m.closing),
            quoted_name.clone(),
            at(id_pos),
        ]),
    };
    Ok(match form {
        Q::Atom(name) => Q::node(&name, call_meta, qargs),
        other => Q::node_form(other, call_meta, qargs),
    })
}

fn name_text(name: &Ast) -> Res<String> {
    match name {
        Ast::Var { name, .. } => Ok(name.clone()),
        Ast::Alias { segments, .. } if segments.len() == 1 => Ok(segments[0].clone()),
        Ast::Str { parts, .. } | Ast::Charlist { parts, .. } => text_only(parts)
            .ok_or_else(|| "interpolated remote call names are not supported".to_string()),
        other => Err(format!("unexpected remote call name {other:?}")),
    }
}

/// The `do:`/`else:` pairs of a `do ... end` block, as the trailing argument list of the call.
fn do_pairs(d: &DoBlock) -> Res<Vec<Q>> {
    d.sections
        .iter()
        .map(|s| {
            let key = Q::literal(meta(vec![at(s.meta.pos)]), Q::Atom(s.keyword.clone()));
            Ok(Q::Tuple2(
                Box::new(key),
                Box::new(section_body(&s.keyword, &s.body, s.meta.pos)?),
            ))
        })
        .collect()
}

fn section_body(keyword: &str, body: &Body, pos: Pos) -> Res<Q> {
    // Only the `do` section's body takes `parens` (at the `do` keyword) and the block's position;
    // other sections (`else`, `after`, ...) build their body without metadata, as the parser does.
    let is_do = keyword == "do";
    match body {
        Body::Exprs(exprs) => match exprs.as_slice() {
            // A sole `unquote_splicing(x)` body is a block, as the parser builds it.
            [one] if is_unquote_splicing(one) => {
                Ok(Q::node("__block__", meta(vec![at(pos)]), vec![expr(one)?]))
            }
            [one] if is_do => {
                let mut q = expr(one)?;
                prepend(&mut q, kv("parens", at_kw(pos)))?;
                Ok(q)
            }
            [one] => expr(one),
            _ if is_do => Ok(Q::node("__block__", meta(vec![at(pos)]), exprs_q(exprs)?)),
            _ => Ok(Q::node("__block__", Meta(Vec::new()), exprs_q(exprs)?)),
        },
        Body::Clauses(clauses) => Ok(Q::List(
            clauses.iter().map(clause).collect::<Res<Vec<_>>>()?,
        )),
    }
}

/// A stab clause `args when guard -> body` as `{:->, meta, [args, body]}`. Parenthesised
/// arguments add `parens` to the arrow's metadata.
fn clause(c: &Clause) -> Res<Q> {
    let mut args = exprs_q(&c.args)?;
    if let Some(guard) = &c.guard {
        let when_pos = c.when_pos.unwrap_or(guard.meta().pos);
        args.push(expr(guard)?);
        args = vec![Q::node(
            "when",
            meta(vec![newlines(c.when_newlines), at(when_pos)]),
            args,
        )];
    }
    let body = match c.body.as_slice() {
        [] => Q::literal(meta(vec![at(c.meta.pos)]), Q::Atom("nil".into())),
        [one] => expr(one)?,
        many => Q::node("__block__", Meta(Vec::new()), exprs_q(many)?),
    };
    let parens = match (c.meta.closing, c.meta.open) {
        (Some(close), Some(open)) => parens_entry(close, open),
        _ => Vec::new(),
    };
    Ok(Q::node(
        "->",
        meta(vec![parens, newlines(c.meta.newlines), at(c.meta.pos)]),
        vec![Q::List(args), body],
    ))
}

/// Associativity of a binary operator, from `Code.Identifier.binary_op/1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Assoc {
    Left,
    Right,
}

fn binary_op(name: &str) -> Option<Assoc> {
    use Assoc::{Left, Right};
    Some(match name {
        "<-" | "\\\\" => Left,
        "when" | "::" | "|" | "=" => Right,
        "||" | "|||" | "or" | "&&" | "&&&" | "and" => Left,
        "==" | "!=" | "=~" | "===" | "!==" => Left,
        "<" | "<=" | ">=" | ">" => Left,
        "|>" | "<<<" | ">>>" | "<~" | "~>" | "<<~" | "~>>" | "<~>" | "<|>" => Left,
        "in" | "^^^" => Left,
        "++" | "--" | ".." | "<>" | "+++" | "---" => Right,
        "+" | "-" | "*" | "/" | "**" | "." => Left,
        _ => return None,
    })
}

type Comments = Vec<Comment>;
/// `{leading, trailing}` comments collected from a subtree.
type Info = (Comments, Comments);

fn no_info() -> Info {
    (Vec::new(), Vec::new())
}

fn merge_info(a: Info, b: Info) -> Info {
    let (mut leading, mut trailing) = a;
    leading.extend(b.0);
    trailing.extend(b.1);
    (leading, trailing)
}

/// `Enum.split_while/2` on the sorted comment list: removes and returns the leading run.
fn split_while(comments: &mut Comments, pred: impl Fn(&Comment) -> bool) -> Comments {
    let n = comments.iter().take_while(|c| pred(c)).count();
    comments.drain(..n).collect()
}

/// `Keyword.put/3`: the key moves to the front of the metadata. Empty lists leave it alone.
fn put_comments(meta: &mut Meta, key: &str, comments: Comments) {
    if comments.is_empty() {
        return;
    }
    meta.delete(key);
    meta.0
        .insert(0, (key.to_string(), MetaValue::Comments(comments)));
}

fn pop_comments(meta: &mut Meta, key: &str) -> Comments {
    let found = match meta.get(key) {
        Some(MetaValue::Comments(c)) => c.clone(),
        _ => Vec::new(),
    };
    meta.delete(key);
    found
}

fn node_meta_comments(q: &Q, key: &str) -> Comments {
    match q {
        Q::Node { meta, .. } => meta.comments(key).cloned().unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// `node_column/1`: the column of a node, or of the target of a remote call.
fn node_column(q: &Q) -> Option<i64> {
    match q {
        Q::Node { form, meta, .. } => {
            if let Q::Node {
                form: dot,
                args: Args::List(parts),
                ..
            } = &**form
            {
                if dot.atom_name() == Some(".") {
                    if let Some(target) = parts.first() {
                        return node_column(target);
                    }
                }
            }
            meta.int("column")
        }
        _ => None,
    }
}

fn is_atom_named(q: &Q, name: &str) -> bool {
    q.atom_name() == Some(name)
}

/// `attach_comments/2` from `lib/elixir/lib/code.ex`: places each comment on the node it leads or
/// trails, as `format_string!/2` does before the formatter reads the quoted form. `comments` must
/// be in source order. With no comments the quoted form is returned unchanged.
pub fn attach_comments(quoted: Q, comments: Vec<Comment>) -> Q {
    if comments.is_empty() {
        return quoted;
    }
    let (quoted, comments, _) = attach_to(quoted, comments, None, false);
    let comments = separate_trailing(&quoted, comments);
    append_comments_block(quoted, comments)
}

fn attach_to(
    q: Q,
    comments: Comments,
    boundary: Option<i64>,
    collect: bool,
) -> (Q, Comments, Info) {
    match q {
        Q::Node { form, meta, args } => attach_node(*form, meta, args, comments, boundary, collect),
        Q::Tuple2(left, right) => {
            let (left, comments, left_info) = attach_to(*left, comments, None, collect);
            let (right, comments, right_info) = attach_to(*right, comments, boundary, collect);
            (
                Q::Tuple2(Box::new(left), Box::new(right)),
                comments,
                merge_info(left_info, right_info),
            )
        }
        Q::List(items) => {
            let (items, comments, info) = attach_list(items, comments, boundary, collect);
            (Q::List(items), comments, info)
        }
        other => (other, comments, no_info()),
    }
}

/// The keyword and line of a do-block section, `{{:__block__, meta, [key]}, body}`.
fn section_key(q: &Q) -> Option<(&str, Option<i64>)> {
    let Q::Tuple2(key, _) = q else { return None };
    let Q::Node {
        form,
        meta,
        args: Args::List(items),
    } = &**key
    else {
        return None;
    };
    if !is_atom_named(form, "__block__") {
        return None;
    }
    match items.as_slice() {
        [Q::Atom(name)] => Some((name.as_str(), meta.int("line"))),
        _ => None,
    }
}

/// A `do` section followed by a later section gives the earlier one the line of the next keyword.
fn section_boundary(cur: &Q, next: &Q) -> Option<i64> {
    let (key, _) = section_key(cur)?;
    if !matches!(key, "do" | "rescue" | "catch" | "else" | "after") {
        return None;
    }
    let (next_key, next_line) = section_key(next)?;
    if matches!(next_key, "rescue" | "catch" | "else" | "after") {
        next_line
    } else {
        None
    }
}

/// `attach_comments_to_quoted/4` over a list. Each item but the last gets no boundary, the last
/// one gets the outer boundary, and a do-section gets the line of the section after it.
fn attach_list(
    items: Vec<Q>,
    comments: Comments,
    boundary: Option<i64>,
    collect: bool,
) -> (Vec<Q>, Comments, Info) {
    let mut out = Vec::with_capacity(items.len());
    let mut info = no_info();
    let mut comments = comments;
    let mut iter = items.into_iter().peekable();
    while let Some(cur) = iter.next() {
        let own_boundary = match iter.peek() {
            Some(next) => section_boundary(&cur, next),
            None => boundary,
        };
        let (cur, rest, cur_info) = attach_to(cur, comments, own_boundary, collect);
        comments = rest;
        info = merge_info(info, cur_info);
        out.push(cur);
    }
    (out, comments, info)
}

fn attach_node(
    form: Q,
    meta: Meta,
    args: Args,
    comments: Comments,
    boundary: Option<i64>,
    collect: bool,
) -> (Q, Comments, Info) {
    let mut meta = meta;
    let comments = maybe_attach_leading(&form, &mut meta, &args, comments);
    let (form, comments, form_info) = attach_to(form, comments, None, collect);
    let (child_boundary, node_boundary) = comments_boundaries(&form, &meta, boundary);
    let collect_children = collect || interpolated(&form, &meta);
    let (args, comments, args_info) = match args {
        Args::List(items) => {
            let (items, comments, info) =
                attach_list(items, comments, child_boundary, collect_children);
            (Args::List(items), comments, info)
        }
        Args::Context(context) => (Args::Context(context), comments, no_info()),
    };
    let comments = attach_closing_leading(&form, &mut meta, comments);
    let (nested_leading, nested_trailing) = merge_info(form_info, args_info);
    put_comments(&mut meta, "leading_comments", nested_leading);
    put_comments(&mut meta, "trailing_comments", nested_trailing);
    let (meta, mut args) = promote_binary_left_leading(&form, meta, args);
    promote_nested_binary_leading(&form, &mut args);
    let (meta, args, comments) = attach_trailing(&form, meta, args, comments, node_boundary);
    collect_node(
        Q::Node {
            form: Box::new(form),
            meta,
            args,
        },
        comments,
        collect,
    )
}

/// `maybe_attach_leading_comments/2`: a node takes the comments above its line, except a stab
/// clause with arguments and a binary operator, which take theirs from their operands.
fn maybe_attach_leading(form: &Q, meta: &mut Meta, args: &Args, comments: Comments) -> Comments {
    if is_atom_named(form, "->") {
        if let Args::List(items) = args {
            if let [Q::List(first), _] = items.as_slice() {
                if !first.is_empty() {
                    return comments;
                }
            }
        }
    }
    if let (Some(name), Args::List(items)) = (form.atom_name(), args) {
        if items.len() == 2 && binary_op(name).is_some() {
            return comments;
        }
    }
    attach_leading(form, meta, args, comments)
}

/// `attach_leading_comments/2`: the comments whose line is at or above the node's line.
fn attach_leading(form: &Q, meta: &mut Meta, args: &Args, comments: Comments) -> Comments {
    if is_atom_named(form, "__block__") && matches!(args, Args::List(items) if items.is_empty()) {
        return comments;
    }
    let Some(line) = meta.int("line") else {
        return comments;
    };
    let mut comments = comments;
    let leading = split_while(&mut comments, |c| (c.line as i64) <= line);
    put_comments(meta, "leading_comments", leading);
    comments
}

fn comments_boundaries(form: &Q, meta: &Meta, boundary: Option<i64>) -> (Option<i64>, Option<i64>) {
    if is_atom_named(form, ".") || is_atom_named(form, "->") {
        return (boundary, boundary);
    }
    match comments_end_line(meta, &["end", "closing"]) {
        None => (None, boundary),
        Some(line) => (Some(boundary.map_or(line, |b| b.min(line))), boundary),
    }
}

/// The largest `line` of the keyword lists stored under `keys`.
fn comments_end_line(meta: &Meta, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .filter_map(|key| match meta.get(key) {
            Some(MetaValue::Kw(inner)) => inner.int("line"),
            _ => None,
        })
        .max()
}

/// Strings, charlists, quoted atoms and sigils with an interpolation hand the comments of the
/// interpolation up to the literal.
fn interpolated(form: &Q, meta: &Meta) -> bool {
    if meta.get("delimiter").is_none() {
        return false;
    }
    match form {
        Q::Atom(name) => name == "<<>>" || name.starts_with("sigil_"),
        Q::Node {
            form: dot,
            args: Args::List(parts),
            ..
        } => {
            dot.atom_name() == Some(".")
                && matches!(
                    parts.as_slice(),
                    [Q::Atom(module), Q::Atom(func)]
                        if (module == "Elixir.List" && func == "to_charlist")
                            || (module == "erlang" && func == "binary_to_atom")
                )
        }
        _ => false,
    }
}

/// `attach_closing_leading_comments/3`: comments above the closing delimiter go to `closing`.
fn attach_closing_leading(form: &Q, meta: &mut Meta, comments: Comments) -> Comments {
    if is_atom_named(form, ".") {
        return comments;
    }
    let Some(line) = comments_end_line(meta, &["closing"]) else {
        return comments;
    };
    let mut comments = comments;
    let leading = split_while(&mut comments, |c| (c.line as i64) < line);
    if let Some(MetaValue::Kw(mut inner)) = meta.get("closing").cloned() {
        put_comments(&mut inner, "leading_comments", leading);
        meta.put("closing", MetaValue::Kw(inner));
    }
    comments
}

fn attach_trailing(
    form: &Q,
    meta: Meta,
    args: Args,
    comments: Comments,
    boundary: Option<i64>,
) -> (Meta, Args, Comments) {
    let Some(line) = boundary else {
        return (meta, args, comments);
    };
    let mut comments = comments;
    let mut meta = meta;
    let attached = split_while(&mut comments, |c| (c.line as i64) < line);
    let empty_block =
        is_atom_named(form, "__block__") && matches!(&args, Args::List(items) if items.is_empty());
    let key = if empty_block {
        "leading_comments"
    } else {
        "trailing_comments"
    };
    put_comments(&mut meta, key, attached);
    (meta, args, comments)
}

/// `collect_node_comments/3`: with `collect`, a node inside an interpolation hands its comments
/// up; inline trailing comments (no newline before them) join the leading ones.
fn collect_node(node: Q, comments: Comments, collect: bool) -> (Q, Comments, Info) {
    let Q::Node {
        form,
        mut meta,
        args,
    } = node
    else {
        return (node, comments, no_info());
    };
    if !collect {
        return (Q::Node { form, meta, args }, comments, no_info());
    }
    let mut leading = pop_comments(&mut meta, "leading_comments");
    let trailing = pop_comments(&mut meta, "trailing_comments");
    let (inline, trailing): (Comments, Comments) = trailing
        .into_iter()
        .partition(|c| c.previous_eol_count == 0);
    leading.extend(inline);
    (Q::Node { form, meta, args }, comments, (leading, trailing))
}

/// `promote_binary_left_leading_comments/3`: comments above the left operand of a binary operator
/// move to the operator when they are preceded by a blank line, or, for left-associative
/// operators, sit on the operand's line-start column or further left.
fn promote_binary_left_leading(form: &Q, meta: Meta, args: Args) -> (Meta, Args) {
    let promoted = match (form.atom_name(), &args) {
        (Some(name), Args::List(items)) => match (binary_op(name), items.as_slice()) {
            (Some(assoc), [left, _]) => {
                let comments = node_meta_comments(left, "leading_comments");
                match comments.first() {
                    Some(first) => {
                        let column = node_column(left);
                        let promote = first.previous_eol_count > 1
                            || (assoc == Assoc::Left
                                && first.previous_eol_count == 1
                                && column.is_some_and(|col| (first.column as i64) <= col));
                        promote.then_some(comments)
                    }
                    None => None,
                }
            }
            _ => None,
        },
        _ => None,
    };
    let Some(comments) = promoted else {
        return (meta, args);
    };
    let mut meta = meta;
    let mut args = args;
    if let Args::List(items) = &mut args {
        if let Some(Q::Node {
            meta: left_meta, ..
        }) = items.first_mut()
        {
            left_meta.delete("leading_comments");
        }
    }
    put_comments(&mut meta, "leading_comments", comments);
    (meta, args)
}

/// `promote_nested_binary_leading_comments/2`: for `a op1 (b op2 c)`, comments above `b` that are at
/// or left of `b`'s column (or not preceded by a blank line) move onto the nested operator.
fn promote_nested_binary_leading(form: &Q, args: &mut Args) {
    let Some(name) = form.atom_name() else { return };
    let Args::List(items) = args else { return };
    let [_, right] = items.as_mut_slice() else {
        return;
    };
    let Q::Node {
        form: nested_form,
        meta: nested_meta,
        args: Args::List(nested_items),
    } = right
    else {
        return;
    };
    let Some(nested_name) = nested_form.atom_name() else {
        return;
    };
    if nested_name == name || binary_op(name).is_none() || binary_op(nested_name).is_none() {
        return;
    }
    let [nested_left, _] = nested_items.as_mut_slice() else {
        return;
    };
    let column = node_column(nested_left);
    let comments = node_meta_comments(nested_left, "leading_comments");
    if comments.is_empty() {
        return;
    }
    let (moved, kept): (Comments, Comments) = comments.into_iter().partition(|c| {
        c.previous_eol_count != 0 && column.is_none_or(|col| (c.column as i64) <= col)
    });
    if moved.is_empty() {
        return;
    }
    if let Q::Node { meta, .. } = nested_left {
        meta.delete("leading_comments");
        put_comments(meta, "leading_comments", kept);
    }
    put_comments(nested_meta, "leading_comments", moved);
}

/// `separate_trailing_comments/2`: the first comment after a node without parentheses, or after a
/// block whose last expression has none, starts a new paragraph.
fn separate_trailing(quoted: &Q, comments: Comments) -> Comments {
    let mut comments = comments;
    if let Some(first) = comments.first_mut() {
        if is_trailing_separator(quoted) && first.previous_eol_count > 0 {
            first.previous_eol_count = first.previous_eol_count.max(2);
        }
    }
    comments
}

fn is_trailing_separator(q: &Q) -> bool {
    match q {
        Q::Node {
            form,
            args: Args::List(items),
            ..
        } if is_atom_named(form, "__block__") => items.last().is_some_and(is_trailing_separator),
        Q::Node {
            meta,
            args: Args::List(_),
            ..
        } => meta.get("closing").is_none(),
        _ => false,
    }
}

/// `append_comments_block/2`: comments after the last expression become trailing comments of the
/// file's node, or of a `__block__` wrapping a bare literal.
fn append_comments_block(quoted: Q, comments: Comments) -> Q {
    if comments.is_empty() {
        return quoted;
    }
    match quoted {
        Q::Node {
            form,
            mut meta,
            args,
        } => {
            match meta.get("trailing_comments").cloned() {
                Some(MetaValue::Comments(mut existing)) => {
                    existing.extend(comments);
                    meta.put("trailing_comments", MetaValue::Comments(existing));
                }
                _ => meta.0.push((
                    "trailing_comments".to_string(),
                    MetaValue::Comments(comments),
                )),
            }
            Q::Node { form, meta, args }
        }
        other => Q::node(
            "__block__",
            Meta(vec![(
                "trailing_comments".to_string(),
                MetaValue::Comments(comments),
            )]),
            vec![other],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::parse;

    fn conv(src: &str) -> Q {
        let (ast, _) = parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"));
        to_quoted(&ast).unwrap_or_else(|e| panic!("{src:?}: {e}"))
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
        Q::var(
            name,
            m(vec![("line", i(line)), ("column", i(column))]),
            "nil",
        )
    }

    fn int(tok: &str, line: i64, column: i64) -> Q {
        lit(
            vec![("token", s(tok)), ("line", i(line)), ("column", i(column))],
            Q::Integer(tok.to_string()),
        )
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
            lit(
                vec![("token", s("1.5")), ("line", i(1)), ("column", i(1))],
                Q::Float("1.5".into())
            )
        );
    }

    #[test]
    fn char_literal_carries_codepoint_and_token() {
        assert_eq!(
            conv("?a"),
            lit(
                vec![("token", s("?a")), ("line", i(1)), ("column", i(1))],
                Q::Integer("97".into())
            )
        );
    }

    #[test]
    fn attribute_binds_tighter_than_the_dot_in_alias_chains() {
        let Q::Node {
            form,
            args: Args::List(parts),
            ..
        } = conv("@Foo.Baz")
        else {
            panic!("not an alias chain")
        };
        assert_eq!(form.atom_name(), Some("__aliases__"));
        let [Q::Node { form: attr, .. }, Q::Atom(last)] = parts.as_slice() else {
            panic!("unexpected parts")
        };
        assert_eq!(attr.atom_name(), Some("@"));
        assert_eq!(last, "Baz");
    }

    #[test]
    fn unary_operator_takes_the_whole_alias_chain_after_parenthesised_head() {
        let Q::Node {
            form,
            args: Args::List(parts),
            ..
        } = conv("&(Foo).Bar")
        else {
            panic!("not a call")
        };
        assert_eq!(form.atom_name(), Some("&"));
        let [Q::Node {
            form: chain,
            args: Args::List(atoms),
            ..
        }] = parts.as_slice()
        else {
            panic!("no alias")
        };
        assert_eq!(chain.atom_name(), Some("__aliases__"));
        assert_eq!(atoms, &vec![Q::Atom("Foo".into()), Q::Atom("Bar".into())]);
    }

    #[test]
    fn escaped_delimiter_is_unescaped_and_other_escapes_stay() {
        assert_eq!(
            unescape_delimiter("a\\\"b\\n\\\\", Some("\"")),
            "a\"b\\n\\\\"
        );
        assert_eq!(unescape_delimiter("\\'x", Some("'")), "'x");
        assert_eq!(unescape_delimiter("\\\"", None), "\\\"");
        assert_eq!(
            unescape_delimiter("bar \\\"\"\"\n", Some("\"\"\"")),
            "bar \"\"\"\n"
        );
        assert_eq!(
            unescape_delimiter("\\\\\"\"\"", Some("\"\"\"")),
            "\\\\\"\"\""
        );
    }

    #[test]
    fn unary_operand_of_in_is_rearranged_outside_the_in() {
        assert_eq!(
            crate::format::format_string("!!foo in bar\n", 98).unwrap(),
            "!((!foo) in bar)"
        );
        assert_eq!(
            crate::format::format_string("(!foo) in bar\n", 98).unwrap(),
            "(!foo) in bar"
        );
    }

    #[test]
    fn quoted_keyword_keys_keep_their_escapes() {
        assert_eq!(
            crate::format::format_string("x = [\"a\\\\b\": 1]\n", 98).unwrap(),
            "x = [\"a\\\\b\": 1]"
        );
        assert_eq!(
            crate::format::format_string("x = [\"\\xFF\": 1]\n", 98).unwrap(),
            "x = [\"\\xFF\": 1]"
        );
    }

    #[test]
    fn sole_unquote_splicing_in_a_do_block_keeps_its_parens() {
        assert_eq!(
            crate::format::format_string("quote do\n  unquote_splicing(checks)\nend\n", 98)
                .unwrap(),
            "quote do\n  (unquote_splicing(checks))\nend"
        );
        assert_eq!(
            crate::format::format_string("quote do\n  a\n  unquote_splicing(checks)\nend\n", 98)
                .unwrap(),
            "quote do\n  a\n  unquote_splicing(checks)\nend"
        );
    }

    #[test]
    fn escaped_heredoc_delimiter_in_a_sigil_is_written_back_escaped() {
        assert_eq!(
            crate::format::format_string("x = ~S\"\"\"\na\\\"\"\"\n\"\"\"\n", 98).unwrap(),
            "x = ~S\"\"\"\na\\\"\"\"\n\"\"\""
        );
    }

    #[test]
    fn escaped_quote_in_a_quoted_atom_is_unescaped() {
        let Q::Node {
            args: Args::List(args),
            ..
        } = conv(":\"a\\\"b\"")
        else {
            panic!("not a literal")
        };
        assert_eq!(args, vec![Q::Atom("a\"b".into())]);
    }

    #[test]
    fn sigil_modifiers_are_a_charlist_or_an_empty_list() {
        let Q::Node {
            form,
            args: Args::List(args),
            ..
        } = conv("~w(a)s")
        else {
            panic!("not a sigil")
        };
        assert_eq!(form.atom_name(), Some("sigil_w"));
        assert_eq!(args[1], Q::Charlist("s".into()));
        let Q::Node {
            args: Args::List(args),
            ..
        } = conv("~w(a)")
        else {
            panic!("not a sigil")
        };
        assert_eq!(args[1], Q::List(Vec::new()));
    }

    #[test]
    fn dotted_alias_after_an_expression_joins_every_segment() {
        let Q::Node {
            form,
            args: Args::List(parts),
            ..
        } = conv("x.Foo.Bar")
        else {
            panic!("not an alias chain")
        };
        assert_eq!(form.atom_name(), Some("__aliases__"));
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[1..], [Q::Atom("Foo".into()), Q::Atom("Bar".into())]);
    }

    #[test]
    fn escaped_delimiter_is_unescaped_in_interpolated_strings() {
        let Q::Node {
            args: Args::List(parts),
            ..
        } = conv("\"a \\\"b\\\" #{c}\"")
        else {
            panic!("not a binary")
        };
        assert_eq!(parts[0], Q::Binary("a \"b\" ".into()));
    }

    #[test]
    fn not_in_is_not_wrapping_in() {
        let Q::Node {
            form,
            args: Args::List(args),
            ..
        } = conv("a not in b")
        else {
            panic!("not a call")
        };
        assert_eq!(form.atom_name(), Some("not"));
        let [Q::Node {
            form: inner,
            args: Args::List(inner_args),
            ..
        }] = args.as_slice()
        else {
            panic!("no inner call")
        };
        assert_eq!(inner.atom_name(), Some("in"));
        assert_eq!(inner_args.len(), 2);
    }

    #[test]
    fn parenthesised_nullary_range_is_a_call_without_arguments() {
        assert_eq!(
            conv("(..)"),
            Q::node(
                "..",
                meta(vec![
                    parens_entry(Pos { line: 1, column: 4 }, Pos { line: 1, column: 1 }),
                    at(Pos { line: 1, column: 2 })
                ]),
                Vec::new(),
            )
        );
    }

    #[test]
    fn char_escape_literal_decodes_codepoint() {
        assert_eq!(
            conv("?\\n"),
            lit(
                vec![("token", s("?\\n")), ("line", i(1)), ("column", i(1))],
                Q::Integer("10".into())
            )
        );
    }

    #[test]
    fn atom_literal_has_no_token() {
        assert_eq!(
            conv(":foo"),
            lit(
                vec![("line", i(1)), ("column", i(1))],
                Q::Atom("foo".into())
            )
        );
    }

    #[test]
    fn colon_true_atom_has_format_atom() {
        assert_eq!(
            conv(":true"),
            lit(
                vec![("format", a("atom")), ("line", i(1)), ("column", i(1))],
                Q::Atom("true".into())
            )
        );
    }

    #[test]
    fn operator_atom_drops_the_colon() {
        assert_eq!(
            conv(":+"),
            lit(vec![("line", i(1)), ("column", i(1))], Q::Atom("+".into()))
        );
    }

    #[test]
    fn quoted_atom_has_delimiter() {
        assert_eq!(
            conv(":\"a b\""),
            lit(
                vec![("delimiter", s("\"")), ("line", i(1)), ("column", i(1))],
                Q::Atom("a b".into())
            )
        );
    }

    #[test]
    fn true_literal_is_wrapped_atom() {
        assert_eq!(
            conv("true"),
            lit(
                vec![("line", i(1)), ("column", i(1))],
                Q::Atom("true".into())
            )
        );
    }

    #[test]
    fn nil_literal_is_wrapped_atom() {
        assert_eq!(
            conv("nil"),
            lit(
                vec![("line", i(1)), ("column", i(1))],
                Q::Atom("nil".into())
            )
        );
    }

    #[test]
    fn double_quoted_string_has_delimiter_and_raw_binary() {
        assert_eq!(
            conv("\"abc\""),
            lit(
                vec![("delimiter", s("\"")), ("line", i(1)), ("column", i(1))],
                Q::Binary("abc".into())
            )
        );
    }

    #[test]
    fn single_quoted_string_is_a_charlist() {
        assert_eq!(
            conv("'abc'"),
            lit(
                vec![("delimiter", s("'")), ("line", i(1)), ("column", i(1))],
                Q::Charlist("abc".into())
            )
        );
    }

    #[test]
    fn sigil_wraps_raw_binary_and_modifiers_as_charlist() {
        assert_eq!(
            conv("~r/a/i"),
            node(
                "sigil_r",
                vec![("delimiter", s("/")), ("line", i(1)), ("column", i(1))],
                vec![
                    node(
                        "<<>>",
                        vec![("line", i(1)), ("column", i(1))],
                        vec![Q::Binary("a".into())]
                    ),
                    Q::Charlist("i".into()),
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
                    lit(
                        vec![("format", a("keyword")), ("line", i(1)), ("column", i(2))],
                        Q::Atom("a".into())
                    ),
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
            lit(
                vec![("closing", kw(1, 2)), ("line", i(1)), ("column", i(1))],
                Q::List(vec![])
            )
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
    fn map_node_takes_percent_position() {
        assert_eq!(
            conv("%{a: 1}"),
            node(
                "%{}",
                vec![("closing", kw(1, 7)), ("line", i(1)), ("column", i(1))],
                vec![t2(
                    lit(
                        vec![("format", a("keyword")), ("line", i(1)), ("column", i(3))],
                        Q::Atom("a".into())
                    ),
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
                    node(
                        "__aliases__",
                        vec![("last", kw(1, 2)), ("line", i(1)), ("column", i(2))],
                        vec![Q::Atom("Foo".into())]
                    ),
                    node(
                        "%{}",
                        vec![("closing", kw(1, 6)), ("line", i(1)), ("column", i(5))],
                        vec![]
                    ),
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
                    (
                        "parens",
                        MetaValue::Kw(m(vec![
                            ("closing", kw(1, 3)),
                            ("line", i(1)),
                            ("column", i(1))
                        ]))
                    ),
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
                    (
                        "parens",
                        MetaValue::Kw(m(vec![
                            ("closing", kw(1, 2)),
                            ("line", i(1)),
                            ("column", i(1))
                        ]))
                    ),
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
                            (
                                "end_of_expression",
                                MetaValue::Kw(m(vec![
                                    ("newlines", i(0)),
                                    ("line", i(1)),
                                    ("column", i(3))
                                ]))
                            ),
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
                (
                    "end_of_expression",
                    MetaValue::Kw(m(vec![
                        ("newlines", i(0)),
                        ("line", i(1)),
                        ("column", i(2)),
                    ])),
                ),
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
                    MetaValue::Kw(m(vec![
                        ("newlines", i(1)),
                        ("line", i(1)),
                        ("column", i(2)),
                    ])),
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
            node(
                "foo",
                vec![("line", i(1)), ("column", i(1))],
                vec![int("1", 1, 5)]
            )
        );
    }

    #[test]
    fn empty_call_with_parens_has_no_arguments() {
        assert_eq!(
            conv("foo()"),
            node(
                "foo",
                vec![("closing", kw(1, 5)), ("line", i(1)), ("column", i(1))],
                vec![]
            )
        );
    }

    #[test]
    fn remote_call_uses_dot_position_and_name_position() {
        let dot = node(
            ".",
            vec![("line", i(1)), ("column", i(4))],
            vec![
                node(
                    "__aliases__",
                    vec![("last", kw(1, 1)), ("line", i(1)), ("column", i(1))],
                    vec![Q::Atom("Mod".into())],
                ),
                Q::Atom("fun".into()),
            ],
        );
        assert_eq!(
            conv("Mod.fun(1)"),
            Q::node_form(
                dot,
                m(vec![
                    ("closing", kw(1, 10)),
                    ("line", i(1)),
                    ("column", i(5))
                ]),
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
                node(
                    "__aliases__",
                    vec![("last", kw(1, 1)), ("line", i(1)), ("column", i(1))],
                    vec![Q::Atom("Mod".into())],
                ),
                Q::Atom("fun".into()),
            ],
        );
        assert_eq!(
            conv("Mod.fun"),
            Q::node_form(
                dot,
                m(vec![
                    ("no_parens", MetaValue::Bool(true)),
                    ("line", i(1)),
                    ("column", i(5))
                ]),
                vec![]
            )
        );
    }

    #[test]
    fn anonymous_call_uses_dot_position() {
        let dot = Q::node(
            ".",
            m(vec![("line", i(1)), ("column", i(2))]),
            vec![var("f", 1, 1)],
        );
        assert_eq!(
            conv("f.(1)"),
            Q::node_form(
                dot,
                m(vec![
                    ("closing", kw(1, 5)),
                    ("line", i(1)),
                    ("column", i(2))
                ]),
                vec![int("1", 1, 4)]
            )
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
                    lit(
                        vec![("format", a("keyword")), ("line", i(1)), ("column", i(5))],
                        Q::Atom("a".into())
                    ),
                    int("1", 1, 8),
                )])],
            )
        );
    }

    #[test]
    fn do_block_with_single_expression_adds_do_and_end() {
        let body = lit(
            vec![
                ("parens", kw(1, 5)),
                (
                    "end_of_expression",
                    MetaValue::Kw(m(vec![
                        ("newlines", i(1)),
                        ("line", i(2)),
                        ("column", i(4)),
                    ])),
                ),
                ("token", s("1")),
                ("line", i(2)),
                ("column", i(3)),
            ],
            Q::Integer("1".into()),
        );
        let pairs = Q::List(vec![t2(
            lit(vec![("line", i(1)), ("column", i(5))], Q::Atom("do".into())),
            body,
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
        let do_body = lit(
            vec![
                ("parens", kw(1, 5)),
                (
                    "end_of_expression",
                    MetaValue::Kw(m(vec![
                        ("newlines", i(1)),
                        ("line", i(2)),
                        ("column", i(4)),
                    ])),
                ),
                ("token", s("1")),
                ("line", i(2)),
                ("column", i(3)),
            ],
            Q::Integer("1".into()),
        );
        let else_body = lit(
            vec![
                (
                    "end_of_expression",
                    MetaValue::Kw(m(vec![
                        ("newlines", i(1)),
                        ("line", i(4)),
                        ("column", i(4)),
                    ])),
                ),
                ("token", s("2")),
                ("line", i(4)),
                ("column", i(3)),
            ],
            Q::Integer("2".into()),
        );
        let pairs = Q::List(vec![
            t2(
                lit(vec![("line", i(1)), ("column", i(5))], Q::Atom("do".into())),
                do_body,
            ),
            t2(
                lit(
                    vec![("line", i(3)), ("column", i(1))],
                    Q::Atom("else".into()),
                ),
                else_body,
            ),
        ]);
        assert_eq!(
            conv("foo do\n  1\nelse\n  2\nend"),
            node(
                "foo",
                vec![
                    ("do", kw(1, 5)),
                    ("end", kw(5, 1)),
                    ("line", i(1)),
                    ("column", i(1))
                ],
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
                        (
                            "end_of_expression",
                            MetaValue::Kw(m(vec![
                                ("newlines", i(1)),
                                ("line", i(2)),
                                ("column", i(4)),
                            ])),
                        ),
                        ("line", i(2)),
                        ("column", i(3)),
                    ]),
                    "nil",
                ),
                Q::var(
                    "b",
                    m(vec![
                        (
                            "end_of_expression",
                            MetaValue::Kw(m(vec![
                                ("newlines", i(1)),
                                ("line", i(3)),
                                ("column", i(4)),
                            ])),
                        ),
                        ("line", i(3)),
                        ("column", i(3)),
                    ]),
                    "nil",
                ),
            ],
        );
        assert_eq!(
            conv("foo do\n  a\n  b\nend"),
            node(
                "foo",
                vec![
                    ("do", kw(1, 5)),
                    ("end", kw(4, 1)),
                    ("line", i(1)),
                    ("column", i(1))
                ],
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
            node(
                "+",
                vec![("line", i(1)), ("column", i(3))],
                vec![int("1", 1, 1), int("2", 1, 5)]
            )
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
        assert_eq!(
            conv("-1"),
            node(
                "-",
                vec![("line", i(1)), ("column", i(1))],
                vec![int("1", 1, 2)]
            )
        );
    }

    #[test]
    fn bang_operator_applies_to_variable() {
        assert_eq!(
            conv("!x"),
            node(
                "!",
                vec![("line", i(1)), ("column", i(1))],
                vec![var("x", 1, 2)]
            )
        );
    }

    #[test]
    fn access_is_dot_access_get_with_closing_at_the_bracket() {
        let entry = m(vec![
            ("from_brackets", MetaValue::Bool(true)),
            ("closing", kw(1, 4)),
            ("line", i(1)),
            ("column", i(2)),
        ]);
        let dot = Q::node(
            ".",
            entry.clone(),
            vec![Q::Atom("Elixir.Access".into()), Q::Atom("get".into())],
        );
        assert_eq!(
            conv("a[1]"),
            Q::node_form(dot, entry, vec![var("a", 1, 1), int("1", 1, 3)])
        );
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

    // Interpolation

    fn to_string_call(line: i64, column: i64, end_col: i64, body: Q) -> Q {
        Q::node_form(
            Q::node(
                ".",
                m(vec![("line", i(line)), ("column", i(column))]),
                vec![a_atom("Elixir.Kernel"), a_atom("to_string")],
            ),
            m(vec![
                ("from_interpolation", MetaValue::Bool(true)),
                ("closing", kw(line, end_col)),
                ("line", i(line)),
                ("column", i(column)),
            ]),
            vec![body],
        )
    }

    fn concat_at(line: i64, column: i64, call: Q) -> Q {
        node(
            "::",
            vec![("line", i(line)), ("column", i(column))],
            vec![
                call,
                Q::var(
                    "binary",
                    m(vec![("line", i(line)), ("column", i(column))]),
                    "nil",
                ),
            ],
        )
    }

    fn a_atom(x: &str) -> Q {
        Q::Atom(x.to_string())
    }

    #[test]
    fn interpolated_string_is_binary_node_with_delimiter() {
        assert_eq!(
            conv("\"a#{b}c\""),
            node(
                "<<>>",
                vec![("delimiter", s("\"")), ("line", i(1)), ("column", i(1))],
                vec![
                    Q::Binary("a".into()),
                    concat_at(1, 3, to_string_call(1, 3, 6, var("b", 1, 5))),
                    Q::Binary("c".into()),
                ],
            )
        );
    }

    #[test]
    fn interpolation_at_start_has_no_empty_text_part() {
        assert_eq!(
            conv("\"#{b}\""),
            node(
                "<<>>",
                vec![("delimiter", s("\"")), ("line", i(1)), ("column", i(1))],
                vec![concat_at(1, 2, to_string_call(1, 2, 5, var("b", 1, 4)))],
            )
        );
    }

    #[test]
    fn empty_interpolation_is_empty_block_at_hash() {
        assert_eq!(
            conv("\"a#{}\""),
            node(
                "<<>>",
                vec![("delimiter", s("\"")), ("line", i(1)), ("column", i(1))],
                vec![
                    Q::Binary("a".into()),
                    concat_at(
                        1,
                        3,
                        to_string_call(
                            1,
                            3,
                            5,
                            node("__block__", vec![("line", i(1)), ("column", i(3))], vec![])
                        )
                    ),
                ],
            )
        );
    }

    #[test]
    fn adjacent_interpolations_keep_each_part() {
        assert_eq!(
            conv("\"#{a}#{b}\""),
            node(
                "<<>>",
                vec![("delimiter", s("\"")), ("line", i(1)), ("column", i(1))],
                vec![
                    concat_at(1, 2, to_string_call(1, 2, 5, var("a", 1, 4))),
                    concat_at(1, 6, to_string_call(1, 6, 9, var("b", 1, 8))),
                ],
            )
        );
    }

    #[test]
    fn interpolation_columns_count_characters_not_bytes() {
        assert_eq!(
            conv("\"é#{b}\""),
            node(
                "<<>>",
                vec![("delimiter", s("\"")), ("line", i(1)), ("column", i(1))],
                vec![
                    Q::Binary("é".into()),
                    concat_at(1, 3, to_string_call(1, 3, 6, var("b", 1, 5)))
                ],
            )
        );
    }

    #[test]
    fn interpolation_on_second_line_reports_its_line() {
        assert_eq!(
            conv("x =\n\"a#{b}\""),
            node(
                "=",
                vec![("newlines", i(1)), ("line", i(1)), ("column", i(3))],
                vec![
                    var("x", 1, 1),
                    node(
                        "<<>>",
                        vec![("delimiter", s("\"")), ("line", i(2)), ("column", i(1))],
                        vec![
                            Q::Binary("a".into()),
                            concat_at(2, 3, to_string_call(2, 3, 6, var("b", 2, 5)))
                        ],
                    ),
                ],
            )
        );
    }

    #[test]
    fn interpolated_charlist_calls_list_to_charlist_on_parts() {
        assert_eq!(
            conv("'a#{b}'"),
            node_form_list_to_charlist(
                vec![("delimiter", s("'")), ("line", i(1)), ("column", i(1))],
                vec![Q::List(vec![
                    Q::Binary("a".into()),
                    to_string_call(1, 3, 6, var("b", 1, 5))
                ])],
            )
        );
    }

    fn node_form_list_to_charlist(items: Vec<(&str, MetaValue)>, args: Vec<Q>) -> Q {
        Q::node_form(
            Q::node(
                ".",
                m(vec![("line", i(1)), ("column", i(1))]),
                vec![a_atom("Elixir.List"), a_atom("to_charlist")],
            ),
            m(items),
            args,
        )
    }

    #[test]
    fn interpolated_sigil_holds_binary_parts() {
        assert_eq!(
            conv("~s/a#{b}/"),
            node(
                "sigil_s",
                vec![("delimiter", s("/")), ("line", i(1)), ("column", i(1))],
                vec![
                    node(
                        "<<>>",
                        vec![("line", i(1)), ("column", i(1))],
                        vec![
                            Q::Binary("a".into()),
                            concat_at(1, 5, to_string_call(1, 5, 8, var("b", 1, 7)))
                        ],
                    ),
                    Q::List(vec![]),
                ],
            )
        );
    }

    #[test]
    fn interpolated_quoted_atom_uses_binary_to_atom() {
        assert_eq!(
            conv(":\"a#{b}\""),
            Q::node_form(
                Q::node(
                    ".",
                    m(vec![("line", i(1)), ("column", i(1))]),
                    vec![a_atom("erlang"), a_atom("binary_to_atom")]
                ),
                m(vec![
                    ("delimiter", s("\"")),
                    ("line", i(1)),
                    ("column", i(1))
                ]),
                vec![
                    node(
                        "<<>>",
                        vec![("line", i(1)), ("column", i(1))],
                        vec![
                            Q::Binary("a".into()),
                            concat_at(1, 4, to_string_call(1, 4, 7, var("b", 1, 6)))
                        ],
                    ),
                    a_atom("utf8"),
                ],
            )
        );
    }

    #[test]
    fn heredoc_without_interpolation_drops_indentation_and_opening_break() {
        assert_eq!(
            conv("\"\"\"\n  hi\n  \"\"\""),
            lit(
                vec![
                    ("delimiter", s("\"\"\"")),
                    ("indentation", i(2)),
                    ("line", i(1)),
                    ("column", i(1))
                ],
                Q::Binary("hi\n".into()),
            )
        );
    }

    #[test]
    fn heredoc_interpolation_keeps_line_break_after_it() {
        assert_eq!(
            conv("\"\"\"\n  a#{b}\n  \"\"\""),
            node(
                "<<>>",
                vec![
                    ("delimiter", s("\"\"\"")),
                    ("indentation", i(2)),
                    ("line", i(1)),
                    ("column", i(1))
                ],
                vec![
                    Q::Binary("a".into()),
                    concat_at(2, 4, to_string_call(2, 4, 7, var("b", 2, 6))),
                    Q::Binary("\n".into()),
                ],
            )
        );
    }

    #[test]
    fn heredoc_keeps_lines_indented_further_than_the_closing_delimiter() {
        assert_eq!(
            conv("\"\"\"\n    deep\n  \"\"\""),
            lit(
                vec![
                    ("delimiter", s("\"\"\"")),
                    ("indentation", i(2)),
                    ("line", i(1)),
                    ("column", i(1))
                ],
                Q::Binary("  deep\n".into()),
            )
        );
    }

    // Maps: updates, associations and structs

    #[test]
    fn map_update_with_keyword_pairs() {
        assert_eq!(
            conv("%{m | a: 1}"),
            node(
                "%{}",
                vec![("closing", kw(1, 11)), ("line", i(1)), ("column", i(1))],
                vec![node(
                    "|",
                    vec![("line", i(1)), ("column", i(5))],
                    vec![
                        var("m", 1, 3),
                        Q::List(vec![t2(
                            lit(
                                vec![("format", a("keyword")), ("line", i(1)), ("column", i(7))],
                                Q::Atom("a".into())
                            ),
                            int("1", 1, 10),
                        )]),
                    ],
                )],
            )
        );
    }

    #[test]
    fn map_update_with_association_gathers_following_pairs() {
        assert_eq!(
            conv("%{m | a => 1, b: 2}"),
            node(
                "%{}",
                vec![("closing", kw(1, 19)), ("line", i(1)), ("column", i(1))],
                vec![node(
                    "|",
                    vec![("line", i(1)), ("column", i(5))],
                    vec![
                        var("m", 1, 3),
                        Q::List(vec![
                            t2(
                                Q::var(
                                    "a",
                                    m(vec![("assoc", kw(1, 9)), ("line", i(1)), ("column", i(7))]),
                                    "nil"
                                ),
                                int("1", 1, 12),
                            ),
                            t2(
                                lit(
                                    vec![
                                        ("format", a("keyword")),
                                        ("line", i(1)),
                                        ("column", i(15))
                                    ],
                                    Q::Atom("b".into())
                                ),
                                int("2", 1, 18),
                            ),
                        ]),
                    ],
                )],
            )
        );
    }

    #[test]
    fn string_key_association_carries_assoc_before_delimiter() {
        assert_eq!(
            conv("%{\"a\" => 1}"),
            node(
                "%{}",
                vec![("closing", kw(1, 11)), ("line", i(1)), ("column", i(1))],
                vec![t2(
                    lit(
                        vec![
                            ("assoc", kw(1, 7)),
                            ("delimiter", s("\"")),
                            ("line", i(1)),
                            ("column", i(3))
                        ],
                        Q::Binary("a".into()),
                    ),
                    int("1", 1, 10),
                )],
            )
        );
    }

    #[test]
    fn map_with_several_associations_keeps_their_order() {
        assert_eq!(
            conv("%{1 => 2, 3 => 4}"),
            node(
                "%{}",
                vec![("closing", kw(1, 17)), ("line", i(1)), ("column", i(1))],
                vec![
                    t2(
                        lit(
                            vec![
                                ("assoc", kw(1, 5)),
                                ("token", s("1")),
                                ("line", i(1)),
                                ("column", i(3))
                            ],
                            Q::Integer("1".into())
                        ),
                        int("2", 1, 8),
                    ),
                    t2(
                        lit(
                            vec![
                                ("assoc", kw(1, 13)),
                                ("token", s("3")),
                                ("line", i(1)),
                                ("column", i(11))
                            ],
                            Q::Integer("3".into())
                        ),
                        int("4", 1, 16),
                    ),
                ],
            )
        );
    }

    #[test]
    fn struct_update_is_percent_node_around_update_map() {
        assert_eq!(
            conv("%Foo{m | a: 1}"),
            node(
                "%",
                vec![("line", i(1)), ("column", i(1))],
                vec![
                    node(
                        "__aliases__",
                        vec![("last", kw(1, 2)), ("line", i(1)), ("column", i(2))],
                        vec![a_atom("Foo")]
                    ),
                    node(
                        "%{}",
                        vec![("closing", kw(1, 14)), ("line", i(1)), ("column", i(5))],
                        vec![node(
                            "|",
                            vec![("line", i(1)), ("column", i(8))],
                            vec![
                                var("m", 1, 6),
                                Q::List(vec![t2(
                                    lit(
                                        vec![
                                            ("format", a("keyword")),
                                            ("line", i(1)),
                                            ("column", i(10))
                                        ],
                                        Q::Atom("a".into())
                                    ),
                                    int("1", 1, 13),
                                )]),
                            ],
                        )],
                    ),
                ],
            )
        );
    }

    // Stab clauses and remote containers

    #[test]
    fn parenthesised_stab_argument_records_parens_on_arrow() {
        assert_eq!(
            conv("fn (a) -> a end"),
            node(
                "fn",
                vec![("closing", kw(1, 13)), ("line", i(1)), ("column", i(1))],
                vec![node(
                    "->",
                    vec![
                        (
                            "parens",
                            MetaValue::Kw(m(vec![
                                ("closing", kw(1, 6)),
                                ("line", i(1)),
                                ("column", i(4))
                            ]))
                        ),
                        ("line", i(1)),
                        ("column", i(8))
                    ],
                    vec![Q::List(vec![var("a", 1, 5)]), var("a", 1, 11)],
                )],
            )
        );
    }

    #[test]
    fn parenthesised_stab_with_two_arguments_records_parens() {
        assert_eq!(
            conv("fn (a, b) -> a end"),
            node(
                "fn",
                vec![("closing", kw(1, 16)), ("line", i(1)), ("column", i(1))],
                vec![node(
                    "->",
                    vec![
                        (
                            "parens",
                            MetaValue::Kw(m(vec![
                                ("closing", kw(1, 9)),
                                ("line", i(1)),
                                ("column", i(4))
                            ]))
                        ),
                        ("line", i(1)),
                        ("column", i(11))
                    ],
                    vec![
                        Q::List(vec![var("a", 1, 5), var("b", 1, 8)]),
                        var("a", 1, 14)
                    ],
                )],
            )
        );
    }

    #[test]
    fn parenthesised_stab_with_guard_wraps_arguments_in_when() {
        assert_eq!(
            conv("fn (a) when a -> 1 end"),
            node(
                "fn",
                vec![("closing", kw(1, 20)), ("line", i(1)), ("column", i(1))],
                vec![node(
                    "->",
                    vec![
                        (
                            "parens",
                            MetaValue::Kw(m(vec![
                                ("closing", kw(1, 6)),
                                ("line", i(1)),
                                ("column", i(4))
                            ]))
                        ),
                        ("line", i(1)),
                        ("column", i(15))
                    ],
                    vec![
                        Q::List(vec![node(
                            "when",
                            vec![("line", i(1)), ("column", i(8))],
                            vec![var("a", 1, 5), var("a", 1, 13)]
                        )]),
                        int("1", 1, 18),
                    ],
                )],
            )
        );
    }

    #[test]
    fn stab_arrow_records_newline_after_it() {
        assert_eq!(
            conv("fn a ->\n  1\nend"),
            node(
                "fn",
                vec![("closing", kw(3, 1)), ("line", i(1)), ("column", i(1))],
                vec![node(
                    "->",
                    vec![("newlines", i(1)), ("line", i(1)), ("column", i(6))],
                    vec![
                        Q::List(vec![var("a", 1, 4)]),
                        lit(
                            vec![
                                (
                                    "end_of_expression",
                                    MetaValue::Kw(m(vec![
                                        ("newlines", i(1)),
                                        ("line", i(2)),
                                        ("column", i(4))
                                    ]))
                                ),
                                ("token", s("1")),
                                ("line", i(2)),
                                ("column", i(3)),
                            ],
                            Q::Integer("1".into()),
                        ),
                    ],
                )],
            )
        );
    }

    #[test]
    fn remote_container_is_call_on_braces_with_entries_as_arguments() {
        assert_eq!(
            conv("x.{A, B}"),
            node_form_container(
                var("x", 1, 1),
                vec![("closing", kw(1, 8)), ("line", i(1)), ("column", i(2))],
                vec![
                    node(
                        "__aliases__",
                        vec![("last", kw(1, 4)), ("line", i(1)), ("column", i(4))],
                        vec![a_atom("A")]
                    ),
                    node(
                        "__aliases__",
                        vec![("last", kw(1, 7)), ("line", i(1)), ("column", i(7))],
                        vec![a_atom("B")]
                    ),
                ],
            )
        );
    }

    fn node_form_container(target: Q, items: Vec<(&str, MetaValue)>, args: Vec<Q>) -> Q {
        Q::node_form(
            Q::node(
                ".",
                m(vec![("line", i(1)), ("column", i(2))]),
                vec![target, a_atom("{}")],
            ),
            m(items),
            args,
        )
    }

    #[test]
    fn empty_remote_container_has_no_arguments() {
        assert_eq!(
            conv("x.{}"),
            node_form_container(
                var("x", 1, 1),
                vec![("closing", kw(1, 4)), ("line", i(1)), ("column", i(2))],
                vec![]
            )
        );
    }

    #[test]
    fn container_newline_after_brace_is_recorded() {
        assert_eq!(
            conv("x.{\nA}"),
            node_form_container(
                var("x", 1, 1),
                vec![
                    ("newlines", i(1)),
                    ("closing", kw(2, 2)),
                    ("line", i(1)),
                    ("column", i(2))
                ],
                vec![node(
                    "__aliases__",
                    vec![("last", kw(2, 1)), ("line", i(2)), ("column", i(1))],
                    vec![a_atom("A")]
                )],
            )
        );
    }

    #[test]
    fn fat_arrow_outside_a_map_is_an_error() {
        match parse("foo(a => 1)") {
            Err(e) => assert!(e.contains("=>")),
            Ok((ast, _)) => assert!(to_quoted(&ast).is_err()),
        }
    }

    // Brackets and calls with line breaks after the opening token

    #[test]
    fn list_newline_after_bracket_is_recorded() {
        assert_eq!(
            conv("[\n1]"),
            lit(
                vec![
                    ("newlines", i(1)),
                    ("closing", kw(2, 2)),
                    ("line", i(1)),
                    ("column", i(1))
                ],
                Q::List(vec![int("1", 2, 1)]),
            )
        );
    }

    #[test]
    fn call_parens_newline_after_open_is_recorded() {
        assert_eq!(
            conv("foo(\n1)"),
            node(
                "foo",
                vec![
                    ("newlines", i(1)),
                    ("closing", kw(2, 2)),
                    ("line", i(1)),
                    ("column", i(1))
                ],
                vec![int("1", 2, 1)]
            )
        );
    }

    #[test]
    fn tuple_newline_after_brace_is_recorded_for_two_items() {
        assert_eq!(
            conv("{\n1, 2}"),
            lit(
                vec![
                    ("newlines", i(1)),
                    ("closing", kw(2, 5)),
                    ("line", i(1)),
                    ("column", i(1))
                ],
                t2(int("1", 2, 1), int("2", 2, 4)),
            )
        );
    }

    #[test]
    fn struct_newline_after_brace_is_recorded() {
        assert_eq!(
            conv("%Foo{\na: 1}"),
            node(
                "%",
                vec![("line", i(1)), ("column", i(1))],
                vec![
                    node(
                        "__aliases__",
                        vec![("last", kw(1, 2)), ("line", i(1)), ("column", i(2))],
                        vec![a_atom("Foo")]
                    ),
                    node(
                        "%{}",
                        vec![
                            ("newlines", i(1)),
                            ("closing", kw(2, 5)),
                            ("line", i(1)),
                            ("column", i(5))
                        ],
                        vec![t2(
                            lit(
                                vec![("format", a("keyword")), ("line", i(2)), ("column", i(1))],
                                Q::Atom("a".into())
                            ),
                            int("1", 2, 4),
                        )],
                    ),
                ],
            )
        );
    }

    // Comments

    /// The quoted form of `src` with its comments attached.
    fn attached(src: &str) -> Q {
        let (ast, comments) = parse(src).unwrap_or_else(|e| panic!("{src:?}: {e}"));
        attach_comments(
            to_quoted(&ast).unwrap_or_else(|e| panic!("{src:?}: {e}")),
            comments,
        )
    }

    fn comment_texts(q: &Q, key: &str) -> Vec<String> {
        match q {
            Q::Node { meta, .. } => meta
                .comments(key)
                .map(|cs| cs.iter().map(|c| c.text.clone()).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn nth_block_arg(q: &Q, n: usize) -> &Q {
        match q {
            Q::Node {
                args: Args::List(items),
                ..
            } => &items[n],
            other => panic!("expected a node, got {other:?}"),
        }
    }

    #[test]
    fn attach_without_comments_is_identity() {
        let (ast, _) = parse("foo(1)").unwrap_or_else(|e| panic!("{e}"));
        let q = to_quoted(&ast).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(attach_comments(q.clone(), Vec::new()), q);
    }

    #[test]
    fn comment_above_expression_is_its_leading_comment() {
        assert_eq!(
            comment_texts(&attached("# c\nfoo()\n"), "leading_comments"),
            vec!["# c".to_string()]
        );
    }

    #[test]
    fn comment_on_the_same_line_as_expression_is_leading() {
        assert_eq!(
            comment_texts(&attached("foo() # c\n"), "leading_comments"),
            vec!["# c".to_string()]
        );
    }

    #[test]
    fn comment_below_last_expression_is_its_trailing_comment() {
        assert_eq!(
            comment_texts(&attached("a\n# c\n"), "trailing_comments"),
            vec!["# c".to_string()]
        );
    }

    #[test]
    fn comment_between_block_expressions_leads_the_following_one() {
        let q = attached("foo()\n# c\nbar()\n");
        assert_eq!(
            comment_texts(nth_block_arg(&q, 1), "leading_comments"),
            vec!["# c".to_string()]
        );
        assert!(comment_texts(nth_block_arg(&q, 0), "leading_comments").is_empty());
    }

    #[test]
    fn comment_above_literal_leads_its_block_wrapper() {
        assert_eq!(
            comment_texts(&attached("# c\n1\n"), "leading_comments"),
            vec!["# c".to_string()]
        );
    }

    #[test]
    fn comment_after_literal_is_trailing_of_its_block_wrapper() {
        assert_eq!(
            comment_texts(&attached("1\n# c\n"), "trailing_comments"),
            vec!["# c".to_string()]
        );
    }

    #[test]
    fn comment_after_expression_without_parens_starts_a_paragraph() {
        let (ast, comments) = parse("foo 1\n# c\n").unwrap_or_else(|e| panic!("{e}"));
        let quoted = to_quoted(&ast).unwrap_or_else(|e| panic!("{e}"));
        let attached = attach_comments(quoted, comments);
        match &attached {
            Q::Node { meta, .. } => {
                let c = &meta
                    .comments("trailing_comments")
                    .expect("trailing comments")[0];
                assert_eq!(c.previous_eol_count, 2);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn charlist_heredoc_drops_indentation() {
        assert_eq!(
            conv("'''\n  hi\n  '''"),
            lit(
                vec![
                    ("delimiter", s("'''")),
                    ("indentation", i(2)),
                    ("line", i(1)),
                    ("column", i(1))
                ],
                Q::Charlist("hi\n".into()),
            )
        );
    }

    #[test]
    fn interpolated_quoted_keyword_key_uses_binary_to_atom() {
        assert_eq!(
            conv("[\"a#{b}\": 1]"),
            lit(
                vec![("closing", kw(1, 12)), ("line", i(1)), ("column", i(1))],
                Q::List(vec![t2(
                    Q::node_form(
                        Q::node(
                            ".",
                            m(vec![("line", i(1)), ("column", i(2))]),
                            vec![a_atom("erlang"), a_atom("binary_to_atom")]
                        ),
                        m(vec![
                            ("delimiter", s("\"")),
                            ("format", a("keyword")),
                            ("line", i(1)),
                            ("column", i(2))
                        ]),
                        vec![
                            node(
                                "<<>>",
                                vec![("line", i(1)), ("column", i(2))],
                                vec![
                                    Q::Binary("a".into()),
                                    concat_at(1, 4, to_string_call(1, 4, 7, var("b", 1, 6)))
                                ],
                            ),
                            a_atom("utf8"),
                        ],
                    ),
                    int("1", 1, 11),
                )]),
            )
        );
    }

    #[test]
    fn stab_without_parentheses_has_no_parens_entry() {
        assert_eq!(
            conv("fn a -> a end"),
            node(
                "fn",
                vec![("closing", kw(1, 11)), ("line", i(1)), ("column", i(1))],
                vec![node(
                    "->",
                    vec![("line", i(1)), ("column", i(6))],
                    vec![Q::List(vec![var("a", 1, 4)]), var("a", 1, 9)],
                )],
            )
        );
    }

    #[test]
    fn capture_of_integer_keeps_bare_integer() {
        assert_eq!(
            conv("&1"),
            node(
                "&",
                vec![("line", i(1)), ("column", i(1))],
                vec![Q::Integer("1".into())]
            )
        );
    }

    #[test]
    fn capture_of_parenthesised_operator_records_parens_on_operator() {
        assert_eq!(
            conv("&(&1 + 1)"),
            node(
                "&",
                vec![("line", i(1)), ("column", i(1))],
                vec![node(
                    "+",
                    vec![
                        (
                            "parens",
                            MetaValue::Kw(m(vec![
                                ("closing", kw(1, 9)),
                                ("line", i(1)),
                                ("column", i(2))
                            ]))
                        ),
                        ("line", i(1)),
                        ("column", i(6)),
                    ],
                    vec![
                        node(
                            "&",
                            vec![("line", i(1)), ("column", i(3))],
                            vec![Q::Integer("1".into())]
                        ),
                        int("1", 1, 8),
                    ],
                )],
            )
        );
    }

    #[test]
    fn association_value_with_pipe_is_the_whole_right_side() {
        assert_eq!(
            conv("%{:a => b | c}"),
            node(
                "%{}",
                vec![("closing", kw(1, 14)), ("line", i(1)), ("column", i(1))],
                vec![t2(
                    lit(
                        vec![("assoc", kw(1, 6)), ("line", i(1)), ("column", i(3))],
                        Q::Atom("a".into())
                    ),
                    node(
                        "|",
                        vec![("line", i(1)), ("column", i(11))],
                        vec![var("b", 1, 9), var("c", 1, 13)]
                    ),
                )],
            )
        );
    }
}
