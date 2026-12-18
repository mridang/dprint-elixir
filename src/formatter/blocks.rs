//! Blocks, anonymous functions, paren functions and clauses (formatter.ex, "Blocks",
//! "Anonymous functions", "Type functions", "Clauses").

use super::*;

/// `block_to_algebra/2`.
pub fn block_to_algebra(quoted: &Q, state: State) -> (Doc, State) {
    match quoted {
        // [{:->, _, _} | _] = paren_fun
        Q::List(clauses) if matches!(clauses.first(), Some(Q::Node { form, .. }) if is_atom(form, "->")) => {
            paren_fun_to_algebra(clauses, state)
        }
        Q::Node { form, meta, args: Args::List(list) } if is_atom(form, "__block__") => match list.as_slice() {
            // {:__block__, meta, []}
            [] => {
                let (doc, state) = block_args_to_algebra(&[], formatted_trailing_comments(meta), state);
                prepend_block_comments(doc, state, meta)
            }
            // {:__block__, meta, [_, _ | _] = args}
            [_, _, ..] => {
                let (doc, state) = block_args_to_algebra(list, formatted_trailing_comments(meta), state);
                prepend_block_comments(doc, state, meta)
            }
            // {:__block__, meta, [_]} = block
            [arg] => {
                let mut meta = meta.clone();
                let trailing_comments = meta.comments("trailing_comments").cloned().unwrap_or_default();
                meta.delete("trailing_comments");
                if !trailing_comments.is_empty() {
                    let block = Q::node("__block__", meta, vec![arg.clone()]);
                    let (doc, state) = quoted_to_algebra(&block, Ctx::Block, state);
                    (append_comments(doc, trailing_comments), state)
                } else {
                    block_args_to_algebra(std::slice::from_ref(quoted), Vec::new(), state)
                }
            }
            _ => block_args_to_algebra(std::slice::from_ref(quoted), Vec::new(), state),
        },
        _ => block_args_to_algebra(std::slice::from_ref(quoted), Vec::new(), state),
    }
}

/// `block_args_to_algebra/3`.
fn block_args_to_algebra(args: &[Q], trailing_comments: Vec<FComment>, state: State) -> (Doc, State) {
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
        quoted_to_algebra_with_comments(args.to_vec(), Vec::new(), trailing_comments, state, fun);

    match args_docs.len() {
        0 => (empty(), state),
        1 => (args_docs.into_iter().next().unwrap_or_else(empty), state),
        _ => (force_unfit(fold_line(args_docs)), state),
    }
}

/// `prepend_block_comments/2`.
fn prepend_block_comments(doc: Doc, state: State, meta: &Meta) -> (Doc, State) {
    let comments = format_comments(meta.comments("leading_comments").map(Vec::as_slice).unwrap_or(&[]), Position::Leading);
    (prepend_comments(doc, comments), state)
}

/// `paren_fun_to_algebra/2`.
pub fn paren_fun_to_algebra(clauses: &[Q], state: State) -> (Doc, State) {
    // Comments in the arguments are only kept next to them when the
    // clause starts on its own line, and trailing comments in the body
    // must be followed by a newline before the closing paren
    if let [Q::Node { args: Args::List(parts), .. }] = clauses {
        if let [args, body] = parts.as_slice() {
            let (_leading, trailing, _body) = pop_comments_raw(body, false, true);
            if has_comments(args) || !trailing.is_empty() {
                return paren_clauses_to_algebra(clauses, state);
            }
            return single_paren_fun_to_algebra(clauses, state);
        }
    }
    paren_clauses_to_algebra(clauses, state)
}

