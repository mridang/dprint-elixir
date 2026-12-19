//! Literals and containers: lists, maps, tuples, aliases, access, bitstrings, and the
//! `:erlang.binary_to_atom` and `List.to_charlist` interpolations (formatter.ex, "Bitstrings"
//! and "Literals").

use super::*;

/// `list_to_algebra/3`.
pub fn list_to_algebra(meta: &Meta, args: &[Q], state: State) -> (Doc, State) {
    let join = if eol(meta, &state) {
        Join::Line
    } else {
        Join::Break
    };
    let (args_doc, _join, state) = args_to_algebra_with_comments(
        args,
        meta,
        false,
        LastArgMode::None,
        join,
        state,
        |arg, st| quoted_to_algebra(arg, Ctx::ParensArg, st),
    );
    let left = colored(string("["), "list", &state);
    let right = colored(string("]"), "list", &state);
    (surround(left, args_doc, right), state)
}

/// `map_to_algebra/4` with a name, for `%name{...}` and `%{...}`.
pub fn map_to_algebra(meta: &Meta, name_doc: Doc, args: &[Q], state: State) -> (Doc, State) {
    // %{name | key => value}
    if let [Q::Node {
        form,
        args: Args::List(pipe_args),
        ..
    }] = args
    {
        if is_atom(form, "|") {
            if let [left, right] = pipe_args.as_slice() {
                let join = if eol(meta, &state) {
                    Join::Line
                } else {
                    Join::Break
                };
                let (left_doc, state) = quoted_to_algebra(left, Ctx::ParensArg, state);
                let right_items: Vec<Q> = match right {
                    Q::List(items) => items.clone(),
                    other => vec![other.clone()],
                };
                let (right_doc, _join, state) = args_to_algebra_with_comments(
                    &right_items,
                    meta,
                    false,
                    LastArgMode::None,
                    join,
                    state,
                    |arg, st| quoted_to_algebra(arg, Ctx::ParensArg, st),
                );
                let left_doc = wrap_in_parens_if_binary_operator(left_doc, left);
                let args_doc = glue2(
                    left_doc,
                    concat(
                        string("| "),
                        nest(right_doc, Nesting::Level(2), NestMode::Always),
                    ),
                );
                return do_map_to_algebra(name_doc, args_doc, state);
            }
        }
    }

    let join = if eol(meta, &state) {
        Join::Line
    } else {
        Join::Break
    };
    let (args_doc, _join, state) = args_to_algebra_with_comments(
        args,
        meta,
        false,
        LastArgMode::None,
        join,
        state,
        |arg, st| quoted_to_algebra(arg, Ctx::ParensArg, st),
    );
    do_map_to_algebra(name_doc, args_doc, state)
}

/// `do_map_to_algebra/3`.
fn do_map_to_algebra(name_doc: Doc, args_doc: Doc, state: State) -> (Doc, State) {
    let open = colored(
        concat(concat(string("%"), name_doc), string("{")),
        "map",
        &state,
    );
    let close = colored(string("}"), "map", &state);
    (surround(open, args_doc, close), state)
}

/// `tuple_to_algebra/4`.
pub fn tuple_to_algebra(meta: &Meta, args: &[Q], join: Join, state: State) -> (Doc, State) {
    let join = if eol(meta, &state) { Join::Line } else { join };
    let (args_doc, join, state) = args_to_algebra_with_comments(
        args,
        meta,
        false,
        LastArgMode::None,
        join,
        state,
        |arg, st| quoted_to_algebra(arg, Ctx::ParensArg, st),
    );
    let left = colored(string("{"), "tuple", &state);
    let right = colored(string("}"), "tuple", &state);
    if join == Join::FlexBreak {
        (
            group(concat(
                nest(concat(left, args_doc), Nesting::Level(1), NestMode::Always),
                right,
            )),
            state,
        )
    } else {
        (surround(left, args_doc, right), state)
    }
}

/// `{:__aliases__, _meta, [head | tail]}`.
pub fn aliases_to_algebra(list: &[Q], context: Ctx, state: State) -> (Doc, State) {
    let Some((head, tail)) = list.split_first() else {
        unreachable!("aliases have at least one part")
    };
    let (doc, state) = match head {
        Q::Atom(name) => (string(name), state),
        other => quoted_to_algebra_with_parens_if_operator(other, context, state),
    };
    let doc = tail.iter().fold(doc, |acc, part| match part {
        Q::Atom(name) => concat(acc, string(&format!(".{name}"))),
        _ => unreachable!("alias parts are atoms"),
    });
    (colored(doc, "atom", &state), state)
}

