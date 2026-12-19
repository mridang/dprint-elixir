//! Port of `Code.Formatter` (lib/elixir/lib/code/formatter.ex).
//!
//! Functions keep the names of the Elixir source in snake_case, with the same clause
//! order. Elixir's `?` suffix is dropped (`eol?` is `eol`). Functions return `(Doc, State)`
//! because the Elixir ones thread `state` through.

use crate::algebra::*;
use crate::quoted::{Args, Meta, MetaValue, Q};
use unicode_segmentation::UnicodeSegmentation;

mod blocks;
mod calls;
mod comments;
mod containers;
mod operators;
pub use operators::augmented_binary_op;
mod strings;

pub use blocks::*;
pub use calls::*;
pub use comments::*;
pub use containers::*;
pub use operators::*;
pub use strings::*;

/// `Code.Formatter` state (the `state` map of the Elixir source).
#[derive(Debug, Clone)]
pub struct State {
    pub force_do_end_blocks: bool,
    pub locals_without_parens: Vec<(String, Arity)>,
    pub operand_nesting: usize,
    pub skip_eol: bool,
    pub migrate_bitstring_modifiers: bool,
    pub migrate_call_parens_on_pipe: bool,
    pub migrate_charlists_as_sigils: bool,
    pub migrate_unless: bool,
    /// `inspect_opts.syntax_colors`: pairs of color key and ANSI sequence.
    pub syntax_colors: Vec<(String, String)>,
    /// `comments`: the comments not yet emitted, in source order.
    pub comments: Vec<FComment>,
}

impl Default for State {
    fn default() -> Self {
        State {
            force_do_end_blocks: false,
            locals_without_parens: default_locals_without_parens(),
            operand_nesting: 2,
            skip_eol: false,
            migrate_bitstring_modifiers: false,
            migrate_call_parens_on_pipe: false,
            migrate_charlists_as_sigils: false,
            migrate_unless: false,
            syntax_colors: Vec::new(),
            comments: Vec::new(),
        }
    }
}

/// An arity in `locals_without_parens`: `:*` (any) or a fixed number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Arity {
    Any,
    N(usize),
}

/// `@locals_without_parens` in `lib/elixir/lib/code/formatter.ex`: the calls the formatter writes
/// without parentheses unless the source had them.
pub fn default_locals_without_parens() -> Vec<(String, Arity)> {
    const LOCALS: &[(&str, Arity)] = &[
        ("alias", Arity::N(1)),
        ("alias", Arity::N(2)),
        ("case", Arity::N(2)),
        ("cond", Arity::N(1)),
        ("for", Arity::Any),
        ("import", Arity::N(1)),
        ("import", Arity::N(2)),
        ("quote", Arity::N(1)),
        ("quote", Arity::N(2)),
        ("receive", Arity::N(1)),
        ("require", Arity::N(1)),
        ("require", Arity::N(2)),
        ("try", Arity::N(1)),
        ("with", Arity::Any),
        ("def", Arity::N(1)),
        ("def", Arity::N(2)),
        ("defp", Arity::N(1)),
        ("defp", Arity::N(2)),
        ("defguard", Arity::N(1)),
        ("defguardp", Arity::N(1)),
        ("defmacro", Arity::N(1)),
        ("defmacro", Arity::N(2)),
        ("defmacrop", Arity::N(1)),
        ("defmacrop", Arity::N(2)),
        ("defmodule", Arity::N(2)),
        ("defdelegate", Arity::N(2)),
        ("defexception", Arity::N(1)),
        ("defoverridable", Arity::N(1)),
        ("defstruct", Arity::N(1)),
        ("destructure", Arity::N(2)),
        ("raise", Arity::N(1)),
        ("raise", Arity::N(2)),
        ("reraise", Arity::N(2)),
        ("reraise", Arity::N(3)),
        ("if", Arity::N(2)),
        ("unless", Arity::N(2)),
        ("use", Arity::N(1)),
        ("use", Arity::N(2)),
        ("defrecord", Arity::N(2)),
        ("defrecord", Arity::N(3)),
        ("defrecordp", Arity::N(2)),
        ("defrecordp", Arity::N(3)),
        ("assert", Arity::N(1)),
        ("assert", Arity::N(2)),
        ("assert_in_delta", Arity::N(3)),
        ("assert_in_delta", Arity::N(4)),
        ("assert_raise", Arity::N(2)),
        ("assert_raise", Arity::N(3)),
        ("assert_receive", Arity::N(1)),
        ("assert_receive", Arity::N(2)),
        ("assert_receive", Arity::N(3)),
        ("assert_received", Arity::N(1)),
        ("assert_received", Arity::N(2)),
        ("doctest", Arity::N(1)),
        ("doctest", Arity::N(2)),
        ("refute", Arity::N(1)),
        ("refute", Arity::N(2)),
        ("refute_in_delta", Arity::N(3)),
        ("refute_in_delta", Arity::N(4)),
        ("refute_receive", Arity::N(1)),
        ("refute_receive", Arity::N(2)),
        ("refute_receive", Arity::N(3)),
        ("refute_received", Arity::N(1)),
        ("refute_received", Arity::N(2)),
        ("setup", Arity::N(1)),
        ("setup", Arity::N(2)),
        ("setup_all", Arity::N(1)),
        ("setup_all", Arity::N(2)),
        ("test", Arity::N(1)),
        ("test", Arity::N(2)),
        ("config", Arity::N(2)),
        ("config", Arity::N(3)),
        ("import_config", Arity::N(1)),
    ];
    LOCALS
        .iter()
        .map(|(name, arity)| (name.to_string(), *arity))
        .collect()
}

