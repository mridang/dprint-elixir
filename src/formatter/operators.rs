//! Operators: `binary_op_to_algebra`, `binary_operand_to_algebra`, `unary_op_to_algebra`,
//! module attributes and the capture operator (formatter.ex, "Operators" to "Capture operator").

use super::*;

/// Associativity of an operator, as in `Code.Identifier.binary_op/1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Assoc {
    Left,
    Right,
    NonAssociative,
}

/// `Code.Identifier.unary_op/1`.
pub fn unary_op_info(op: &str) -> Option<(Assoc, u32)> {
    match op {
        "&" | "..." => Some((Assoc::NonAssociative, 90)),
        "!" | "^" | "not" | "+" | "-" | "~~~" => Some((Assoc::NonAssociative, 300)),
        "@" => Some((Assoc::NonAssociative, 320)),
        _ => None,
    }
}

/// `Code.Identifier.binary_op/1`.
pub fn identifier_binary_op(op: &str) -> Option<(Assoc, u32)> {
    use Assoc::*;
    Some(match op {
        "<-" | "\\\\" => (Left, 40),
        "when" => (Right, 50),
        "::" => (Right, 60),
        "|" => (Right, 70),
        "=" => (Right, 100),
        "||" | "|||" | "or" => (Left, 120),
        "&&" | "&&&" | "and" => (Left, 130),
        "==" | "!=" | "=~" | "===" | "!==" => (Left, 140),
        "<" | "<=" | ">=" | ">" => (Left, 150),
        "|>" | "<<<" | ">>>" | "<~" | "~>" | "<<~" | "~>>" | "<~>" | "<|>" => (Left, 160),
        "in" => (Left, 170),
        "^^^" => (Left, 180),
        "++" | "--" | ".." | "<>" | "+++" | "---" => (Right, 200),
        "+" | "-" => (Left, 210),
        "*" | "/" => (Left, 220),
        "**" => (Left, 230),
        "." => (Left, 310),
        _ => return None,
    })
}

/// `augmented_binary_op/1`: the binary operator table, plus `//` for `..//`.
pub fn augmented_binary_op(op: &str) -> Option<(Assoc, u32)> {
    if op == "//" {
        return Some((Assoc::Right, 190));
    }
    identifier_binary_op(op)
}

/// `@pipeline_operators`.
pub const PIPELINE_OPERATORS: &[&str] = &["|>", "~>>", "<<~", "~>", "<~", "<~>", "<|>"];
/// `@right_new_line_before_binary_operators`.
pub const RIGHT_NEW_LINE_BEFORE_BINARY_OPERATORS: &[&str] = &["|", "when"];
/// `@required_parens_logical_binary_operands`.
pub const REQUIRED_PARENS_LOGICAL_BINARY_OPERANDS: &[&str] =
    &["|||", "||", "or", "&&&", "&&", "and"];
/// `@next_break_fits_operators`.
pub const NEXT_BREAK_FITS_OPERATORS: &[&str] = &[
    "<-", "==", "!=", "=~", "===", "!==", "<", ">", "<=", ">=", "=", "::",
];
/// `@required_parens_even_when_parent`.
pub const REQUIRED_PARENS_EVEN_WHEN_PARENT: &[&str] = &["--", "---"];
/// `@required_parens_on_binary_operands`.
pub const REQUIRED_PARENS_ON_BINARY_OPERANDS: &[&str] = &[
    "<<<", ">>>", "|>", "<~", "~>", "<<~", "~>>", "<~>", "<|>", "in", "^^^", "//", "++", "--",
    "+++", "---", "<>", "..",
];
/// `@no_space_binary_operators`.
pub const NO_SPACE_BINARY_OPERATORS: &[&str] = &["..", "//"];
/// `@no_newline_binary_operators`.
pub const NO_NEWLINE_BINARY_OPERATORS: &[&str] = &["\\\\", "in"];
/// `@ampersand_prec`.
pub const AMPERSAND_PREC: u32 = 90;

