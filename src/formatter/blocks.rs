//! Blocks, anonymous functions, paren functions and clauses (formatter.ex, "Blocks",
//! "Anonymous functions", "Type functions", "Clauses").

use super::*;

/// `block_to_algebra/4`: the comments within `min_line` and `max_line` belong to the block.
pub fn block_to_algebra(quoted: &Q, min_line: i64, max_line: i64, state: State) -> (Doc, State) {
    match quoted {
        // [{:->, _, _} | _] = paren_fun
        Q::List(clauses) if matches!(clauses.first(), Some(Q::Node { form, .. }) if is_atom(form, "->")) => {
            paren_fun_to_algebra(clauses, min_line, max_line, state)
        }
        // {:__block__, _, []}
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if is_atom(form, "__block__") && list.is_empty() => {
            block_args_to_algebra(&[], min_line, max_line, state)
        }
        // {:__block__, _, [_, _ | _] = args}
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if is_atom(form, "__block__") && list.len() >= 2 => {
            block_args_to_algebra(list, min_line, max_line, state)
        }
        _ => block_args_to_algebra(std::slice::from_ref(quoted), min_line, max_line, state),
    }
}

/// `block_args_to_algebra/4`.
fn block_args_to_algebra(args: &[Q], min_line: i64, max_line: i64, state: State) -> (Doc, State) {
    let fun = |arg: &Q, _rest: &[Q], state: State| -> (Item, State) {
        let newlines = match arg {
            Q::Node { meta, .. } => meta
                .kw("end_of_expression")
                .and_then(|eoe| eoe.int("newlines"))
                .map_or(1, |n| n as u32),
            _ => 1,
        };
        let (doc, state) = quoted_to_algebra(arg, Ctx::Block, state);
        let next_line = match arg {
            Q::Node { form, .. } if is_atom(form, "@") => empty(),
            _ => break_(""),
        };
        ((doc, next_line, newlines), state)
    };

    let (args_docs, _comments, state) =
        quoted_to_algebra_with_comments(args, Vec::new(), min_line, max_line, state, fun);

    match args_docs.len() {
        0 => (empty(), state),
        1 => (args_docs.into_iter().next().unwrap_or_else(empty), state),
        _ => (force_unfit(fold_line(args_docs)), state),
    }
}

/// `paren_fun_to_algebra/4`.
pub fn paren_fun_to_algebra(
    clauses: &[Q],
    min_line: i64,
    max_line: i64,
    state: State,
) -> (Doc, State) {
    if let [Q::Node {
        meta,
        args: Args::List(parts),
        ..
    }] = clauses
    {
        if let [args, body] = parts.as_slice() {
            // (-> block)
            if matches!(args, Q::List(items) if items.is_empty()) {
                let (body_doc, state) = block_to_algebra(body, line_of(meta), max_line, state);
                let doc = concat(
                    string("(-> "),
                    nest(body_doc, Nesting::Cursor, NestMode::Always),
                );
                let doc = maybe_force_clauses(concat(doc, string(")")), clauses, &state);
                return (group(doc), state);
            }

            // (x -> y) and (x ->\n y)
            let (args_doc, state) =
                clause_args_to_algebra_with_comments(args_items(args), line_of(meta), state);
            let (body_doc, state) = block_to_algebra(body, line_of(meta), max_line, state);
            let break_or_line = clause_break_or_line(clauses, &state);

            let doc = concat(ungroup_if_group(args_doc), string(" ->"));
            let doc = group(doc);
            let doc = concat(
                doc,
                nest(
                    concat(break_or_line, body_doc),
                    Nesting::Level(2),
                    NestMode::Always,
                ),
            );
            let doc = wrap_in_parens(doc);
            let doc = maybe_force_clauses(doc, clauses, &state);
            return (group(doc), state);
        }
    }

    // (clauses)
    let (clauses_doc, state) = clauses_list_to_algebra(clauses, min_line, max_line, state);
    let doc = line_between(string("("), clauses_doc);
    let doc = nest(doc, Nesting::Level(2), NestMode::Always);
    (force_unfit(line_between(doc, string(")"))), state)
}

/// The items of a fun argument list (`Q::List`), or the list itself.
fn args_items(args: &Q) -> &[Q] {
    match args {
        Q::List(items) => items,
        other => std::slice::from_ref(other),
    }
}

/// `multi_line_clauses?/2`.
fn multi_line_clauses(clauses: &[Q], state: &State) -> bool {
    clauses.iter().any(|clause| match clause {
        Q::Node {
            meta,
            args: Args::List(parts),
            ..
        } => match parts.as_slice() {
            [_, block] => eol(meta, state) || multi_line_block(block),
            _ => false,
        },
        _ => false,
    })
}