/// The `context` argument of `quoted_to_algebra`: the context atoms of the Elixir source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ctx {
    Block,
    ParensArg,
    ParensOneArg,
    NoParensArg,
    NoParensOneArg,
    Operand,
}

/// The `:break` and `:flex_break` join modes of the Elixir source, plus `:line`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    Line,
    Break,
    FlexBreak,
    /// Returned by `args_to_algebra_with_comments/7` when there are no arguments.
    Empty,
}

/// The `parens` argument of `call_args_to_algebra/6`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Parens {
    SkipUnlessManyArgs,
    SkipIfOnlyDoEnd,
    SkipIfDoEnd,
    Required,
}

/// The `last_arg_mode` argument of `args_to_algebra_with_comments/7`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastArgMode {
    ForceComma,
    NextBreakFits,
    None,
}

/// The `{doc, next_line, newlines}` triple of `quoted_to_algebra_with_comments/5`.
pub type Item = (Doc, Doc, u32);

/// `local_without_parens?/3`.
pub fn local_without_parens(fun: &str, arity: usize, locals: &[(String, Arity)]) -> bool {
    arity > 0
        && locals
            .iter()
            .any(|(key, val)| key == fun && (*val == Arity::Any || *val == Arity::N(arity)))
}

/// Strips the `Elixir.` prefix of a module atom so that `Q::Atom("List")` and
/// `Q::Atom("Elixir.List")` compare equal.
pub fn atom_name_stripped(name: &str) -> &str {
    name.strip_prefix("Elixir.").unwrap_or(name)
}

/// True when the quoted expression is the atom `name`.
pub fn is_atom(q: &Q, name: &str) -> bool {
    matches!(q, Q::Atom(a) if atom_name_stripped(a) == name)
}

/// `{{:., _, [mod, fun]}, meta, args}`: the module and function of a remote call.
pub fn remote_parts(form: &Q) -> Option<(&Q, &Q)> {
    match form {
        Q::Node {
            form: dot,
            args: Args::List(list),
            ..
        } if is_atom(dot, ".") && list.len() == 2 => Some((&list[0], &list[1])),
        _ => None,
    }
}

/// `{{:special, kind}, _meta, args}`: the kind of a compiler-feedback node.
fn special_kind(form: &Q) -> Option<&str> {
    match form {
        Q::Tuple2(special, kind) if is_atom(special, "special") => kind.atom_name(),
        _ => None,
    }
}

/// `inspect/2` fallback for values the formatter does not format.
fn inspect_fallback(quoted: &Q) -> Doc {
    string(&format!("{quoted:?}"))
}

/// `quoted_to_algebra/3`.
pub fn quoted_to_algebra(quoted: &Q, context: Ctx, state: State) -> (Doc, State) {
    quoted_to_algebra_without_comments(quoted, context, state)
}

/// `quoted_to_algebra_with_parens_if_operator/3`.
pub fn quoted_to_algebra_with_parens_if_operator(
    ast: &Q,
    context: Ctx,
    state: State,
) -> (Doc, State) {
    let (doc, state) = quoted_to_algebra(ast, context, state);
    (wrap_in_parens_if_operator(doc, ast), state)
}

/// `quoted_to_algebra_without_comments/3`: the clauses in the order of the Elixir source.
fn quoted_to_algebra_without_comments(quoted: &Q, context: Ctx, state: State) -> (Doc, State) {
    match quoted {
        Q::Node { form, meta, args } => node_to_algebra(form, meta, args, quoted, context, state),
        // [keyword: :list] (inner part) and %{:foo => :bar} (inner part)
        Q::List(items) => {
            many_args_to_algebra(items, state, |arg, st| quoted_to_algebra(arg, context, st))
        }
        // keyword: :list and key => value
        Q::Tuple2(left, right) => pair_to_algebra(left, right, context, state),
        // A bare atom, such as the module of a remote call built by a migration, is printed as
        // `inspect/1` prints it: a module as its alias, any other atom with its colon.
        Q::Atom(name) => match name.strip_prefix("Elixir.") {
            Some(alias) => (string(alias), state),
            None => (string(&format!(":{name}")), state),
        },
        // Values that are not part of a quoted expression are printed as they are.
        other => (inspect_fallback(other), state),
    }
}