/// The kind of an operand: the root of a chain, its left or right side, or a pipeline operator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperandKind {
    Root,
    Left,
    Right,
    /// A pipeline operator, such as `|>`, that the operand follows.
    Op(String),
}

/// An operand of an operator chain, with the context it is formatted in.
#[derive(Debug, Clone)]
pub struct Operand {
    pub kind: OperandKind,
    pub context: Ctx,
    pub arg: Q,
}

/// `binary_op_to_algebra/7`, which uses `state.operand_nesting`.
pub fn binary_op_to_algebra(
    op: &str,
    op_string: &str,
    meta: &Meta,
    left_arg: &Q,
    right_arg: &Q,
    context: Ctx,
    state: State,
) -> (Doc, State) {
    let nesting = state.operand_nesting;
    binary_op_to_algebra_nesting(
        op, op_string, meta, left_arg, right_arg, context, state, nesting,
    )
}

/// `binary_op_to_algebra/8`.
#[allow(clippy::too_many_arguments)]
fn binary_op_to_algebra_nesting(
    op: &str,
    op_string: &str,
    meta: &Meta,
    left_arg: &Q,
    right_arg: &Q,
    context: Ctx,
    state: State,
    nesting: usize,
) -> (Doc, State) {
    // The division operator as a variable can only be written as //right,
    // as in &//2, which is wrapped in parens as it may otherwise be read
    // as part of the previous operator
    if op == "/" {
        if let Q::Node {
            form,
            args: Args::Context(_),
            ..
        } = left_arg
        {
            if is_atom(form, "/") {
                let (doc, state) = unary_op_to_algebra("//", right_arg, context, state);
                return (wrap_in_parens(doc), state);
            }
        }
    }

    if RIGHT_NEW_LINE_BEFORE_BINARY_OPERATORS.contains(&op) {
        return binary_op_right_new_line(op, op_string, meta, left_arg, right_arg, context, state);
    }

    if PIPELINE_OPERATORS.contains(&op) {
        return binary_op_pipeline(op, meta, left_arg, right_arg, context, state);
    }

    // (! left) in right and (not left) in right
    if op == "in" && op_string == "in" {
        if let Q::Node {
            form,
            args: Args::List(inner),
            ..
        } = left_arg
        {
            if (is_atom(form, "not") || is_atom(form, "!")) && inner.len() == 1 {
                let wrapped = Q::node("__block__", Meta::default(), vec![left_arg.clone()]);
                return binary_op_to_algebra_nesting(
                    op, op_string, meta, &wrapped, right_arg, context, state, nesting,
                );
            }
        }
    }

    binary_op_default(
        op, op_string, meta, left_arg, right_arg, context, state, nesting,
    )
}

/// The clause for `|` and `when`: right associative operators that start on a new line.
fn binary_op_right_new_line(
    op: &str,
    op_string: &str,
    meta: &Meta,
    left_arg: &Q,
    right_arg: &Q,
    context: Ctx,
    state: State,
) -> (Doc, State) {
    let op_info = augmented_binary_op(op).expect("right new line operators are in the table");
    let op_string = format!("{op_string} ");
    let left_context = left_op_context(context);
    let right_context = right_op_context(context);

    let min_line = match left_arg {
        Q::Node {
            meta: left_meta, ..
        } => line_of(left_meta),
        _ => line_of(meta),
    };
    let mut operands = vec![Operand {
        kind: OperandKind::Root,
        context: left_context,
        arg: left_arg.clone(),
    }];
    let max_line = unwrap_right(right_arg, op, meta, right_context, &mut operands);

    let (doc, state) = operand_to_algebra_with_comments(
        operands,
        meta,
        min_line,
        max_line,
        context,
        state,
        |operand, _rest, state| {
            if operand.kind == OperandKind::Root {
                let (doc, state) = binary_operand_to_algebra(
                    &operand.arg,
                    operand.context,
                    state,
                    op,
                    op_info,
                    OperandKind::Left,
                    2,
                );
                ((doc, empty(), 1), state)
            } else {
                let (doc, state) = binary_operand_to_algebra(
                    &operand.arg,
                    operand.context,
                    state,
                    op,
                    op_info,
                    operand.kind.clone(),
                    0,
                );
                let doc = force_keyword(nest_by_length(doc, &op_string), &operand.arg);
                ((concat(string(&op_string), doc), empty(), 1), state)
            }
        },
    );

    if matches!(right_arg, Q::List(items) if keyword(items))
        && matches!(context, Ctx::ParensArg | Ctx::NoParensArg)
    {
        (wrap_in_parens(doc), state)
    } else {
        (doc, state)
    }
}

