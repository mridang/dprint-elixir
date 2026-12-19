//! Calls: arguments, keyword lists as last argument, do/end blocks, and the remote and local
//! call clauses (formatter.ex, "Calls (local, remote and anonymous)" and the argument helpers).

use super::*;

/// A do/end block: the keyword name, the line of the keyword, the line where its body ends, and
/// the body.
pub type DoEndBlock = (String, i64, i64, Q);

/// `call_args_to_algebra/6`. Returns the document and whether it may be wrapped in parens.
pub fn call_args_to_algebra(
    args: &[Q],
    meta: &Meta,
    context: Ctx,
    parens: Parens,
    list_to_keyword: bool,
    state: State,
) -> ((Doc, State), bool) {
    if args.is_empty() {
        let (args_doc, _join, state) = args_to_algebra_with_comments(
            &[],
            meta,
            false,
            LastArgMode::None,
            Join::Break,
            state,
            |arg, state| quoted_to_algebra(arg, Ctx::ParensArg, state),
        );
        return ((surround(string("("), args_doc, string(")")), state), false);
    }

    let (rest, last) = args.split_at(args.len() - 1);
    let last = &last[0];

    if let Some(blocks) = do_end_blocks(meta, last, &state) {
        let (call_doc, state) = match rest {
            [] if parens == Parens::Required => (string("() do"), state),
            [] => (string(" do"), state),
            _ => {
                let no_parens = !matches!(parens, Parens::Required | Parens::SkipIfOnlyDoEnd);
                call_args_to_algebra_no_blocks(
                    meta,
                    rest,
                    no_parens,
                    list_to_keyword,
                    string(" do"),
                    state,
                )
            }
        };

        let (blocks_doc, state) = do_end_blocks_to_algebra(blocks, state);
        let call_doc = force_unfit(line_between(concat(call_doc, blocks_doc), string("end")));
        let wrap = matches!(context, Ctx::NoParensArg | Ctx::NoParensOneArg);
        return ((call_doc, state), wrap);
    }

    let no_parens = parens == Parens::SkipUnlessManyArgs
        && matches!(
            context,
            Ctx::Block | Ctx::Operand | Ctx::NoParensOneArg | Ctx::ParensOneArg
        );
    let (doc, state) =
        call_args_to_algebra_no_blocks(meta, args, no_parens, list_to_keyword, empty(), state);
    ((doc, state), false)
}