/// The clauses for `{form, meta, args}` triples, in the order of the Elixir source.
fn node_to_algebra(
    form: &Q,
    meta: &Meta,
    args: &Args,
    quoted: &Q,
    context: Ctx,
    state: State,
) -> (Doc, State) {
    // {{:special, :clause_args}, _meta, [args]}
    if let (Some("clause_args"), Args::List(list)) = (special_kind(form), args) {
        if let [arg] = list.as_slice() {
            let items = match arg {
                Q::List(items) => items.as_slice(),
                other => std::slice::from_ref(other),
            };
            let (doc, state) = clause_args_to_algebra(items, state);
            return (group(doc), state);
        }
    }

    // {{:special, :bitstring_segment}, _meta, [arg, last]}
    if let (Some("bitstring_segment"), Args::List(list)) = (special_kind(form), args) {
        if let [arg, last] = list.as_slice() {
            return bitstring_segment_to_algebra((arg, -1), state, last);
        }
    }

    // {var, _meta, var_context} when is_atom(var_context)
    if let (Q::Atom(var), Args::Context(_)) = (form, args) {
        let doc = colored(string(var), "variable", &state);
        return (doc, state);
    }

    let list = match args {
        Args::List(list) => list.as_slice(),
        Args::Context(_) => return (inspect_fallback(quoted), state),
    };

    // {:<<>>, meta, entries}
    if is_atom(form, "<<>>") {
        return bitstring_interpolation_to_algebra(meta, list, state);
    }

    if let Some((module, fun)) = remote_parts(form) {
        // {{:., _, [List, :to_charlist]}, meta, [entries]}
        if is_atom(module, "List") && is_atom(fun, "to_charlist") {
            if let [Q::List(entries)] = list {
                return charlist_remote_to_algebra(quoted, meta, entries, context, state);
            }
        }
        // {{:., _, [:erlang, :binary_to_atom]}, _, [{:<<>>, _, entries} = bitstring, :utf8]}
        if is_atom(module, "erlang") && is_atom(fun, "binary_to_atom") {
            if let [Q::Node {
                form: bin_form,
                args: Args::List(entries),
                ..
            }, utf8] = list
            {
                if is_atom(bin_form, "<<>>") && is_atom(utf8, "utf8") {
                    return binary_to_atom_to_algebra(quoted, entries, context, state);
                }
            }
        }
        // {{:., _, [Access, :get]}, meta, [target, arg]}
        if is_atom(module, "Access") && is_atom(fun, "get") {
            if let [target, arg] = list {
                return access_to_algebra(meta, target, arg, state);
            }
        }
    }

    // {:%, _, [name, {:%{}, meta, args}]}
    if is_atom(form, "%") {
        if let [name, Q::Node {
            form: map_form,
            meta: map_meta,
            args: Args::List(map_args),
        }] = list
        {
            if is_atom(map_form, "%{}") {
                let (name_doc, state) = quoted_to_algebra(name, Ctx::ParensArg, state);
                return map_to_algebra(map_meta, name_doc, map_args, state);
            }
        }
    }

    // {:%{}, meta, args}
    if is_atom(form, "%{}") {
        return map_to_algebra(meta, empty(), list, state);
    }

    // {:{}, meta, args}
    if is_atom(form, "{}") {
        return tuple_to_algebra(meta, list, Join::FlexBreak, state);
    }

    // {:__block__, meta, [{left, right}]} and the literal wrappers
    if is_atom(form, "__block__") {
        return block_literal_to_algebra(meta, list, quoted, context, state);
    }

    // {:__aliases__, _meta, [head | tail]}
    if is_atom(form, "__aliases__") {
        return aliases_to_algebra(list, context, state);
    }

    // &1, &local(&1), &local/1, &Mod.remote/1, & &1, & &1 + &2
    if is_atom(form, "&") {
        if let [arg] = list {
            return capture_to_algebra(arg, context, state);
        }
    }

    // @foo, @Foo.Bar, @foo bar
    if is_atom(form, "@") {
        if let [arg] = list {
            return module_attribute_to_algebra(meta, arg, context, state);
        }
    }

    // not(left in right) and left not in right
    if is_atom(form, "not") {
        if let [Q::Node {
            form: in_form,
            args: Args::List(in_args),
            ..
        }] = list
        {
            if is_atom(in_form, "in") {
                if let [left, right] = in_args.as_slice() {
                    return binary_op_to_algebra("in", "not in", meta, left, right, context, state);
                }
            }
        }
    }

    // disable migrate_call_parens_on_pipe within defmacro
    if let Q::Atom(fun) = form {
        if (fun == "defmacro" || fun == "defmacrop") && state.migrate_call_parens_on_pipe {
            if let [Q::Node { form: pipe, .. }, _] = list {
                if is_atom(pipe, "|>") {
                    let state = State {
                        migrate_call_parens_on_pipe: false,
                        ..state
                    };
                    return quoted_to_algebra(quoted, context, state);
                }
            }
        }
    }

    // The nullary range is only written in parentheses where it would be read as an operator
    if is_atom(form, "..") && list.is_empty() {
        let doc = if matches!(context, Ctx::NoParensArg | Ctx::NoParensOneArg) {
            string("(..)")
        } else {
            string("..")
        };
        return (doc, state);
    }

    if let Some(rewritten) = unless_migration(form, meta, list) {
        if state.migrate_unless {
            return quoted_to_algebra(&rewritten, context, state);
        }
    }
    if state.migrate_unless && defmacro_unless(form, list) {
        let state = State {
            migrate_unless: false,
            ..state
        };
        return quoted_to_algebra(quoted, context, state);
    }

    // ...
    if is_atom(form, "...") && list.is_empty() {
        return (string("..."), state);
    }

    // 1..2//3
    if is_atom(form, "..//") {
        if let [left, middle, right] = list {
            let range = Q::node("..", meta.clone(), vec![left.clone(), middle.clone()]);
            let rewritten = Q::node("//", meta.clone(), vec![range, right.clone()]);
            return quoted_to_algebra(&rewritten, context, state);
        }
    }

    // fn ... end
    if is_atom(form, "fn") && !list.is_empty() {
        let multi = eol(meta, &state);
        return anon_fun_to_algebra(list, line_of(meta), closing_line(meta), state, multi);
    }

    // {fun, meta, args} when is_atom(fun) and is_list(args)
    if let Q::Atom(fun) = form {
        return local_or_operator_to_algebra(fun, meta, list, context, state);
    }

    // {_, _, args} when is_list(args)
    remote_to_algebra(quoted, context, state)
}