/// The clause for the pipeline operators, which start on the next line when broken.
fn binary_op_pipeline(
    op: &str,
    meta: &Meta,
    left_arg: &Q,
    right_arg: &Q,
    context: Ctx,
    state: State,
) -> (Doc, State) {
    let op_info = augmented_binary_op(op).expect("pipeline operators are in the table");
    let left_context = left_op_context(context);
    let right_context = right_op_context(context);

    let (mut pipes, min_line) = unwrap_pipes(left_arg, meta, left_context);
    pipes.push(Operand {
        kind: OperandKind::Op(op.to_string()),
        context: right_context,
        arg: right_arg.clone(),
    });
    let max_line = line_of(meta);

    operand_to_algebra_with_comments(
        pipes,
        meta,
        min_line,
        max_line,
        context,
        state,
        |operand, _rest, state| match &operand.kind {
            OperandKind::Root => {
                let (doc, state) = binary_operand_to_algebra(
                    &operand.arg,
                    operand.context,
                    state,
                    op,
                    op_info,
                    OperandKind::Left,
                    2,
                );
                ((doc, empty(), 1), state)
            }
            OperandKind::Op(kind) => {
                let op_string = format!("{kind} ");
                let kind_info =
                    augmented_binary_op(kind).expect("pipeline operators are in the table");
                let (doc, state) = binary_operand_to_algebra(
                    &operand.arg,
                    operand.context,
                    state,
                    kind,
                    kind_info,
                    OperandKind::Right,
                    0,
                );
                ((concat(string(&op_string), doc), empty(), 1), state)
            }
            _ => unreachable!("pipeline operands are roots or pipeline operators"),
        },
    )
}

/// The general binary operator clause.
#[allow(clippy::too_many_arguments)]
fn binary_op_default(
    op: &str,
    op_string: &str,
    meta: &Meta,
    left_arg: &Q,
    right_arg: &Q,
    context: Ctx,
    state: State,
    nesting: usize,
) -> (Doc, State) {
    let op_info = augmented_binary_op(op).expect("binary operators are in the table");
    let left_context = left_op_context(context);
    let right_context = right_op_context(context);

    let (left, state) = binary_operand_to_algebra(
        left_arg,
        left_context,
        state,
        op,
        op_info,
        OperandKind::Left,
        2,
    );
    let (right, state) = binary_operand_to_algebra(
        right_arg,
        right_context,
        state,
        op,
        op_info,
        OperandKind::Right,
        0,
    );

    let (op_string, right) = if NO_SPACE_BINARY_OPERATORS.contains(&op) {
        (op_string.to_string(), group(right))
    } else if NO_NEWLINE_BINARY_OPERATORS.contains(&op) {
        (format!(" {op_string} "), group(right))
    } else {
        let eol_break = eol(meta, &state);
        let break_fits = NEXT_BREAK_FITS_OPERATORS.contains(&op)
            && next_break_fits(right_arg, &state)
            && !eol_break;
        (
            format!(" {op_string}"),
            with_next_break_fits(break_fits, right, |right| {
                let right = nest(
                    concat(break_(" "), right),
                    Nesting::Level(nesting),
                    NestMode::Break,
                );
                if eol_break {
                    force_unfit(right)
                } else {
                    right
                }
            }),
        )
    };

    let op_doc = colored(string(&op_string), "operator", &state);
    (concat(concat(group(left), op_doc), group(right)), state)
}