/// `call_args_to_algebra_no_blocks/6`.
fn call_args_to_algebra_no_blocks(
    meta: &Meta,
    args: &[Q],
    skip_parens: bool,
    list_to_keyword: bool,
    extra: Doc,
    state: State,
) -> (Doc, State) {
    let (left, right) = args.split_at(args.len() - 1);
    let (keyword, right) =
        last_arg_to_keyword(&right[0], list_to_keyword, skip_parens, &state.comments);

    let context = if left.is_empty() && !keyword {
        if skip_parens {
            Ctx::NoParensOneArg
        } else {
            Ctx::ParensOneArg
        }
    } else if skip_parens {
        Ctx::NoParensArg
    } else {
        Ctx::ParensArg
    };

    // `right` is the keyword list when keyword, otherwise the single last argument
    let right_items: Vec<Q> = match &right {
        Right::Keyword(items) => items.clone(),
        Right::Single(arg) => vec![(*arg).clone()],
    };
    let mut all_args: Vec<Q> = left.to_vec();
    all_args.extend(right_items.iter().cloned());

    let many_eol = all_args.len() >= 2 && eol(meta, &state);
    let no_generators = no_generators(&all_args);
    let fun = |arg: &Q, state: State| quoted_to_algebra(arg, context, state);

    let (args_doc, next_break_fits, state) = if !left.is_empty() && keyword && no_generators {
        let join = if force_args(left) || many_eol {
            Join::Line
        } else {
            Join::Break
        };
        let mut left_meta = meta.clone();
        left_meta.delete("closing");
        let (left_doc, _join, state) = args_to_algebra_with_comments(
            left,
            &left_meta,
            skip_parens,
            LastArgMode::ForceComma,
            join,
            state,
            fun,
        );

        let join = if force_args(&right_items) || force_args(&all_args) || many_eol {
            Join::Line
        } else {
            Join::Break
        };
        let (right_doc, _join, state) = args_to_algebra_with_comments(
            &right_items,
            meta,
            false,
            LastArgMode::None,
            join,
            state,
            fun,
        );

        let right_doc = concat(join_doc(join), right_doc);

        let args_doc = if skip_parens {
            nest(
                concat(left_doc, group_with(right_doc, GroupMode::Optimistic)),
                Nesting::Cursor,
                NestMode::Break,
            )
        } else {
            let right_doc = group_with(
                concat(
                    concat(
                        nest(right_doc, Nesting::Level(2), NestMode::Break),
                        break_(""),
                    ),
                    string(")"),
                ),
                GroupMode::Optimistic,
            );
            concat(
                nest(left_doc, Nesting::Level(2), NestMode::Break),
                right_doc,
            )
        };

        (args_doc, true, state)
    } else {
        let join = if force_args(&all_args) || many_eol {
            Join::Line
        } else {
            Join::Break
        };
        let next_break_fits = join == Join::Break && next_break_fits_single(&right, &state);
        let last_arg_mode = if next_break_fits {
            LastArgMode::NextBreakFits
        } else {
            LastArgMode::None
        };

        let (args_doc, _join, state) = args_to_algebra_with_comments(
            &all_args,
            meta,
            skip_parens,
            last_arg_mode,
            join,
            state,
            fun,
        );

        // If we have a single argument, then we won't have an option to break
        // before the "extra" part, so we ungroup it and build it later.
        let args_doc = ungroup_if_group(args_doc);

        let args_doc = if skip_parens {
            nest(args_doc, Nesting::Cursor, NestMode::Break)
        } else {
            concat(
                nest(args_doc, Nesting::Level(2), NestMode::Break),
                concat(break_(""), string(")")),
            )
        };

        (args_doc, next_break_fits, state)
    };

    let doc = if !left.is_empty() && keyword && skip_parens && no_generators {
        concat(
            nest(
                concat(string(" "), args_doc),
                Nesting::Level(2),
                NestMode::Always,
            ),
            extra,
        )
    } else if skip_parens {
        concat(concat(string(" "), args_doc), extra)
    } else {
        concat(
            concat(
                nest(
                    concat(string("("), break_("")),
                    Nesting::Level(2),
                    NestMode::Break,
                ),
                args_doc,
            ),
            extra,
        )
    };

    if next_break_fits {
        (group_with(doc, GroupMode::Pessimistic), state)
    } else {
        (group(doc), state)
    }
}

/// The right-most argument of a call: a keyword list (its pairs) or one argument.
enum Right<'a> {
    Keyword(Vec<Q>),
    Single(&'a Q),
}

/// `last_arg_to_keyword/4`.
fn last_arg_to_keyword<'a>(
    arg: &'a Q,
    list_to_keyword: bool,
    skip_parens: bool,
    comments: &[FComment],
) -> (bool, Right<'a>) {
    // A literal list is a keyword or (... -> ...)
    if let Q::List(items) = arg {
        if !items.is_empty() && keyword(items) {
            return (true, Right::Keyword(items.clone()));
        }
    }

    // This is a list of tuples, it can be converted to keywords.
    if let Q::Node {
        meta,
        form,
        args: Args::List(list),
    } = arg
    {
        if is_atom(form, "__block__") && list_to_keyword {
            if let [Q::List(items)] = list.as_slice() {
                if !items.is_empty() {
                    if !keyword(items) {
                        return (false, Right::Single(arg));
                    }
                    if skip_parens && comment_before_first_key(meta, &items[0], comments) {
                        return (false, Right::Single(arg));
                    }
                    return (true, Right::Keyword(items.clone()));
                }
            }
        }
    }

    // Otherwise we don't have a keyword.
    (false, Right::Single(arg))
}