/// The clauses for `{:__block__, meta, args}`, in the order of the Elixir source.
fn block_literal_to_algebra(
    meta: &Meta,
    list: &[Q],
    quoted: &Q,
    context: Ctx,
    state: State,
) -> (Doc, State) {
    // {:__block__, meta, [{left, right}]}
    if let [Q::Tuple2(left, right)] = list {
        return tuple_to_algebra(
            meta,
            &[(**left).clone(), (**right).clone()],
            Join::FlexBreak,
            state,
        );
    }

    // (left -> right)
    if let [Q::List(clauses)] = list {
        if matches!(clauses.first(), Some(Q::Node { form, .. }) if is_atom(form, "->")) {
            return paren_fun_to_algebra(clauses, MAX_LINE, MIN_LINE, state);
        }
    }

    // {:__block__, meta, [list]} when is_list(list)
    if let [Q::List(items)] = list {
        return list_to_algebra(meta, items, state);
    }

    // {:__block__, meta, [charlist]} with the raw text of a charlist literal
    if let [Q::Charlist(text)] = list {
        return charlist_literal_to_algebra(meta, text, state);
    }

    // {:__block__, meta, [string]} when is_binary(string)
    if let [Q::Binary(raw)] = list {
        return string_literal_to_algebra(meta, raw, state);
    }

    // {:__block__, meta, [atom]} when is_atom(atom)
    if let [Q::Atom(atom)] = list {
        return (atom_to_algebra(atom, meta, &state), state);
    }

    // {:__block__, meta, [integer]} when is_integer(integer)
    if let [Q::Integer(value)] = list {
        let token = meta.str("token").unwrap_or(value);
        return (integer_to_algebra(token, &state), state);
    }

    // {:__block__, meta, [float]} when is_float(float)
    if let [Q::Float(token)] = list {
        return (float_to_algebra(token, &state), state);
    }

    // (unquote_splicing(...))
    if let [Q::Node {
        form,
        meta: inner_meta,
        args: Args::List(inner_args),
    }] = list
    {
        if is_atom(form, "unquote_splicing") && inner_args.len() == 1 {
            let (doc, state) =
                local_to_algebra("unquote_splicing", inner_meta, inner_args, context, state);
            return (wrap_in_parens(doc), state);
        }
    }

    // {:__block__, _meta, [arg]}
    if let [arg] = list {
        return quoted_to_algebra(arg, context, state);
    }

    // {:__block__, _meta, []}
    if list.is_empty() {
        return (colored(string("nil"), "nil", &state), state);
    }

    // {:__block__, _meta, args} when is_list(args)
    let (block_doc, state) = block_to_algebra(quoted, line_of(meta), closing_line(meta), state);
    (surround(string("("), block_doc, string(")")), state)
}