/// `binary_operand_to_algebra/7`: formats one operand of a binary operator.
#[allow(clippy::too_many_arguments)]
pub fn binary_operand_to_algebra(
    operand: &Q,
    context: Ctx,
    state: State,
    parent_op: &str,
    parent_info: (Assoc, u32),
    side: OperandKind,
    nesting: usize,
) -> (Doc, State) {
    // (! left) in right and (not left) in right
    if let Q::Node {
        form,
        args: Args::List(list),
        ..
    } = operand
    {
        if is_atom(form, "__block__") {
            if let [Q::Node {
                form: inner_form,
                args: Args::List(inner),
                ..
            }] = list.as_slice()
            {
                if parent_op == "in"
                    && side == OperandKind::Left
                    && (is_atom(inner_form, "not") || is_atom(inner_form, "!"))
                    && inner.len() == 1
                {
                    let op = inner_form.atom_name().unwrap_or_default().to_string();
                    let (doc, state) = unary_op_to_algebra(&op, &inner[0], context, state);
                    return (wrap_in_parens(doc), state);
                }
            }
        }
    }

    // |> var and |> var()
    if let Q::Node {
        form,
        meta,
        args: Args::Context(_),
    } = operand
    {
        if let Q::Atom(_) = form.as_ref() {
            if state.migrate_call_parens_on_pipe && parent_op == "|>" && side == OperandKind::Right
            {
                let operand = Q::Node {
                    form: form.clone(),
                    meta: meta.clone(),
                    args: Args::List(Vec::new()),
                };
                return quoted_to_algebra(&operand, context, state);
            }
        }
    }

    // |> var.fun and |> var.fun()
    if let Q::Node {
        form,
        meta,
        args: Args::List(list),
    } = operand
    {
        if let Some((_, Q::Atom(_))) = remote_parts(form) {
            if list.is_empty()
                && state.migrate_call_parens_on_pipe
                && parent_op == "|>"
                && side == OperandKind::Right
            {
                let mut meta = meta.clone();
                if meta.get("closing").is_none() {
                    let mut closing = Meta::default();
                    if let Some(line) = meta.int("line") {
                        closing.put("line", MetaValue::Int(line));
                    }
                    meta.put("closing", MetaValue::Kw(closing));
                }
                let call = Q::Node {
                    form: form.clone(),
                    meta,
                    args: Args::List(Vec::new()),
                };
                return quoted_to_algebra(&call, context, state);
            }
        }
    }

    binary_operand_generic(
        operand,
        context,
        state,
        parent_op,
        parent_info,
        side,
        nesting,
    )
}