/// The first comment after the list's line is written before the first key of the keyword list.
fn comment_before_first_key(meta: &Meta, first: &Q, comments: &[FComment]) -> bool {
    let Q::Tuple2(key, _) = first else {
        unreachable!("keyword lists hold pairs")
    };
    let Q::Node { meta: key_meta, .. } = key.as_ref() else {
        unreachable!("keyword keys are triples")
    };
    let block_line = line_of(meta);
    let first_line = line_of(key_meta);
    match comments.iter().find(|comment| comment.line > block_line) {
        Some(comment) => comment.line <= first_line,
        None => false,
    }
}

/// `next_break_fits?/2` for a single last argument (the keyword case is never a break-fit).
fn next_break_fits_single(right: &Right, state: &State) -> bool {
    match right {
        Right::Single(arg) => next_break_fits(arg, state),
        Right::Keyword(_) => false,
    }
}

/// `no_generators?/1`.
fn no_generators(args: &[Q]) -> bool {
    !args.iter().any(|arg| matches!(arg, Q::Node { form, args: Args::List(list), .. } if is_atom(form, "<-") && list.len() == 2))
}

/// `do_end_blocks/3`: the sections of a do/end block with the line where each one ends.
fn do_end_blocks(meta: &Meta, last: &Q, state: &State) -> Option<Vec<DoEndBlock>> {
    let Q::List(blocks) = last else { return None };
    let first_is_do =
        matches!(blocks.first(), Some(Q::Tuple2(key, _)) if literal_key(key) == Some("do"));
    if !first_is_do {
        return None;
    }
    let rest = &blocks[1..];
    if meta.kw("do").is_some() || can_force_do_end_blocks(rest, state) {
        let sections: Vec<(String, i64, Q)> = blocks
            .iter()
            .map(|block| match block {
                Q::Tuple2(key, value) => match key.as_ref() {
                    Q::Node {
                        meta,
                        args: Args::List(list),
                        ..
                    } => (
                        list.first()
                            .and_then(Q::atom_name)
                            .unwrap_or_default()
                            .to_string(),
                        line_of(meta),
                        (**value).clone(),
                    ),
                    _ => unreachable!("do-end keys are literal atoms"),
                },
                _ => unreachable!("do-end blocks are key/value pairs"),
            })
            .collect();
        let end = end_line(meta);
        let ends: Vec<i64> = sections
            .iter()
            .skip(1)
            .map(|(_, line, _)| *line)
            .chain(std::iter::once(end))
            .collect();
        Some(
            sections
                .into_iter()
                .zip(ends)
                .map(|((name, line, value), end_line)| (name, line, end_line, value))
                .collect(),
        )
    } else {
        None
    }
}

/// The atom of a literal key `{:__block__, _, [atom]}`.
fn literal_key(key: &Q) -> Option<&str> {
    match key {
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if is_atom(form, "__block__") => match list.as_slice() {
            [Q::Atom(atom)] => Some(atom.as_str()),
            _ => None,
        },
        _ => None,
    }
}

/// `can_force_do_end_blocks?/2`.
fn can_force_do_end_blocks(rest: &[Q], state: &State) -> bool {
    state.force_do_end_blocks
        && rest.iter().all(|block| match block {
            Q::Tuple2(key, _) => matches!(
                literal_key(key),
                Some("rescue" | "catch" | "else" | "after")
            ),
            _ => false,
        })
}

/// `do_end_blocks_to_algebra/2`.
fn do_end_blocks_to_algebra(blocks: Vec<DoEndBlock>, state: State) -> (Doc, State) {
    let mut blocks = blocks.into_iter();
    let (_, line, end_line, value) = blocks.next().expect("a do-end block list starts with do");
    let (mut acc, mut state) = do_end_block_to_algebra(empty(), line, end_line, &value, state);
    for (key, line, end_line, value) in blocks {
        let (doc, next_state) =
            do_end_block_to_algebra(string(&key), line, end_line, &value, state);
        state = next_state;
        acc = line_between(acc, doc);
    }
    (acc, state)
}