/// The clauses for `{fun, meta, args}` with an atom `fun`.
fn local_or_operator_to_algebra(
    fun: &str,
    meta: &Meta,
    list: &[Q],
    context: Ctx,
    state: State,
) -> (Doc, State) {
    if let Some((doc, state)) = maybe_sigil_to_algebra(fun, meta, list, &state) {
        return (doc, state);
    }
    if let Some((doc, state)) = maybe_unary_op_to_algebra(fun, list, context, &state) {
        return (doc, state);
    }
    if let Some((doc, state)) = maybe_binary_op_to_algebra(fun, meta, list, context, &state) {
        return (doc, state);
    }
    local_to_algebra(fun, meta, list, context, state)
}

/// `maybe_unary_op_to_algebra/5`: `with [arg] <- args, {_, _} <- Code.Identifier.unary_op(fun)`.
fn maybe_unary_op_to_algebra(
    fun: &str,
    list: &[Q],
    context: Ctx,
    state: &State,
) -> Option<(Doc, State)> {
    match list {
        [arg] if unary_op_info(fun).is_some() => {
            Some(unary_op_to_algebra(fun, arg, context, state.clone()))
        }
        _ => None,
    }
}

/// `maybe_binary_op_to_algebra/5`: `with [left, right] <- args, {_, _} <- augmented_binary_op(fun)`.
fn maybe_binary_op_to_algebra(
    fun: &str,
    meta: &Meta,
    list: &[Q],
    context: Ctx,
    state: &State,
) -> Option<(Doc, State)> {
    match list {
        [left, right] if augmented_binary_op(fun).is_some() => Some(binary_op_to_algebra(
            fun,
            fun,
            meta,
            left,
            right,
            context,
            state.clone(),
        )),
        _ => None,
    }
}

/// `{left, right}` clauses: keyword pairs and `key => value` pairs.
fn pair_to_algebra(left_arg: &Q, right_arg: &Q, context: Ctx, state: State) -> (Doc, State) {
    let (left, op, right, state) = if keyword_key(left_arg) {
        let (left, state) = keyword_key_doc(left_arg, state);
        let (right, state) = quoted_to_algebra(right_arg, context, state);
        (left, empty(), right, state)
    } else {
        let (left, state) = quoted_to_algebra(left_arg, context, state);
        let (right, state) = quoted_to_algebra(right_arg, context, state);
        let left = wrap_in_parens_if_binary_operator(left, left_arg);
        (left, string(" =>"), right, state)
    };

    let doc = concat(
        group(left),
        with_next_break_fits(next_break_fits(right_arg, &state), right, |right| {
            nest(glue2(op, right), Nesting::Level(2), NestMode::Break)
        }),
    );
    (doc, state)
}

/// The key of a keyword pair: `foo:` or `"foo bar":`, with the key formatted as an atom.
fn keyword_key_doc(left_arg: &Q, state: State) -> (Doc, State) {
    match left_arg {
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if is_atom(form, "__block__") => {
            let atom = match list.as_slice() {
                [Q::Atom(atom)] => atom,
                _ => unreachable!("keyword keys are literal atoms"),
            };
            let formatted = inspect_atom_key(atom);
            (colored(string(&formatted), "atom", &state), state)
        }
        Q::Node {
            args: Args::List(list),
            ..
        } => {
            let entries = match list.as_slice() {
                [Q::Node {
                    args: Args::List(entries),
                    ..
                }, _] => entries.clone(),
                _ => unreachable!("interpolated keyword keys are binary_to_atom calls"),
            };
            interpolation_to_algebra(&entries, "\"", state, "\"", "\":")
        }
        _ => unreachable!("keyword key"),
    }
}

/// `color_doc/3` with the state's syntax colors.
pub fn colored(doc: Doc, key: &str, state: &State) -> Doc {
    let colors: Vec<(&str, &str)> = state
        .syntax_colors
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    color_doc(doc, key, &colors)
}

/// `Inspect.Algebra.format(doc, :infinity)` as a string.
pub fn format_to_string(doc: &Doc) -> String {
    format(doc, None)
}

/// `eol?/2`: the node has a newline after it, unless the state skips them.
pub fn eol(meta: &Meta, state: &State) -> bool {
    !state.skip_eol && meta.int("newlines").unwrap_or(0) > 0
}

/// `meta?/2`: the metadata has the keyword list `key`.
pub fn meta_has_list(meta: &Meta, key: &str) -> bool {
    meta.kw(key).is_some()
}

/// `keyword?/1`: every item is a two-element tuple.
pub fn keyword(items: &[Q]) -> bool {
    items.iter().all(|item| matches!(item, Q::Tuple2(..)))
}

/// `keyword_key?/1`.
pub fn keyword_key(q: &Q) -> bool {
    match q {
        Q::Node {
            form,
            meta,
            args: Args::List(list),
        } if is_atom(form, "__block__") => {
            matches!(list.as_slice(), [Q::Atom(_)]) && meta.atom("format") == Some("keyword")
        }
        Q::Node {
            form,
            meta,
            args: Args::List(list),
        } => {
            remote_is(form, "erlang", "binary_to_atom")
                && list.len() == 2
                && meta.atom("format") == Some("keyword")
        }
        _ => false,
    }
}