/// The last clause of `binary_operand_to_algebra/7`: operands that are binary operators
/// themselves are wrapped in parens when precedence requires it.
fn binary_operand_generic(
    operand: &Q,
    context: Ctx,
    state: State,
    parent_op: &str,
    parent_info: (Assoc, u32),
    side: OperandKind,
    nesting: usize,
) -> (Doc, State) {
    let (parent_assoc, parent_prec) = parent_info;

    if let Q::Node {
        form,
        args: Args::List(list),
        ..
    } = operand
    {
        if let (Q::Atom(op_name), [_, _], Some(((), (_, prec)))) =
            (form.as_ref(), list.as_slice(), augmented_binary_op_of(form))
        {
            let Q::Node {
                meta,
                args: Args::List(parts),
                ..
            } = operand
            else {
                unreachable!("operands are triples")
            };
            let [left, right] = parts.as_slice() else {
                unreachable!("binary operands have two arguments")
            };
            let op_string = op_name.clone();
            let op = op_name.as_str();

            if side_matches(parent_assoc, &side)
                && op == parent_op
                && !REQUIRED_PARENS_EVEN_WHEN_PARENT.contains(&op)
            {
                return binary_op_to_algebra_nesting(
                    op, &op_string, meta, left, right, context, state, nesting,
                );
            }

            let required = (REQUIRED_PARENS_ON_BINARY_OPERANDS.contains(&parent_op)
                && !NO_SPACE_BINARY_OPERATORS.contains(&op))
                || (REQUIRED_PARENS_LOGICAL_BINARY_OPERANDS.contains(&op)
                    && REQUIRED_PARENS_LOGICAL_BINARY_OPERANDS.contains(&parent_op))
                || parent_prec > prec
                || (parent_prec == prec && !side_matches(parent_assoc, &side));

            if required {
                let (doc, state) = binary_op_to_algebra_nesting(
                    op, &op_string, meta, left, right, context, state, 2,
                );
                return (wrap_in_parens(doc), state);
            }

            return binary_op_to_algebra_nesting(
                op, &op_string, meta, left, right, context, state, 2,
            );
        }
    }

    // {:&, _, [arg]} when not is_integer(arg) and side == :left, and
    // when not is_integer(arg) and parent_assoc == :left and parent_prec > @ampersand_prec
    if let Q::Node {
        form,
        args: Args::List(list),
        ..
    } = operand
    {
        if is_atom(form, "&")
            && matches!(list.as_slice(), [arg] if !matches!(arg, Q::Integer(_)))
            && (side == OperandKind::Left
                || (parent_assoc == Assoc::Left && parent_prec > AMPERSAND_PREC))
        {
            let (doc, state) = quoted_to_algebra(operand, context, state);
            return (wrap_in_parens(doc), state);
        }
    }

    quoted_to_algebra(operand, context, state)
}

/// The binary operator info of a form, when the form is an operator atom.
fn augmented_binary_op_of(form: &Q) -> Option<((), (Assoc, u32))> {
    match form {
        Q::Atom(op) => augmented_binary_op(op).map(|info| ((), info)),
        _ => None,
    }
}

/// `{_, {assoc, prec}}`: the operand side matches the associativity of the parent.
fn side_matches(parent_assoc: Assoc, side: &OperandKind) -> bool {
    match side {
        OperandKind::Left => parent_assoc == Assoc::Left,
        OperandKind::Right => parent_assoc == Assoc::Right,
        _ => false,
    }
}

/// `unwrap_pipes/4`: the operands of a chain of pipeline operators, leftmost first, and the
/// line where the chain starts.
pub fn unwrap_pipes(left: &Q, meta: &Meta, context: Ctx) -> (Vec<Operand>, i64) {
    if let Some((op, node_meta, l, r)) = pipeline_node(left) {
        let left_context = left_op_context(context);
        let right_context = right_op_context(context);
        let (mut operands, min_line) = unwrap_pipes(l, node_meta, left_context);
        operands.push(Operand {
            kind: OperandKind::Op(op.to_string()),
            context: right_context,
            arg: r.clone(),
        });
        return (operands, min_line);
    }
    let min_line = match left {
        Q::Node {
            meta: left_meta, ..
        } => line_of(left_meta),
        _ => line_of(meta),
    };
    (
        vec![Operand {
            kind: OperandKind::Root,
            context,
            arg: left.clone(),
        }],
        min_line,
    )
}

fn pipeline_node(q: &Q) -> Option<(&str, &Meta, &Q, &Q)> {
    match q {
        Q::Node {
            form,
            meta,
            args: Args::List(list),
        } => match (form.as_ref(), list.as_slice()) {
            (Q::Atom(op), [l, r]) if PIPELINE_OPERATORS.contains(&op.as_str()) => {
                Some((op.as_str(), meta, l, r))
            }
            _ => None,
        },
        _ => None,
    }
}

