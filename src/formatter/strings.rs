//! Strings, charlists, heredocs, sigils, interpolation, numbers and atoms (formatter.ex,
//! "Interpolation", "Sigils", "Literals" for atoms, integers and floats, and the string
//! escaping helpers).

use super::*;

/// `Macro.classify_atom/1` categories used by the formatter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtomClass {
    Alias,
    Identifier,
    Unquoted,
    Quoted,
}

const NOT_CALLABLE: &[&str] = &["%", "%{}", "{}", "<<>>", "...", "..", ".", "..//", "->"];
const QUOTED_OPERATORS: &[&str] = &["::", "^^^", "~~~", "<|>"];
const OPERATORS: &[&str] = &[
    "&", "...", "!", "^", "not", "+", "-", "~~~", "@", "<-", "\\\\", "when", "::", "|", "=", "||",
    "|||", "or", "&&", "&&&", "and", "==", "!=", "=~", "===", "!==", "<", "<=", ">=", ">", "|>",
    "<<<", ">>>", "<~", "~>", "<<~", "~>>", "<~>", "<|>", "in", "^^^", "++", "--", "..", "<>",
    "+++", "---", "*", "/", "**", ".",
];

/// Elixir's `inner_classify/1` in `lib/elixir/lib/macro.ex`, which `Macro.classify_atom/1` and
/// `Macro.inspect_atom/2` build on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Inner {
    NotCallable,
    UnquotedOperator,
    QuotedOperator,
    Identifier,
    Alias,
    Other,
}

fn inner_classify(name: &str) -> Inner {
    if NOT_CALLABLE.contains(&name) {
        return Inner::NotCallable;
    }
    if QUOTED_OPERATORS.contains(&name) {
        return Inner::QuotedOperator;
    }
    if OPERATORS.contains(&name) {
        return Inner::UnquotedOperator;
    }
    if is_identifier(name) {
        return Inner::Identifier;
    }
    if is_elixir_alias(name) {
        return Inner::Alias;
    }
    // A name the tokenizer reads as one alias or identifier token (`Basics`, `Foo?`,
    // `nonode@nohost`, `Ólá`) is not a plain identifier, so it is not callable.
    if is_tokenizable_word(name) {
        return Inner::NotCallable;
    }
    Inner::Other
}

/// The class of an atom name, as `Macro.classify_atom/1` reports it.
pub fn classify_atom(name: &str) -> AtomClass {
    match inner_classify(name) {
        Inner::Alias => AtomClass::Alias,
        Inner::Identifier => AtomClass::Identifier,
        Inner::UnquotedOperator | Inner::NotCallable => AtomClass::Unquoted,
        Inner::QuotedOperator | Inner::Other => AtomClass::Quoted,
    }
}

fn is_identifier_start(c: char) -> bool {
    c == '_' || (c.is_alphabetic() && !c.is_uppercase())
}

fn is_identifier_rest(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// `foo`, `foo?`, `foo!`, `_foo`, with unicode letters from a single script.
fn is_identifier(name: &str) -> bool {
    let body = name.strip_suffix(['?', '!']).unwrap_or(name);
    let mut chars = body.chars();
    matches!(chars.next(), Some(c) if is_identifier_start(c))
        && chars.all(is_identifier_rest)
        && single_script(body)
}

/// The scripts a letter may belong to, as a bit set, for the scripts the tokenizer checks.
/// Characters with no script here (digits, `_`, `µ`) never narrow a name.
fn script_set(c: char) -> Option<u8> {
    const LATIN: u8 = 1;
    const GREEK: u8 = 2;
    const CYRILLIC: u8 = 4;
    match c as u32 {
        0x41..=0x5A | 0x61..=0x7A => Some(LATIN),
        0xC0..=0x24F if c != '\u{D7}' && c != '\u{F7}' => Some(LATIN),
        // U+03BC (mu) is also a Latin letter in the Unicode script extensions.
        0x3BC => Some(GREEK | LATIN),
        0x370..=0x3FF | 0x1F00..=0x1FFF => Some(GREEK),
        0x400..=0x52F => Some(CYRILLIC),
        _ => None,
    }
}

/// Elixir rejects an identifier whose letters, within one `_`-separated part, share no script
/// (`aб`, `ñα`), so such a name is quoted.
fn single_script(name: &str) -> bool {
    name.split('_').all(|part| {
        part.chars()
            .filter_map(script_set)
            .fold(None, |acc: Option<u8>, set| {
                Some(acc.map_or(set, |acc| acc & set))
            })
            .is_none_or(|common| common != 0)
    })
}

/// `Foo` or `Foo.Bar` pieces, which `valid_alias_piece?/1` accepts after `Elixir`.
fn is_alias_piece(piece: &str) -> bool {
    let mut chars = piece.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_uppercase()) && chars.all(is_identifier_rest)
}