fn remote_is(form: &Q, module: &str, fun: &str) -> bool {
    matches!(remote_parts(form), Some((m, f)) if is_atom(m, module) && is_atom(f, fun))
}

/// `with_next_break_fits/3`.
pub fn with_next_break_fits(condition: bool, doc: Doc, fun: impl FnOnce(Doc) -> Doc) -> Doc {
    if condition {
        group_with(
            fun(group_with(doc, GroupMode::Optimistic)),
            GroupMode::Pessimistic,
        )
    } else {
        group(fun(group(doc)))
    }
}

/// `next_break_fits?/2`.
pub fn next_break_fits(q: &Q, state: &State) -> bool {
    match q {
        // {:{}, meta, args}
        Q::Node {
            form,
            meta,
            args: Args::List(_),
        } if is_atom(form, "{}") => eol_or_comments(meta, state),
        Q::Node {
            form,
            meta,
            args: Args::List(list),
        } if is_atom(form, "__block__") => match list.as_slice() {
            // {:__block__, meta, [{left, right}]}
            [Q::Tuple2(_, _)] => eol_or_comments(meta, state),
            // {:__block__, meta, [string]} when is_binary(string)
            [Q::Binary(_)] => meta.str("delimiter") == Some("\"\"\""),
            // {:__block__, meta, [list]} when is_list(list)
            [Q::List(_)] | [Q::Charlist(_)] => meta.str("delimiter") != Some("'"),
            _ => false,
        },
        // {:<<>>, meta, [_ | _] = entries}
        Q::Node {
            form,
            meta,
            args: Args::List(list),
        } if is_atom(form, "<<>>") && !list.is_empty() => {
            meta.str("delimiter") == Some("\"\"\"")
                || (!interpolated(list) && eol_or_comments(meta, state))
        }
        // {{:., _, [List, :to_charlist]}, meta, [[_ | _]]}
        Q::Node {
            form,
            meta,
            args: Args::List(list),
        } if remote_is(form, "List", "to_charlist")
            && matches!(list.as_slice(), [Q::List(items)] if !items.is_empty()) =>
        {
            meta.str("delimiter") == Some("'''")
        }
        // {{:., _, [_left, :{}]}, _, _}
        Q::Node { form, .. } if matches!(remote_parts(form), Some((_, f)) if is_atom(f, "{}")) => {
            true
        }
        // {form, _, [_ | _]} when form in [:fn, :%{}, :%]
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if !list.is_empty()
            && (is_atom(form, "fn") || is_atom(form, "%{}") || is_atom(form, "%")) =>
        {
            true
        }
        // {fun, meta, args} when is_atom(fun) and is_list(args)
        Q::Node {
            form,
            meta,
            args: Args::List(_),
        } => match form.as_ref() {
            Q::Atom(fun) => {
                matches!(meta.str("delimiter"), Some("\"\"\"") | Some("'''"))
                    && fun.starts_with("sigil_")
            }
            _ => false,
        },
        // {{:__block__, _, [atom]}, expr} when is_atom(atom)
        Q::Tuple2(key, expr) if is_literal_atom_key(key) => next_break_fits(expr, state),
        _ => false,
    }
}

/// `{:__block__, _, [atom]}` with an atom.
fn is_literal_atom_key(q: &Q) -> bool {
    matches!(q, Q::Node { form, args: Args::List(list), .. } if is_atom(form, "__block__") && matches!(list.as_slice(), [Q::Atom(_)]))
}

/// `force_args?/1`: the arguments start on at least two distinct lines.
pub fn force_args(args: &[Q]) -> bool {
    if args.is_empty() {
        return false;
    }
    let mut lines = std::collections::HashSet::new();
    for arg in args {
        // Elixir reads the line of the first element of a nested list
        let mut arg = arg;
        while let Q::List(items) = arg {
            match items.first() {
                Some(first) => arg = first,
                None => break,
            }
        }
        let line = match arg {
            Q::Tuple2(left, _) => match left.as_ref() {
                Q::Node { meta, .. } => meta.int("line"),
                _ => None,
            },
            Q::Node { meta, .. } => meta.int("line"),
            _ => None,
        };
        if let Some(line) = line {
            if !lines.insert(line) {
                return false;
            }
        }
    }
    lines.len() >= 2
}

/// `force_keyword/2`.
pub fn force_keyword(doc: Doc, arg: &Q) -> Doc {
    match arg {
        Q::List(items) if force_args(items) => force_unfit(doc),
        _ => doc,
    }
}