/// `multi_line_block?/1`.
fn multi_line_block(block: &Q) -> bool {
    matches!(block, Q::Node { form, args: Args::List(list), .. } if is_atom(form, "__block__") && list.len() >= 2)
}

/// `clause_break_or_line/2`.
fn clause_break_or_line(clauses: &[Q], state: &State) -> Doc {
    if multi_line_clauses(clauses, state) {
        line()
    } else {
        break_(" ")
    }
}

/// `maybe_force_clauses/3`.
fn maybe_force_clauses(doc: Doc, clauses: &[Q], state: &State) -> Doc {
    if multi_line_clauses(clauses, state) {
        force_unfit(doc)
    } else {
        doc
    }
}

/// `maybe_empty_line/0`.
fn maybe_empty_line() -> Doc {
    nest(break_(""), Nesting::Reset, NestMode::Always)
}

/// `add_max_line_to_last_clause/2`: the last clause is given the line of the `end` that closes it.
fn add_max_line_to_last_clause(clauses: &[Q], max_line: i64) -> Vec<Q> {
    let mut clauses = clauses.to_vec();
    if let Some(Q::Node { meta, .. }) = clauses.last_mut() {
        let closing = Meta(vec![("line".to_string(), MetaValue::Int(max_line))]);
        meta.0
            .insert(0, ("closing".to_string(), MetaValue::Kw(closing)));
    }
    clauses
}

/// `clauses_to_algebra/4`: a list of `->` clauses, or an ordinary block.
pub fn clauses_to_algebra(quoted: &Q, min_line: i64, max_line: i64, state: State) -> (Doc, State) {
    match quoted {
        Q::List(items) if matches!(items.first(), Some(Q::Node { form, .. }) if is_atom(form, "->")) => {
            clauses_list_to_algebra(items, min_line, max_line, state)
        }
        other => {
            let (doc, state) = block_to_algebra(other, min_line, max_line, state);
            if doc == empty() {
                (empty(), state)
            } else {
                (group(doc), state)
            }
        }
    }
}

/// `clauses_to_algebra/4` for a non-empty list of `->` clauses.
fn clauses_list_to_algebra(
    clauses: &[Q],
    min_line: i64,
    max_line: i64,
    state: State,
) -> (Doc, State) {
    let clauses = add_max_line_to_last_clause(clauses, max_line);
    let (first, rest) = clauses
        .split_first()
        .expect("clauses have at least one clause");
    let (clause_doc, state) = clause_to_algebra(first, min_line, state);

    let mut state = state;
    let mut clauses_doc = clause_doc;
    for clause in rest {
        let (doc, next_state) = clause_to_algebra(clause, min_line, state);
        state = next_state;
        clauses_doc = line_between(concat(clauses_doc, maybe_empty_line()), doc);
    }

    (
        group(maybe_force_clauses(clauses_doc, &clauses, &state)),
        state,
    )
}

/// `clause_to_algebra/3`.
fn clause_to_algebra(clause: &Q, min_line: i64, state: State) -> (Doc, State) {
    let Q::Node {
        meta,
        args: Args::List(parts),
        ..
    } = clause
    else {
        unreachable!("clauses are triples")
    };
    let [args, body] = parts.as_slice() else {
        unreachable!("clauses have arguments and a body")
    };

    // () -> body
    if matches!(args, Q::List(items) if items.is_empty()) {
        let (body_doc, state) = block_to_algebra(body, line_of(meta), closing_line(meta), state);
        let doc = nest(
            glue2(string("() ->"), body_doc),
            Nesting::Level(2),
            NestMode::Always,
        );
        return (doc, state);
    }

    let nesting = state.operand_nesting;
    let state = State {
        operand_nesting: nesting + 2,
        ..state
    };
    let (args_doc, mut state) =
        clause_args_to_algebra_with_comments(args_items(args), min_line, state);
    state.operand_nesting = nesting;
    let (body_doc, state) = block_to_algebra(body, min_line, closing_line(meta), state);

    let doc = concat(ungroup_if_group(args_doc), string(" ->"));
    let doc = group(doc);
    let doc = concat(
        doc,
        nest(
            concat(break_(" "), body_doc),
            Nesting::Level(2),
            NestMode::Always,
        ),
    );
    (doc, state)
}