/// `single_paren_fun_to_algebra/2`.
fn single_paren_fun_to_algebra(clauses: &[Q], state: State) -> (Doc, State) {
    let [Q::Node { args: Args::List(parts), .. }] = clauses else {
        unreachable!("single paren functions have one clause")
    };
    let [args, body] = parts.as_slice() else { unreachable!("clauses have arguments and a body") };

    // (-> block)
    if matches!(args, Q::List(items) if items.is_empty()) {
        let (body_doc, state) = block_to_algebra(body, state);
        let doc = concat(string("(-> "), nest(body_doc, Nesting::Cursor, NestMode::Always));
        let doc = maybe_force_clauses(concat(doc, string(")")), clauses, &state);
        return (group(doc), state);
    }

    // (x -> y) and (x ->\n y)
    let (args_doc, state) = clause_args_to_algebra_with_comments(args_items(args), state);
    let (body_doc, state) = block_to_algebra(body, state);
    let break_or_line = clause_break_or_line(clauses, &state);

    let doc = concat(ungroup_if_group(args_doc), string(" ->"));
    let doc = group(doc);
    let doc = concat(doc, nest(concat(concat(break_or_line, body_doc), empty()), Nesting::Level(2), NestMode::Always));
    let doc = wrap_in_parens(doc);
    let doc = maybe_force_clauses(doc, clauses, &state);
    (group(doc), state)
}

/// `paren_clauses_to_algebra/2`.
fn paren_clauses_to_algebra(clauses: &[Q], state: State) -> (Doc, State) {
    let (clauses_doc, state) = clauses_list_to_algebra(clauses, state);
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
        Q::Node { meta, args: Args::List(parts), .. } => match parts.as_slice() {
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
    if multi_line_clauses(clauses, state) { line() } else { break_(" ") }
}

/// `maybe_force_clauses/3`.
fn maybe_force_clauses(doc: Doc, clauses: &[Q], state: &State) -> Doc {
    if multi_line_clauses(clauses, state) { force_unfit(doc) } else { doc }
}

/// `maybe_empty_line/0`.
fn maybe_empty_line() -> Doc {
    nest(break_(""), Nesting::Reset, NestMode::Always)
}

/// `clauses_to_algebra/2` for a block that is either clauses or an ordinary block.
pub fn clauses_to_algebra(quoted: &Q, state: State) -> (Doc, State) {
    match quoted {
        Q::List(items) if matches!(items.first(), Some(Q::Node { form, .. }) if is_atom(form, "->")) => {
            clauses_list_to_algebra(items, state)
        }
        other => {
            let (doc, state) = block_to_algebra(other, state);
            if doc == empty() { (empty(), state) } else { (group(doc), state) }
        }
    }
}

/// `clauses_to_algebra/2` for a non-empty list of `->` clauses.
fn clauses_list_to_algebra(clauses: &[Q], state: State) -> (Doc, State) {
    let (first, rest) = clauses.split_first().expect("clauses have at least one clause");
    let (clause_doc, state) = clause_to_algebra(first, state);

    let mut state = state;
    let mut clauses_doc = clause_doc;
    for clause in rest {
        let (doc, next_state) = clause_to_algebra(clause, state);
        state = next_state;
        clauses_doc = line_between(concat(clauses_doc, maybe_empty_line()), doc);
    }

    (group(maybe_force_clauses(clauses_doc, clauses, &state)), state)
}

/// `clause_to_algebra/2`.
fn clause_to_algebra(clause: &Q, state: State) -> (Doc, State) {
    match clause {
        Q::Node { form, meta, args } if meta.comments("leading_comments").is_some() => {
            let comments = meta.comments("leading_comments").cloned().unwrap_or_default();
            let mut meta = meta.clone();
            meta.delete("leading_comments");
            let clause = Q::Node { form: form.clone(), meta, args: args.clone() };
            let (doc, state) = clause_to_algebra_without_comments(&clause, state);
            (prepend_comments(doc, format_comments(&comments, Position::Leading)), state)
        }
        other => clause_to_algebra_without_comments(other, state),
    }
}

/// `clause_to_algebra_without_comments/2`.
fn clause_to_algebra_without_comments(clause: &Q, state: State) -> (Doc, State) {
    let Q::Node { args: Args::List(parts), .. } = clause else {
        unreachable!("clauses are triples")
    };
    let [args, body] = parts.as_slice() else { unreachable!("clauses have arguments and a body") };

    // () -> body
    if matches!(args, Q::List(items) if items.is_empty()) {
        let (body_doc, state) = block_to_algebra(body, state);
        let doc = nest(glue2(string("() ->"), body_doc), Nesting::Level(2), NestMode::Always);
        return (doc, state);
    }

    let nesting = state.operand_nesting;
    let mut state = State { operand_nesting: nesting + 2, ..state };
    let (args_doc, mut state) = clause_args_to_algebra_with_comments(args_items(args), state);
    state.operand_nesting = nesting;
    let (body_doc, state) = block_to_algebra(body, state);

    let doc = concat(ungroup_if_group(args_doc), string(" ->"));
    let doc = group(doc);
    let doc = concat(doc, nest(concat(break_(" "), body_doc), Nesting::Level(2), NestMode::Always));
    (doc, state)
}

/// `clause_args_to_algebra_with_comments/2`.
fn clause_args_to_algebra_with_comments(args: &[Q], state: State) -> (Doc, State) {
    let (args_docs, comments, state) = quoted_to_algebra_with_comments(
        vec![Q::List(args.to_vec())],
        Vec::new(),
        Vec::new(),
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
    if let [Q::Node { form, meta, args: Args::List(when_args) }] = args {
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
                form: Box::new(Q::Tuple2(Box::new(Q::Atom("special".into())), Box::new(Q::Atom("clause_args".into())))),
                meta: meta.clone(),
                args: Args::List(vec![Q::List(left_args)]),
            };
            return binary_op_to_algebra("when", "when", meta, &left, right, Ctx::NoParensArg, state);
        }
    }

    // fn () -> e end
    if args.is_empty() {
        return (string("()"), state);
    }

    // fn a, b, c -> e end
    many_args_to_algebra(args, state, |arg, st| quoted_to_algebra(arg, Ctx::NoParensArg, st))
}