/// `nest_by_length/2`: nests by the grapheme count, as `String.length/1` measures it.
pub fn nest_by_length(doc: Doc, text: &str) -> Doc {
    nest(
        doc,
        Nesting::Level(text.graphemes(true).count()),
        NestMode::Always,
    )
}

/// `left_op_context/1`.
pub fn left_op_context(context: Ctx) -> Ctx {
    force_many_args_or_operand(context, Ctx::ParensArg)
}

/// `right_op_context/1`.
pub fn right_op_context(context: Ctx) -> Ctx {
    force_many_args_or_operand(context, Ctx::Operand)
}

/// `force_many_args_or_operand/2`.
pub fn force_many_args_or_operand(context: Ctx, choice: Ctx) -> Ctx {
    match context {
        Ctx::NoParensOneArg => Ctx::NoParensArg,
        Ctx::ParensOneArg => Ctx::ParensArg,
        Ctx::NoParensArg => Ctx::NoParensArg,
        Ctx::ParensArg => Ctx::ParensArg,
        Ctx::Operand | Ctx::Block => choice,
    }
}

/// `wrap_in_parens/1`.
pub fn wrap_in_parens(doc: Doc) -> Doc {
    concat(
        concat(string("("), nest(doc, Nesting::Cursor, NestMode::Always)),
        string(")"),
    )
}

/// `wrap_in_parens_if_operator/2`.
pub fn wrap_in_parens_if_operator(doc: Doc, quoted: &Q) -> Doc {
    if let Q::Node {
        form,
        args: Args::List(list),
        ..
    } = quoted
    {
        if is_atom(form, "__block__") && list.len() == 1 {
            return wrap_in_parens_if_operator(doc, &list[0]);
        }
    }
    if operator(quoted) && !module_attribute_read(quoted) && !integer_capture(quoted) {
        wrap_in_parens(doc)
    } else {
        doc
    }
}

/// `wrap_in_parens_if_binary_operator/2`.
pub fn wrap_in_parens_if_binary_operator(doc: Doc, quoted: &Q) -> Doc {
    if binary_operator(quoted) {
        wrap_in_parens(doc)
    } else {
        doc
    }
}

/// `operator?/1`.
pub fn operator(quoted: &Q) -> bool {
    unary_operator(quoted) || binary_operator(quoted)
}

/// `binary_operator?/1`.
pub fn binary_operator(quoted: &Q) -> bool {
    match quoted {
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } => match (form.as_ref(), list.len()) {
            (Q::Atom(op), 3) if op == ".." || op == "..//" => true,
            (Q::Atom(op), 2) => augmented_binary_op(op).is_some(),
            _ => false,
        },
        _ => false,
    }
}

/// `unary_operator?/1`.
pub fn unary_operator(quoted: &Q) -> bool {
    match quoted {
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if list.len() == 1 => match form.as_ref() {
            Q::Atom(op) => unary_op_info(op).is_some(),
            _ => false,
        },
        _ => false,
    }
}

/// `module_attribute_read?/1`.
pub fn module_attribute_read(quoted: &Q) -> bool {
    match quoted {
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if is_atom(form, "@") && list.len() == 1 => {
            match &list[0] {
                // `@@` is the variable `@`, which is not a read of a variable, so it falls to `at_variable?/1`.
                Q::Node {
                    form: var,
                    args: Args::Context(_),
                    ..
                } if !is_atom(var, "@") => match var.as_ref() {
                    Q::Atom(name) => classify_atom(name) == AtomClass::Identifier,
                    _ => false,
                },
                other => at_variable(other),
            }
        }
        _ => false,
    }
}

/// `at_variable?/1`.
fn at_variable(quoted: &Q) -> bool {
    match quoted {
        Q::Node {
            form,
            args: Args::Context(_),
            ..
        } => is_atom(form, "@"),
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if is_atom(form, "@") && list.len() == 1 => at_variable(&list[0]),
        _ => false,
    }
}

/// `integer_capture?/1`.
pub fn integer_capture(quoted: &Q) -> bool {
    matches!(quoted, Q::Node { form, args: Args::List(list), .. } if is_atom(form, "&") && matches!(list.as_slice(), [Q::Integer(_)]))
}

/// `many_args_to_algebra/3`.
pub fn many_args_to_algebra(
    args: &[Q],
    state: State,
    mut fun: impl FnMut(&Q, State) -> (Doc, State),
) -> (Doc, State) {
    let Some((first, rest)) = args.split_first() else {
        return (empty(), state);
    };
    let (first_doc, state) = fun(first, state);
    let mut doc = first_doc;
    let mut state = state;
    for arg in rest {
        let (arg_doc, next) = fun(arg, state);
        state = next;
        doc = glue2(concat(doc, string(",")), arg_doc);
    }
    (doc, state)
}