/// `unwrap_right/5`: the operands of a right-nested chain of the same operator, and the line
/// where the chain ends.
pub fn unwrap_right(right: &Q, op: &str, meta: &Meta, context: Ctx, acc: &mut Vec<Operand>) -> i64 {
    if let Some((node_meta, left, r)) = same_op_children(right, op) {
        let left_context = left_op_context(context);
        let right_context = right_op_context(context);
        acc.push(Operand {
            kind: OperandKind::Left,
            context: left_context,
            arg: left.clone(),
        });
        return unwrap_right(r, op, node_meta, right_context, acc);
    }
    acc.push(Operand {
        kind: OperandKind::Right,
        context,
        arg: right.clone(),
    });
    line_of(meta)
}

fn same_op_children<'a>(q: &'a Q, op: &str) -> Option<(&'a Meta, &'a Q, &'a Q)> {
    match q {
        Q::Node {
            form,
            meta,
            args: Args::List(list),
        } if is_atom(form, op) && list.len() == 2 => Some((meta, &list[0], &list[1])),
        _ => None,
    }
}

/// `operand_to_algebra_with_comments/7`.
#[allow(clippy::too_many_arguments)]
pub fn operand_to_algebra_with_comments(
    operands: Vec<Operand>,
    meta: &Meta,
    min_line: i64,
    max_line: i64,
    context: Ctx,
    state: State,
    mut fun: impl FnMut(&Operand, &[Operand], State) -> (Item, State),
) -> (Doc, State) {
    // If we are in a no_parens_one_arg expression, we actually cannot
    // extract comments from the first operand, because it would rewrite:
    //
    //     @spec function(x) ::
    //             # Comment
    //             any
    //           when x: any
    //
    // to:
    //
    //     @spec # Comment
    //           function(x) ::
    //             any
    //           when x: any
    //
    // Instead we get:
    //
    //     @spec function(x) ::
    //             any
    //           # Comment
    //           when x: any
    //
    // Which may look counter-intuitive but it actually makes sense,
    // as the closest possible location for the comment is the when
    // operator.
    let (operands, acc, state) = if context == Ctx::NoParensOneArg {
        let (first, rest) = operands
            .split_first()
            .expect("operands start with the first operand");
        let (doc_triplet, state) = fun(first, &[], state);
        (rest.to_vec(), vec![doc_triplet], state)
    } else {
        (operands, Vec::new(), state)
    };

    let (docs, comments, state) = quoted_to_algebra_with_comments(
        operands.as_slice(),
        acc,
        min_line,
        max_line,
        state,
        &mut fun,
    );

    if comments || eol(meta, &state) {
        (force_unfit(fold_line(docs)), state)
    } else {
        (reduce_glue(docs), state)
    }
}

/// `unary_op_to_algebra/4`.
pub fn unary_op_to_algebra(op: &str, arg: &Q, context: Ctx, state: State) -> (Doc, State) {
    let (doc, state) = quoted_to_algebra(
        arg,
        force_many_args_or_operand(context, Ctx::Operand),
        state,
    );

    // not and ! are nestable, all others are not.
    let doc = match arg {
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if (op == "!" || op == "not") && is_atom(form, op) && list.len() == 1 => doc,
        _ => wrap_in_parens_if_operator(doc, arg),
    };

    // not requires a space unless the doc was wrapped in parens.
    let op_string = if op == "not" {
        "not ".to_string()
    } else {
        op.to_string()
    };
    (
        concat(colored(string(&op_string), "operator", &state), doc),
        state,
    )
}