/// `anon_fun_to_algebra/3`.
pub fn anon_fun_to_algebra(clauses: &[Q], state: State, multi_clauses_style: bool) -> (Doc, State) {
    if let [clause @ Q::Node { meta, args: Args::List(parts), .. }] = clauses {
        // Comments in the arguments are only kept next to them
        // when the clause starts on its own line
        let fun_args = parts.first().cloned().unwrap_or(Q::List(Vec::new()));
        let multi = multi_clauses_style || has_comments(&fun_args);
        if let Some(comments) = meta.comments("leading_comments").cloned() {
            let Q::Node { form, args, .. } = clause else { unreachable!() };
            let mut meta = meta.clone();
            meta.delete("leading_comments");
            let clause = vec![Q::Node { form: form.clone(), meta, args: args.clone() }];
            let (doc, state) = anon_fun_to_algebra_without_comments(&clause, state, multi);
            return (prepend_comments(doc, format_comments(&comments, Position::Leading)), state);
        }
        return anon_fun_to_algebra_without_comments(clauses, state, multi);
    }
    anon_fun_to_algebra_without_comments(clauses, state, multi_clauses_style)
}

/// `anon_fun_to_algebra_without_comments/3`.
fn anon_fun_to_algebra_without_comments(clauses: &[Q], state: State, multi_clauses_style: bool) -> (Doc, State) {
    let single_clause = match clauses {
        [Q::Node { args: Args::List(parts), .. }] => parts.as_slice().first().zip(parts.get(1)),
        _ => None,
    };

    // fn -> block end
    if let Some((Q::List(items), body)) = single_clause {
        if items.is_empty() {
            let (body_doc, state) = block_to_algebra(body, state);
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
    if let (Some((args, body)), false) = (single_clause, multi_clauses_style) {
        let (args_doc, state) = clause_args_to_algebra_with_comments(args_items(args), state);
        let (body_doc, state) = block_to_algebra(body, state);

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
    let (clauses_doc, state) = clauses_list_to_algebra(clauses, state);
    let doc = line_between(string("fn"), clauses_doc);
    let doc = nest(doc, Nesting::Level(2), NestMode::Always);
    (force_unfit(line_between(doc, string("end"))), state)
}

/// `group(:cursor-nested doc)`: `|> nest(:cursor) |> group()`.
fn nest_cursor_group(doc: Doc) -> Doc {
    group(nest(doc, Nesting::Cursor, NestMode::Always))
}