/// `surround/3`.
pub fn surround(left: Doc, doc: Doc, right: Doc) -> Doc {
    if doc == empty() {
        concat(left, right)
    } else {
        group(glue(
            nest(glue(left, "", doc), Nesting::Level(2), NestMode::Break),
            "",
            right,
        ))
    }
}

/// `glue/2`: a break of one space between two documents.
pub fn glue2(left: Doc, right: Doc) -> Doc {
    glue(left, " ", right)
}

/// `flex_glue/2`: a flexible break of one space between two documents.
pub fn flex_glue2(left: Doc, right: Doc) -> Doc {
    flex_glue(left, " ", right)
}

/// `Enum.reduce(docs, &glue(&2, &1))`.
pub fn reduce_glue(docs: Vec<Doc>) -> Doc {
    docs.into_iter().reduce(glue2).unwrap_or_else(empty)
}

/// `Enum.reduce(docs, &flex_glue(&2, &1))`.
pub fn reduce_flex_glue(docs: Vec<Doc>) -> Doc {
    docs.into_iter().reduce(flex_glue2).unwrap_or_else(empty)
}

/// `apply(Inspect.Algebra, join, [])` for `:line` and `:break`.
pub fn join_doc(join: Join) -> Doc {
    match join {
        Join::Line => line(),
        _ => break_(" "),
    }
}

/// Elixir's `migrate_unless` rewrites: `unless` becomes `if` with a negated condition, and the
/// pipeline forms negate the piped value or the condition before `unless`.
fn unless_migration(form: &Q, meta: &Meta, list: &[Q]) -> Option<Q> {
    let Q::Atom(name) = form else { return None };
    match (name.as_str(), list) {
        ("unless", [condition, block]) => Some(Q::node(
            "if",
            meta.clone(),
            vec![negate_condition(condition), block.clone()],
        )),
        (
            "|>",
            [left, Q::Node {
                form: unless,
                meta: meta2,
                args: Args::List(rhs),
            }],
        ) if is_atom(unless, "unless") && rhs.len() == 1 => {
            let if_call = Q::node("if", meta2.clone(), vec![rhs[0].clone()]);
            let negated = if matches!(left, Q::Node { form, .. } if is_atom(form, "|>")) {
                let kernel_bang = Q::Node {
                    form: Box::new(Q::node(
                        ".",
                        Meta::default(),
                        vec![Q::Atom("Elixir.Kernel".into()), Q::Atom("!".into())],
                    )),
                    meta: Meta(vec![("closing".into(), MetaValue::Kw(Meta::default()))]),
                    args: Args::List(Vec::new()),
                };
                Q::node("|>", Meta::default(), vec![left.clone(), kernel_bang])
            } else {
                negate_condition(left)
            };
            Some(Q::node("|>", meta.clone(), vec![negated, if_call]))
        }
        _ => None,
    }
}

/// `{atom, _, [{:unless, _, _}, _]}` inside `defmacro`/`defmacrop`: the head is not rewritten.
fn defmacro_unless(form: &Q, list: &[Q]) -> bool {
    matches!(form, Q::Atom(fun) if fun == "defmacro" || fun == "defmacrop")
        && matches!(list, [Q::Node { form: u, .. }, _] if is_atom(u, "unless"))
}

const BOOL_OPERATORS: &[&str] = &[">", ">=", "<", "<=", "in"];
const GUARDS: &[&str] = &[
    "is_atom",
    "is_boolean",
    "is_nil",
    "is_number",
    "is_integer",
    "is_float",
    "is_binary",
    "is_map",
    "is_struct",
    "is_non_struct_map",
    "is_exception",
    "is_list",
    "is_tuple",
    "is_function",
    "is_reference",
    "is_pid",
    "is_port",
];

/// `negate_condition/1`: the condition of an `unless` written as its negation.
fn negate_condition(condition: &Q) -> Q {
    let not = |q: &Q| Q::node("not", Meta::default(), vec![q.clone()]);
    if let Q::Node {
        form,
        meta,
        args: Args::List(list),
    } = condition
    {
        if let Q::Atom(name) = form.as_ref() {
            let name = atom_name_stripped(name);
            match (name, list.as_slice()) {
                ("!" | "not", [_]) => return list[0].clone(),
                (op, [_, _]) if BOOL_OPERATORS.contains(&op) => return not(condition),
                (guard, [_, ..]) if GUARDS.contains(&guard) => return not(condition),
                ("==", [l, r]) => return Q::node("!=", meta.clone(), vec![l.clone(), r.clone()]),
                ("===", [l, r]) => return Q::node("!==", meta.clone(), vec![l.clone(), r.clone()]),
                ("!=", [l, r]) => return Q::node("==", meta.clone(), vec![l.clone(), r.clone()]),
                ("!==", [l, r]) => return Q::node("===", meta.clone(), vec![l.clone(), r.clone()]),
                _ => {}
            }
        }
    }
    Q::node("!", Meta::default(), vec![condition.clone()])
}