/// `Elixir`, `Elixir.Foo`, `Elixir.Foo.Bar`.
fn is_elixir_alias(name: &str) -> bool {
    match name.strip_prefix("Elixir") {
        Some("") => true,
        Some(rest) => rest
            .strip_prefix('.')
            .is_some_and(|pieces| pieces.split('.').all(is_alias_piece)),
        None => false,
    }
}

/// A name the identifier tokenizer consumes whole: an identifier or alias, optionally ending in
/// `?` or `!`, whose characters after the first may include `@`.
fn is_tokenizable_word(name: &str) -> bool {
    let body = name.strip_suffix(['?', '!']).unwrap_or(name);
    let mut chars = body.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_alphabetic())
        && chars.all(|c| is_identifier_rest(c) || c == '@')
        && single_script(body)
}

/// `Macro.inspect_atom(:key, atom)`: the atom as a keyword key, such as `foo:` or `"foo bar":`.
/// The name is the source text of a quoted atom with only its delimiter unescaped, so the quotes in
/// it are escaped again here.
pub fn inspect_atom_key(name: &str) -> String {
    match classify_atom(name) {
        AtomClass::Alias | AtomClass::Quoted => format!("\"{}\":", name.replace('"', "\\\"")),
        _ => format!("{name}:"),
    }
}

/// `Macro.inspect_atom(:remote_call, atom)`: the name of a remote call. A quoted name is its source
/// text, so its escapes are already written, as for a quoted keyword key.
pub fn inspect_remote_call(name: &str) -> String {
    match inner_classify(name) {
        Inner::Identifier | Inner::UnquotedOperator | Inner::QuotedOperator => name.to_string(),
        Inner::NotCallable | Inner::Alias => format!("\"{name}\""),
        Inner::Other => format!("\"{name}\""),
    }
}

/// `list_interpolated?/1`: the entries are binaries or `Kernel.to_string/1` calls.
pub fn list_interpolated(entries: &[Q]) -> bool {
    entries.iter().all(|entry| match entry {
        Q::Node { form, args: Args::List(list), .. } => {
            matches!(remote_parts(form), Some((m, f)) if is_atom(m, "Kernel") && is_atom(f, "to_string")) && list.len() == 1
        }
        Q::Binary(_) => true,
        _ => false,
    })
}

/// The quoted expression inside `Kernel.to_string(quoted)`.
fn to_string_inner(entry: &Q) -> Option<&Q> {
    match entry {
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } => match (remote_parts(form), list.as_slice()) {
            (Some((m, f)), [quoted]) if is_atom(m, "Kernel") && is_atom(f, "to_string") => {
                Some(quoted)
            }
            _ => None,
        },
        _ => None,
    }
}

/// The quoted expression of `"::"(Kernel.to_string(quoted), binary)`.
fn interpolation_inner(entry: &Q) -> Option<&Q> {
    match entry {
        Q::Node {
            form,
            args: Args::List(list),
            ..
        } if is_atom(form, "::") => match list.as_slice() {
            [to_string, Q::Node {
                form: bin,
                args: Args::Context(_),
                ..
            }] if is_atom(bin, "binary") => to_string_inner(to_string),
            _ => None,
        },
        _ => None,
    }
}

/// `interpolated?/1`: the entries are binaries or interpolations.
pub fn interpolated(entries: &[Q]) -> bool {
    entries.iter().all(|entry| match entry {
        Q::Binary(_) => true,
        other => interpolation_inner(other).is_some(),
    })
}

/// `prepend_heredoc_line/1`.
pub fn prepend_heredoc_line(entries: &[Q]) -> Vec<Q> {
    let mut out = entries.to_vec();
    match out.first_mut() {
        Some(Q::Binary(first)) => *first = format!("\n{first}"),
        _ => out.insert(0, Q::Binary("\n".to_string())),
    }
    out
}