/// `module_attribute_to_algebra/4`.
pub fn module_attribute_to_algebra(
    meta: &Meta,
    arg: &Q,
    context: Ctx,
    state: State,
) -> (Doc, State) {
    let _ = meta;
    match arg {
        // @Foo and @Foo.Bar
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if is_atom(form, "__aliases__") && list.len() >= 2 => {
            let (doc, state) = quoted_to_algebra(arg, Ctx::ParensArg, state);
            (concat(concat(string("@("), doc), string(")")), state)
        }
        // @foo bar and @foo(bar)
        Q::Node {
            form,
            meta: call_meta,
            args: Args::List(list),
        } if matches!(form.as_ref(), Q::Atom(name) if name != "__block__" && name != "__aliases__")
            && list.len() == 1 =>
        {
            let Q::Atom(name) = form.as_ref() else {
                unreachable!()
            };
            if classify_atom(name) == AtomClass::Identifier {
                let ((call_doc, state), wrap) = call_args_to_algebra(
                    list,
                    call_meta,
                    context,
                    Parens::SkipUnlessManyArgs,
                    false,
                    state,
                );
                let doc = concat(string(&format!("@{name}")), call_doc);
                (if wrap { wrap_in_parens(doc) } else { doc }, state)
            } else {
                unary_op_to_algebra("@", arg, context, state)
            }
        }
        // @foo and @(foo.bar())
        _ => unary_op_to_algebra("@", arg, context, state),
    }
}

/// `capture_to_algebra/3`.
pub fn capture_to_algebra(arg: &Q, context: Ctx, state: State) -> (Doc, State) {
    if let Q::Integer(digits) = arg {
        return (string(&format!("&{digits}")), state);
    }
    let (doc, state) = capture_target_to_algebra(arg, context, state);
    let text = format_to_string(&doc);
    let first = text.chars().next();
    if text.starts_with('&') || matches!(first, Some(c) if c.is_ascii_digit()) {
        (concat(string("& "), doc), state)
    } else {
        (concat(string("&"), doc), state)
    }
}

/// `capture_target_to_algebra/3`.
fn capture_target_to_algebra(arg: &Q, context: Ctx, state: State) -> (Doc, State) {
    if let Q::Node {
        form,
        args: Args::List(parts),
        ..
    } = arg
    {
        if is_atom(form, "/") {
            if let [target_fun, arity] = parts.as_slice() {
                // &Mod.fun/arity
                if let (
                    Q::Node {
                        form: call_form,
                        args: Args::List(no_args),
                        ..
                    },
                    Some(arity),
                ) = (target_fun, block_integer(arity))
                {
                    if no_args.is_empty() {
                        if let Some((target, Q::Atom(fun))) = remote_parts(call_form) {
                            let (target_doc, state) = remote_target_to_algebra(target, state);
                            let doc = concat(
                                nest(target_doc, Nesting::Level(1), NestMode::Always),
                                string(&format!(".{}/{arity}", inspect_remote_call(fun))),
                            );
                            return (doc, state);
                        }
                    }
                }
                // &name/arity
                if let (
                    Q::Node {
                        form: name,
                        args: Args::Context(_),
                        ..
                    },
                    Some(arity),
                ) = (target_fun, block_integer(arity))
                {
                    if let Q::Atom(name) = name.as_ref() {
                        return (string(&format!("{name}/{arity}")), state);
                    }
                }
            }
        }
    }
    let (doc, state) = quoted_to_algebra(arg, context, state);
    (wrap_in_parens_if_operator(doc, arg), state)
}

/// The integer of a literal `{:__block__, _, [integer]}`.
fn block_integer(q: &Q) -> Option<&str> {
    match q {
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if is_atom(form, "__block__") => match list.as_slice() {
            [Q::Integer(digits)] => Some(digits.as_str()),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::format::format_string;

    #[test]
    fn comment_at_the_end_of_an_operator_chain_is_written_before_the_chain() {
        let got = format_string("[\n  a\n] ++ b + c # comment\n", 98).unwrap();
        assert_eq!(got, "# comment\n[\n  a\n] ++ (b + c)");
    }
}