/// `foo[bar]`: `{{:., _, [Access, :get]}, meta, [target, arg]}`.
pub fn access_to_algebra(meta: &Meta, target: &Q, arg: &Q, state: State) -> (Doc, State) {
    let (target_doc, state) = remote_target_to_algebra(target, state);
    let items = match arg {
        Q::List(items) if keyword(items) => items.clone(),
        other => vec![other.clone()],
    };
    let (access_doc, state) = list_to_algebra(meta, &items, state);
    (concat(target_doc, access_doc), state)
}

/// `{{:., _, [:erlang, :binary_to_atom]}, _, [{:<<>>, _, entries}, :utf8]}`.
pub fn binary_to_atom_to_algebra(
    quoted: &Q,
    entries: &[Q],
    context: Ctx,
    state: State,
) -> (Doc, State) {
    if !interpolated(entries) {
        return remote_to_algebra(quoted, context, state);
    }
    interpolation_to_algebra(entries, "\"", state, ":\"", "\"")
}

/// `{{:., _, [List, :to_charlist]}, meta, [entries]}` with a list of interpolations.
pub fn charlist_remote_to_algebra(
    quoted: &Q,
    meta: &Meta,
    entries: &[Q],
    context: Ctx,
    state: State,
) -> (Doc, State) {
    if !list_interpolated(entries) {
        return remote_to_algebra(quoted, context, state);
    }
    let chunks: Vec<String> = entries
        .iter()
        .filter_map(|entry| match entry {
            Q::Binary(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    if meta.str("delimiter") == Some("'''") {
        let (opener, quotes) = get_charlist_quotes(true, &chunks, &state);
        let (doc, state) = list_interpolation_to_algebra(
            &prepend_heredoc_line(entries),
            quotes,
            state,
            string(opener),
            string(quotes),
        );
        return (force_unfit(doc), state);
    }
    let (opener, quotes) = get_charlist_quotes(false, &chunks, &state);
    list_interpolation_to_algebra(entries, quotes, state, string(opener), string(quotes))
}

/// `bitstring_to_algebra/3` for `<<>>` with a segment list.
pub fn bitstring_to_algebra(meta: &Meta, args: &[Q], state: State) -> (Doc, State) {
    let last = args.len() as i64 - 1;
    let join = if eol(meta, &state) {
        Join::Line
    } else {
        Join::FlexBreak
    };
    let index = std::cell::Cell::new(0_i64);
    let (args_doc, join, state) = args_to_algebra_with_comments(
        args,
        meta,
        false,
        LastArgMode::None,
        join,
        state,
        |arg, st| {
            let i = index.get();
            index.set(i + 1);
            bitstring_segment_to_algebra((arg, i), st, &Q::Integer(last.to_string()))
        },
    );
    if join == Join::FlexBreak {
        (
            group(concat(
                nest(
                    concat(string("<<"), args_doc),
                    Nesting::Level(2),
                    NestMode::Always,
                ),
                string(">>"),
            )),
            state,
        )
    } else {
        (surround(string("<<"), args_doc, string(">>")), state)
    }
}

/// `bitstring_segment_to_algebra/3`. `segment` is the quoted segment with its index, and
/// `last` is the index of the last segment as a quoted integer.
pub fn bitstring_segment_to_algebra(
    (segment, i): (&Q, i64),
    state: State,
    last: &Q,
) -> (Doc, State) {
    let last = match last {
        Q::Integer(text) => text.parse::<i64>().unwrap_or(-1),
        _ => -1,
    };

    // {{:<-, meta, [left, right]}, i}
    if let Q::Node {
        form,
        meta,
        args: Args::List(parts),
    } = segment
    {
        if is_atom(form, "<-") {
            if let [left, right] = parts.as_slice() {
                let special = Q::Node {
                    form: Box::new(Q::Tuple2(
                        Box::new(Q::Atom("special".into())),
                        Box::new(Q::Atom("bitstring_segment".into())),
                    )),
                    meta: meta.clone(),
                    args: Args::List(vec![left.clone(), Q::Integer(last.to_string())]),
                };
                let rewritten = Q::Node {
                    form: form.clone(),
                    meta: meta.clone(),
                    args: Args::List(vec![special, right.clone()]),
                };
                let (doc, state) = quoted_to_algebra(&rewritten, Ctx::ParensArg, state);
                return (bitstring_wrap_parens(doc, i, last), state);
            }
        }

        // {{:"::", _, [segment, spec]}, i}
        if is_atom(form, "::") {
            if let [inner, spec] = parts.as_slice() {
                let (doc, state) = quoted_to_algebra(inner, Ctx::ParensArg, state);
                let migrate = state.migrate_bitstring_modifiers;
                let (spec_doc, state) = bitstring_spec_to_algebra(spec, state, migrate, "::");
                let spec_doc = wrap_in_parens_if_inspected_atom(spec_doc);
                let spec_doc = if i == last {
                    bitstring_wrap_parens(spec_doc, i, last)
                } else {
                    spec_doc
                };
                let doc = concat(
                    concat(bitstring_wrap_parens(doc, i, -1), string("::")),
                    spec_doc,
                );
                return (doc, state);
            }
        }
    }

    // {segment, i}
    let (doc, state) = quoted_to_algebra(segment, Ctx::ParensArg, state);
    (bitstring_wrap_parens(doc, i, last), state)
}

/// `bitstring_spec_to_algebra/4`.
fn bitstring_spec_to_algebra(
    spec: &Q,
    state: State,
    normalize_modifiers: bool,
    paren_op: &str,
) -> (Doc, State) {
    if let Q::Node {
        form,
        args: Args::List(parts),
        ..
    } = spec
    {
        if let (Q::Atom(op), [left, right]) = (form.as_ref(), parts.as_slice()) {
            if op == "-" || op == "*" {
                let normalize = normalize_modifiers && op != "*";
                let (left_doc, state) = bitstring_spec_to_algebra(left, state, normalize, op);
                let (right_doc, state) = bitstring_spec_element_to_algebra(right, state, normalize);
                let doc = concat(concat(left_doc, string(op)), right_doc);
                let doc = if paren_op == "*" {
                    wrap_in_parens(doc)
                } else {
                    doc
                };
                return (doc, state);
            }
        }
    }
    bitstring_spec_element_to_algebra(spec, state, normalize_modifiers)
}

/// `bitstring_spec_element_to_algebra/3`.
fn bitstring_spec_element_to_algebra(
    spec: &Q,
    state: State,
    normalize_modifiers: bool,
) -> (Doc, State) {
    if let (true, Q::Node { form, meta, args }) = (normalize_modifiers, spec) {
        if let Q::Atom(atom) = form.as_ref() {
            let empty_args = matches!(args, Args::Context(_))
                || matches!(args, Args::List(list) if list.is_empty());
            if empty_args {
                let normalized = if atom == "_" || bitstring_spec_known(atom) {
                    Args::Context(String::new())
                } else {
                    Args::List(Vec::new())
                };
                let node = Q::Node {
                    form: form.clone(),
                    meta: meta.clone(),
                    args: normalized,
                };
                return quoted_to_algebra_with_parens_if_operator(&node, Ctx::ParensArg, state);
            }
        }
    }
    quoted_to_algebra_with_parens_if_operator(spec, Ctx::ParensArg, state)
}

/// `:elixir_bitstring.validate_spec(atom, nil)` is not `none`: the bare type or endianness.
fn bitstring_spec_known(atom: &str) -> bool {
    matches!(
        atom,
        "big"
            | "little"
            | "native"
            | "integer"
            | "float"
            | "binary"
            | "bytes"
            | "bitstring"
            | "bits"
            | "utf8"
            | "utf16"
            | "utf32"
            | "signed"
            | "unsigned"
    )
}

/// `bitstring_wrap_parens/3`.
fn bitstring_wrap_parens(doc: Doc, i: i64, last: i64) -> Doc {
    if i == 0 || i == last {
        let text = format_to_string(&doc);
        if (i == 0 && (text.starts_with('~') || text.starts_with("<<")))
            || (i == last && text.ends_with(">>"))
        {
            return wrap_in_parens(doc);
        }
    }
    doc
}

/// `wrap_in_parens_if_inspected_atom/1`.
fn wrap_in_parens_if_inspected_atom(doc: Doc) -> Doc {
    match &doc {
        Doc::Text(text) | Doc::Str(text, _) if text.starts_with(':') => {
            concat(concat(string("("), doc), string(")"))
        }
        _ => doc,
    }
}

/// The `{:<<>>, meta, entries}` clause: a string interpolation or a bitstring.
pub fn bitstring_interpolation_to_algebra(
    meta: &Meta,
    entries: &[Q],
    state: State,
) -> (Doc, State) {
    if entries.is_empty() {
        return (string("<<>>"), state);
    }
    if !interpolated(entries) {
        return bitstring_to_algebra(meta, entries, state);
    }
    if meta.str("delimiter") == Some("\"\"\"") {
        let (doc, state) = interpolation_to_algebra_docs(
            &prepend_heredoc_line(entries),
            "\"\"\"",
            state,
            string("\"\"\""),
            string("\"\"\""),
        );
        return (force_unfit(doc), state);
    }
    interpolation_to_algebra(entries, "\"", state, "\"", "\"")
}