/// `list_interpolation_to_algebra/5`.
pub fn list_interpolation_to_algebra(
    entries: &[Q],
    escape: &str,
    state: State,
    acc: Doc,
    last: Doc,
) -> (Doc, State) {
    let mut state = state;
    let mut acc = acc;
    for entry in entries {
        match entry {
            Q::Binary(text) => acc = concat(acc, escape_string(text, escape)),
            other => {
                let quoted =
                    to_string_inner(other).expect("list interpolations are Kernel.to_string calls");
                let (doc, next) = interpolation_to_algebra_block(quoted, state);
                state = next;
                acc = concat(acc, doc);
            }
        }
    }
    (concat(acc, last), state)
}

/// `interpolation_to_algebra/5`.
pub fn interpolation_to_algebra(
    entries: &[Q],
    escape: &str,
    state: State,
    acc: &str,
    last: &str,
) -> (Doc, State) {
    interpolation_to_algebra_docs(entries, escape, state, string(acc), string(last))
}

pub fn interpolation_to_algebra_docs(
    entries: &[Q],
    escape: &str,
    state: State,
    acc: Doc,
    last: Doc,
) -> (Doc, State) {
    let mut state = state;
    let mut acc = acc;
    for entry in entries {
        match entry {
            Q::Binary(text) => acc = concat(acc, escape_string(text, escape)),
            other => {
                let quoted =
                    interpolation_inner(other).expect("interpolations are Kernel.to_string calls");
                let (doc, next) = interpolation_to_algebra_block(quoted, state);
                state = next;
                acc = concat(acc, doc);
            }
        }
    }
    (concat(acc, last), state)
}

/// `interpolation_to_algebra/2`: the block of an interpolation, without line limits.
fn interpolation_to_algebra_block(quoted: &Q, state: State) -> (Doc, State) {
    let skip_eol = state.skip_eol;
    // The comments of an interpolation are never taken: the range is empty.
    let (doc, state) = block_to_algebra(
        quoted,
        MAX_LINE,
        MIN_LINE,
        State {
            skip_eol: true,
            ..state
        },
    );
    (
        no_limit(surround(string("#{"), doc, string("}"))),
        State { skip_eol, ..state },
    )
}

/// `closing_sigil_delimiter/1`.
fn closing_sigil_delimiter(opening: &str) -> Option<&'static str> {
    match opening {
        "(" => Some(")"),
        "[" => Some("]"),
        "{" => Some("}"),
        "<" => Some(">"),
        "\"" => Some("\""),
        "'" => Some("'"),
        "|" => Some("|"),
        "/" => Some("/"),
        _ => None,
    }
}

/// `maybe_sigil_to_algebra/4`. Sigil callbacks (`:sigils` option) are not supported, so the
/// entries are formatted as they are.
pub fn maybe_sigil_to_algebra(
    fun: &str,
    meta: &Meta,
    args: &[Q],
    state: &State,
) -> Option<(Doc, State)> {
    let name = fun.strip_prefix("sigil_")?;
    let [Q::Node {
        form,
        args: Args::List(entries),
        ..
    }, modifiers] = args
    else {
        return None;
    };
    if !is_atom(form, "<<>>") {
        return None;
    }
    let modifiers = match modifiers {
        Q::Charlist(text) => text.clone(),
        Q::List(list) if list.is_empty() => String::new(),
        _ => return None,
    };
    let opening = meta.str("delimiter")?;

    let doc = string(&format!("~{name}{opening}"));
    let state = state.clone();

    if opening == "\"\"\"" || opening == "'''" {
        let closing = concat(string(opening), string(&modifiers));
        let (doc, state) = interpolation_to_algebra_docs(
            &prepend_heredoc_line(entries),
            opening,
            state,
            doc,
            closing,
        );
        return Some((force_unfit(doc), state));
    }

    let escape = closing_sigil_delimiter(opening)?;
    let closing = concat(string(escape), string(&modifiers));
    Some(interpolation_to_algebra_docs(
        entries, escape, state, doc, closing,
    ))
}

/// `escape_heredoc/2`.
pub fn escape_heredoc(text: &str, escape: &str) -> Doc {
    let text = text.replace(escape, &format!("\\{escape}"));
    let mut lines = vec![String::new()];
    lines.extend(text.split('\n').map(str::to_string));
    heredoc_to_algebra(&lines)
}

/// `escape_string/2`. A three-byte escape is a heredoc delimiter.
pub fn escape_string(text: &str, escape: &str) -> Doc {
    let text = text.replace(escape, &format!("\\{escape}"));
    if escape.len() == 3 {
        let lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        return heredoc_to_algebra(&lines);
    }
    let lines: Vec<Doc> = text.split('\n').map(string).collect();
    fold_nested_lines(lines)
}