/// `do_end_block_to_algebra/5`.
fn do_end_block_to_algebra(
    key_doc: Doc,
    line: i64,
    end_line: i64,
    value: &Q,
    state: State,
) -> (Doc, State) {
    let (value_doc, state) = clauses_to_algebra(value, line, end_line, state);
    if value_doc == empty() {
        (key_doc, state)
    } else {
        (
            nest(
                line_between(key_doc, value_doc),
                Nesting::Level(2),
                NestMode::Always,
            ),
            state,
        )
    }
}

/// `args_to_algebra_with_comments/7`: the comments within the lines of the arguments are kept.
#[allow(clippy::too_many_arguments)]
pub fn args_to_algebra_with_comments(
    args: &[Q],
    meta: &Meta,
    skip_parens: bool,
    last_arg_mode: LastArgMode,
    join: Join,
    state: State,
    mut fun: impl FnMut(&Q, State) -> (Doc, State),
) -> (Doc, Join, State) {
    let min_line = line_of(meta);
    let max_line = closing_line(meta);

    let mut arg_to_algebra = |arg: &Q, rest: &[Q], st: State| -> (Item, State) {
        let (doc, st) = fun(arg, st);
        let doc = if !rest.is_empty() {
            concat_to_last_group(doc, ",")
        } else {
            match last_arg_mode {
                LastArgMode::ForceComma => concat_to_last_group(doc, ","),
                LastArgMode::NextBreakFits => {
                    group_with(ungroup_if_group(doc), GroupMode::Optimistic)
                }
                LastArgMode::None => doc,
            }
        };
        ((doc, empty(), 1), st)
    };

    // If skipping parens, we cannot extract the comments of the first
    // argument as there is no place to move them to, so we handle it now.
    let (args, acc, state) = match args.split_first() {
        Some((head, tail)) if skip_parens => {
            let (triplet, next) = arg_to_algebra(head, tail, state);
            (tail, vec![triplet], next)
        }
        _ => (args, Vec::new(), state),
    };

    let (args_docs, comments, state) =
        quoted_to_algebra_with_comments(args, acc, min_line, max_line, state, arg_to_algebra);

    if args_docs.is_empty() {
        (empty(), Join::Empty, state)
    } else if join == Join::Line || comments {
        (force_unfit(fold_line(args_docs)), Join::Line, state)
    } else if join == Join::Break {
        (reduce_glue(args_docs), Join::Break, state)
    } else {
        (reduce_flex_glue(args_docs), Join::FlexBreak, state)
    }
}

/// `remote_to_algebra/3`.
pub fn remote_to_algebra(quoted: &Q, context: Ctx, state: State) -> (Doc, State) {
    let Q::Node { form, meta, args } = quoted else {
        unreachable!("remote calls are triples")
    };
    let Args::List(list) = args else {
        // {target, meta, args} with args not a list is not a call
        return (string(&format!("{quoted:?}")), state);
    };

    if let Some((target, fun)) = remote_parts(form) {
        // expression.{arguments}
        if is_atom(fun, "{}") {
            let (target_doc, state) = remote_target_to_algebra(target, state);
            let (call_doc, state) = tuple_to_algebra(meta, list, Join::Break, state);
            return (concat(concat(target_doc, string(".")), call_doc), state);
        }

        // Mod.function(), var.function, expression.function(arguments)
        if let Q::Atom(fun_name) = fun {
            let (target_doc, state) = remote_target_to_algebra(target, state);
            let fun_doc = colored(string(&inspect_remote_call(fun_name)), "call", &state);
            let remote_doc = concat(concat(target_doc, string(".")), fun_doc);

            if list.is_empty() && !remote_target_is_a_module(target) && meta.kw("closing").is_none()
            {
                return (remote_doc, state);
            }
            let ((call_doc, state), wrap) =
                call_args_to_algebra(list, meta, context, Parens::SkipIfDoEnd, true, state);
            let doc = concat(remote_doc, call_doc);
            return (if wrap { wrap_in_parens(doc) } else { doc }, state);
        }

        // expression.(arguments)
    }

    // expression.(arguments): {{:., _, [target]}, meta, args}
    if let Q::Node {
        form: dot,
        args: Args::List(dot_args),
        ..
    } = form.as_ref()
    {
        if is_atom(dot, ".") && dot_args.len() == 1 {
            let (target_doc, state) = remote_target_to_algebra(&dot_args[0], state);
            let ((call_doc, state), wrap) =
                call_args_to_algebra(list, meta, context, Parens::SkipIfDoEnd, true, state);
            let doc = concat(concat(target_doc, string(".")), call_doc);
            return (if wrap { wrap_in_parens(doc) } else { doc }, state);
        }
    }

    // call(call)(arguments)
    let (target_doc, state) = quoted_to_algebra(form, Ctx::NoParensArg, state);
    let ((call_doc, state), wrap) =
        call_args_to_algebra(list, meta, context, Parens::Required, true, state);
    let doc = concat(target_doc, call_doc);
    (if wrap { wrap_in_parens(doc) } else { doc }, state)
}