/// `clause_args_to_algebra/3`: the arguments of a clause, with the comments in their range.
fn clause_args_to_algebra_with_comments(args: &[Q], min_line: i64, state: State) -> (Doc, State) {
    let (args_docs, comments, state) = quoted_to_algebra_with_comments(
        &[Q::List(args.to_vec())],
        Vec::new(),
        min_line,
        MIN_LINE,
        state,
        |arg: &Q, _rest: &[Q], state: State| {
            let (doc, state) = clause_args_to_algebra(args_items(arg), state);
            ((doc, empty(), 1), state)
        },
    );
    if comments {
        (fold_line(args_docs), state)
    } else {
        (reduce_glue(args_docs), state)
    }
}

/// `clause_args_to_algebra/2`.
pub fn clause_args_to_algebra(args: &[Q], state: State) -> (Doc, State) {
    // fn a, b, c when d -> e end
    if let [Q::Node {
        form,
        meta,
        args: Args::List(when_args),
    }] = args
    {
        if is_atom(form, "when") {
            let (right, left_args) = when_args.split_last().expect("when has a right operand");
            let left_args: Vec<Q> = left_args
                .iter()
                .map(|arg| match arg {
                    // If there are any keywords, wrap them in lists
                    Q::List(keyword) if !keyword.is_empty() => {
                        Q::node("__block__", Meta::default(), vec![Q::List(keyword.clone())])
                    }
                    other => other.clone(),
                })
                .collect();
            let left = Q::Node {
                form: Box::new(Q::Tuple2(
                    Box::new(Q::Atom("special".into())),
                    Box::new(Q::Atom("clause_args".into())),
                )),
                meta: meta.clone(),
                args: Args::List(vec![Q::List(left_args)]),
            };
            return binary_op_to_algebra(
                "when",
                "when",
                meta,
                &left,
                right,
                Ctx::NoParensArg,
                state,
            );
        }
    }

    // fn () -> e end
    if args.is_empty() {
        return (string("()"), state);
    }

    // fn a, b, c -> e end
    many_args_to_algebra(args, state, |arg, st| {
        quoted_to_algebra(arg, Ctx::NoParensArg, st)
    })
}

/// `anon_fun_to_algebra/5`.
pub fn anon_fun_to_algebra(
    clauses: &[Q],
    min_line: i64,
    max_line: i64,
    state: State,
    multi_clauses_style: bool,
) -> (Doc, State) {
    let single_clause = match clauses {
        [Q::Node {
            meta,
            args: Args::List(parts),
            ..
        }] => parts
            .as_slice()
            .first()
            .zip(parts.get(1))
            .map(|(args, body)| (meta, args, body)),
        _ => None,
    };

    // fn -> block end
    if let Some((meta, Q::List(items), body)) = single_clause {
        if items.is_empty() {
            let (body_doc, state) = block_to_algebra(body, line_of(meta), max_line, state);
            let break_or_line = clause_break_or_line(clauses, &state);
            let doc = concat(string("fn ->"), break_or_line.clone());
            let doc = concat(doc, body_doc);
            let doc = nest(doc, Nesting::Level(2), NestMode::Always);
            let doc = concat(concat(doc, break_or_line), string("end"));
            let doc = group(maybe_force_clauses(doc, clauses, &state));
            return (doc, state);
        }
    }

    // fn x -> y end and fn x ->\n y\n end
    if let (Some((meta, args, body)), false) = (single_clause, multi_clauses_style) {
        let (args_doc, state) =
            clause_args_to_algebra_with_comments(args_items(args), line_of(meta), state);
        let (body_doc, state) = block_to_algebra(body, line_of(meta), max_line, state);

        let head = nest_cursor_group(concat(ungroup_if_group(args_doc), string(" ->")));
        let break_or_line = clause_break_or_line(clauses, &state);

        let doc = concat(string("fn "), head);
        let doc = concat(doc, break_or_line.clone());
        let doc = concat(doc, body_doc);
        let doc = nest(doc, Nesting::Level(2), NestMode::Always);
        let doc = concat(concat(doc, break_or_line), string("end"));
        let doc = group(maybe_force_clauses(doc, clauses, &state));
        return (doc, state);
    }

    // fn args1 -> block1 ... end
    let (clauses_doc, state) = clauses_list_to_algebra(clauses, min_line, max_line, state);
    let doc = line_between(string("fn"), clauses_doc);
    let doc = nest(doc, Nesting::Level(2), NestMode::Always);
    (force_unfit(line_between(doc, string("end"))), state)
}

/// `group(:cursor-nested doc)`: `|> nest(:cursor) |> group()`.
fn nest_cursor_group(doc: Doc) -> Doc {
    group(nest(doc, Nesting::Cursor, NestMode::Always))
}