/// Lines joined with `nest(line(), :reset)`, as `escape_string/2` does for one-quote strings.
fn fold_nested_lines(lines: Vec<Doc>) -> Doc {
    let mut lines = lines.into_iter().rev();
    let Some(mut acc) = lines.next() else {
        return empty();
    };
    for line_doc in lines {
        acc = concat(
            line_doc,
            concat(nest(line(), Nesting::Reset, NestMode::Always), acc),
        );
    }
    acc
}

/// `heredoc_to_algebra/1`. The first element of `lines` is the empty line that opens a heredoc.
fn heredoc_to_algebra(lines: &[String]) -> Doc {
    match lines {
        [only] => string(only),
        [first, rest @ ..] if first.is_empty() => {
            concat(heredoc_line(rest), heredoc_to_algebra(rest))
        }
        [first, rest @ ..] => concat(
            concat(string(first), heredoc_line(rest)),
            heredoc_to_algebra(rest),
        ),
        [] => empty(),
    }
}

/// `heredoc_line/1`.
fn heredoc_line(rest: &[String]) -> Doc {
    match rest {
        [first, _, ..] if first.is_empty() => nest(line(), Nesting::Reset, NestMode::Always),
        [first, _, ..] if first == "\r" => nest(line(), Nesting::Reset, NestMode::Always),
        _ => line(),
    }
}

/// `get_charlist_quotes/2`: the opener and the closing quotes of a charlist.
/// `heredoc` is true for `:heredoc`, otherwise `chunks` are the parts of a regular charlist.
pub fn get_charlist_quotes(
    heredoc: bool,
    chunks: &[String],
    state: &State,
) -> (&'static str, &'static str) {
    if heredoc {
        return if state.migrate_charlists_as_sigils {
            ("~c\"\"\"", "\"\"\"")
        } else {
            ("'''", "'''")
        };
    }
    if !state.migrate_charlists_as_sigils {
        return ("'", "'");
    }
    if chunks.iter().any(|chunk| chunk.contains('"')) {
        ("~c'", "'")
    } else {
        ("~c\"", "\"")
    }
}

/// The literal clause of a charlist `'...'` or `'''...'''`, holding its raw text.
pub fn charlist_literal_to_algebra(meta: &Meta, text: &str, state: State) -> (Doc, State) {
    if meta.str("delimiter") == Some("'''") {
        let (opener, quotes) = get_charlist_quotes(true, &[], &state);
        let doc = concat(
            concat(string(opener), escape_heredoc(text, quotes)),
            string(quotes),
        );
        return (force_unfit(doc), state);
    }
    let (opener, quotes) = get_charlist_quotes(false, &[text.to_string()], &state);
    let doc = concat(
        concat(string(opener), escape_string(text, quotes)),
        string(quotes),
    );
    (doc, state)
}

/// The literal clause of a string `"..."` or `"""..."""`, holding its raw text.
pub fn string_literal_to_algebra(meta: &Meta, text: &str, state: State) -> (Doc, State) {
    if meta.str("delimiter") == Some("\"\"\"") {
        let doc = concat(
            concat(string("\"\"\""), escape_heredoc(text, "\"\"\"")),
            string("\"\"\""),
        );
        return (force_unfit(colored(doc, "string", &state)), state);
    }
    let doc = concat(
        concat(string("\""), escape_string(text, "\"")),
        string("\""),
    );
    (colored(doc, "string", &state), state)
}

/// `atom_to_algebra/3`.
pub fn atom_to_algebra(atom: &str, meta: &Meta, state: &State) -> Doc {
    match atom {
        "true" | "false" => colored(string(atom), "boolean", state),
        "nil" => string("nil"),
        "\\\\" => {
            // Since we parse strings without unescaping, the atoms
            // :\\ and :"\\" have the same representation, so we need
            // to check the delimiter and handle them accordingly.
            let text = match meta.str("delimiter") {
                Some("\"") => ":\"\\\\\"",
                _ => ":\\\\",
            };
            colored(string(text), "atom", state)
        }
        _ => {
            let text = if matches!(
                classify_atom(atom),
                AtomClass::Unquoted | AtomClass::Identifier
            ) {
                format!(":{atom}")
            } else {
                format!(":\"{}\"", atom.replace('"', "\\\""))
            };
            colored(string(&text), "atom", state)
        }
    }
}