/// `remote_target_is_a_module?/1`.
fn remote_target_is_a_module(target: &Q) -> bool {
    match target {
        Q::Node {
            form,
            args: Args::Context(_),
            ..
        } => is_atom(form, "__MODULE__"),
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } => {
            (is_atom(form, "__block__") && matches!(list.as_slice(), [Q::Atom(_)]))
                || is_atom(form, "__aliases__")
        }
        _ => false,
    }
}

/// `remote_target_to_algebra/2`.
pub fn remote_target_to_algebra(quoted: &Q, state: State) -> (Doc, State) {
    if let Q::Node {
        form,
        args: Args::List(list),
        ..
    } = quoted
    {
        if is_atom(form, "fn") && !list.is_empty() {
            // This change is not semantically required but for beautification.
            let (doc, state) = quoted_to_algebra(quoted, Ctx::NoParensArg, state);
            return (wrap_in_parens(doc), state);
        }
    }
    quoted_to_algebra_with_parens_if_operator(quoted, Ctx::NoParensArg, state)
}

/// `local_to_algebra/5`.
pub fn local_to_algebra(
    fun: &str,
    meta: &Meta,
    args: &[Q],
    context: Ctx,
    state: State,
) -> (Doc, State) {
    let skip_parens = if meta.kw("closing").is_some() {
        Parens::SkipIfOnlyDoEnd
    } else if local_without_parens(fun, args.len(), &state.locals_without_parens) {
        Parens::SkipUnlessManyArgs
    } else {
        Parens::SkipIfDoEnd
    };

    let ((call_doc, state), wrap) =
        call_args_to_algebra(args, meta, context, skip_parens, true, state);
    let doc = concat(colored(string(fun), "call", &state), call_doc);
    (if wrap { wrap_in_parens(doc) } else { doc }, state)
}

/// `concat_to_last_group/2`: appends to the last group of a doc, otherwise to the doc.
pub fn concat_to_last_group(doc: Doc, suffix: &str) -> Doc {
    match doc {
        Doc::Group(inner, mode) => Doc::Group(Box::new(concat(*inner, string(suffix))), mode),
        Doc::Cons(left, right) => Doc::Cons(left, Box::new(concat_to_last_group(*right, suffix))),
        other => concat(other, string(suffix)),
    }
}

/// `ungroup_if_group/1`.
pub fn ungroup_if_group(doc: Doc) -> Doc {
    match doc {
        Doc::Group(inner, _) => *inner,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use crate::format::format_string;

    #[test]
    fn keyword_tail_of_no_parens_call_stays_on_one_line_when_it_fits() {
        let got = format_string("def foo(bar)\n    when bar, do: :ok\n", 98).unwrap();
        assert_eq!(got, "def foo(bar)\n    when bar, do: :ok");
    }

    #[test]
    fn anonymous_call_with_a_do_block_drops_its_parens() {
        let got = format_string("casefun.(conn) do\n  1\nend\n", 98).unwrap();
        assert_eq!(got, "casefun. conn do\n  1\nend");
    }

    #[test]
    fn comma_after_a_call_argument_stays_in_the_argument_group() {
        let got = format_string("import foo(abc, cde), :next\n", 20).unwrap();
        assert_eq!(
            got,
            "import foo(\n         abc,\n         cde\n       ),\n       :next"
        );
    }
}