/// `integer_to_algebra/2`. `text` is the source token of the integer.
pub fn integer_to_algebra(text: &str, state: &State) -> Doc {
    let formatted = if let Some(rest) = text.strip_prefix("0x") {
        format!("0x{}", rest.to_uppercase())
    } else if text.starts_with("0b") || text.starts_with("0o") || text.starts_with('?') {
        text.to_string()
    } else {
        insert_underscores(text)
    };
    // Elixir colors the number's binary, which is measured in bytes, not graphemes.
    colored(
        string_with_length(&formatted, formatted.len()),
        "number",
        state,
    )
}

/// `float_to_algebra/2`. `text` is the source token of the float.
pub fn float_to_algebra(text: &str, state: &State) -> Doc {
    let (int_part, decimal_part) = text.split_once('.').unwrap_or((text, ""));
    let formatted = format!(
        "{}.{}",
        insert_underscores(int_part),
        decimal_part.to_lowercase()
    );
    // Elixir colors the number's binary, which is measured in bytes, not graphemes.
    colored(
        string_with_length(&formatted, formatted.len()),
        "number",
        state,
    )
}

/// `insert_underscores/1`.
pub fn insert_underscores(digits: &str) -> String {
    if let Some(rest) = digits.strip_prefix('-') {
        return format!("-{}", insert_underscores(rest));
    }
    if digits.contains('_') {
        return digits.to_string();
    }
    let size = digits.len();
    if size >= 6 {
        let offset = size % 3;
        let (prefix, rest) = digits.split_at(offset);
        return do_insert_underscores(prefix.to_string(), rest);
    }
    digits.to_string()
}

fn do_insert_underscores(acc: String, rest: &str) -> String {
    let mut acc = acc;
    let mut rest = rest;
    while !rest.is_empty() {
        let (next, tail) = rest.split_at(3);
        if acc.is_empty() {
            acc = next.to_string();
        } else {
            acc = format!("{acc}_{next}");
        }
        rest = tail;
    }
    acc
}

#[cfg(test)]
mod atom_tests {
    use super::*;

    #[test]
    fn classify_atom_matches_macro_classify_atom() {
        assert_eq!(classify_atom("Basics"), AtomClass::Unquoted);
        assert_eq!(classify_atom("nonode@nohost"), AtomClass::Unquoted);
        assert_eq!(classify_atom("Elixir.Foo"), AtomClass::Alias);
        assert_eq!(classify_atom("Foo.Bar"), AtomClass::Quoted);
        assert_eq!(classify_atom("foo bar"), AtomClass::Quoted);
        assert_eq!(classify_atom("foo?"), AtomClass::Identifier);
        assert_eq!(classify_atom("+"), AtomClass::Unquoted);
        assert_eq!(classify_atom("Ólá"), AtomClass::Unquoted);
        assert_eq!(classify_atom("aб"), AtomClass::Quoted);
        assert_eq!(classify_atom("ñα"), AtomClass::Quoted);
        assert_eq!(classify_atom("ólá"), AtomClass::Identifier);
        assert_eq!(classify_atom("μs"), AtomClass::Identifier);
        assert_eq!(classify_atom("aα_b"), AtomClass::Quoted);
        assert_eq!(classify_atom("ab_ñ"), AtomClass::Identifier);
        assert_eq!(classify_atom("Foo?"), AtomClass::Unquoted);
        assert_eq!(classify_atom("ól@!"), AtomClass::Unquoted);
        assert_eq!(classify_atom("Foo.Bar"), AtomClass::Quoted);
        assert_eq!(classify_atom("//"), AtomClass::Quoted);
    }

    #[test]
    fn remote_call_names_are_quoted_unless_callable() {
        assert_eq!(inspect_remote_call("fun"), "fun");
        assert_eq!(inspect_remote_call("Baz"), "\"Baz\"");
        assert_eq!(inspect_remote_call("nonode@nohost"), "\"nonode@nohost\"");
        assert_eq!(inspect_remote_call("+"), "+");
        assert_eq!(inspect_remote_call("b\\xE2\\x82"), "\"b\\xE2\\x82\"");
    }

    #[test]
    fn integer_literals_are_measured_in_bytes() {
        let src = "defmodule M do\n  def main do\n    :ok = IO.warn([?é, \" and text\"], [])\n  end\nend\n";
        let got = crate::format::format_string(src, 40).unwrap();
        assert_eq!(
            got,
            "defmodule M do\n  def main do\n    :ok =\n      IO.warn([?é, \" and text\"], [])\n  end\nend"
        );
    }
}
