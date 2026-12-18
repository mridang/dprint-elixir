//! A port of Elixir's tokenizer (`elixir_tokenizer.erl`) and of string interpolation
//! (`elixir_interpolation.erl`), with the options `Code.format_string!/2` uses: columns,
//! `unescape: false` (string contents stay raw), and comments collected as
//! `Code.string_to_quoted_with_comments/2` collects them.
//!
//! The tokenizer is one state machine over a `Vec<char>`, so a column is one code point. Erlang
//! prepends tokens to a list; here the most recent token is the last element of `tokens`.
//! Interpolation re-enters the same machine with fresh token and terminator stacks.
//!
//! Not ported: warnings (the formatter never prints them), cursor completion,
//! `static_atoms_encoder`, `existing_atoms_only`, the `unescape: true` path, and Elixir's
//! script-mixing check. Identifiers use XID classes from `unicode-ident` and NFC from
//! `unicode-normalization`, so an identifier that Elixir rejects only for mixing scripts is accepted.

use unicode_ident::{is_xid_continue, is_xid_start};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// The operator families of the Erlang token tuples (`dual_op`, `comp_op`, and so on).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpKind {
    AtOp,
    UnaryOp,
    DualOp,
    MultOp,
    PowerOp,
    ConcatOp,
    RangeOp,
    ArrowOp,
    CompOp,
    RelOp,
    AndOp,
    OrOp,
    XorOp,
    InMatchOp,
    MatchOp,
    TypeOp,
    StabOp,
    PipeOp,
    WhenOp,
    InOp,
    AssocOp,
    TernaryOp,
    CaptureOp,
    EllipsisOp,
}

/// The four string kinds: `"..."`, `'...'`, and their heredoc forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrKind {
    Bin,
    List,
    BinHeredoc,
    ListHeredoc,
}

/// One token kind, mirroring the Erlang token tuple of the same name. Payloads are the atom
/// name or the parts of a string.
#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Identifier(String),
    Alias(String),
    ParenIdentifier(String),
    BracketIdentifier(String),
    DoIdentifier(String),
    BlockIdentifier(String),
    OpIdentifier(String),
    /// `&1`, the capture of an argument.
    CaptureInt(String),
    /// `key:` in a keyword list, with `delimiter` set when the key is quoted.
    KwIdentifier(String),
    KwIdentifierInterp(Vec<Part>),
    Atom(String),
    AtomQuoted(String),
    AtomInterp(Vec<Part>),
    /// `?a`, the code point.
    Char(u32),
    /// An integer in decimal. Erlang integers are unbounded, so the value is kept as digits.
    Int(String),
    Float(f64),
    String(StrKind, Vec<Part>),
    /// `~r/.../flags`; `name` is the atom name, such as `sigil_r`.
    Sigil {
        name: String,
        parts: Vec<Part>,
        modifiers: String,
    },
    Op(OpKind, String),
    /// `.(`, the call through a function value.
    DotCallOp,
    /// Every other two-element tuple: punctuation, `eol`, `,`, `;`, `.`, `%`, `%{}`, `do`, `end`,
    /// `fn`, `true`, `false`, `nil`, `(`, `)`, `[`, `]`, `{`, `}`, `<<`, `>>`.
    Punct(String),
}

/// One piece of a string body: raw text, or an interpolation with its tokens.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Text(String),
    Interpolation {
        line: u32,
        column: u32,
        end_line: u32,
        end_column: u32,
        tokens: Vec<Token>,
    },
}

/// The metadata of a token. Each field is set only where the Erlang token carries it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Meta {
    /// The `previous_was_eol` count of operators and brackets, or the count of `eol`, `,`, `;`.
    pub newlines: Option<u32>,
    /// The source text: identifiers, atoms, numbers, `?x` characters, identifier call names.
    pub text: Option<String>,
    /// The quote of a quoted key, string or atom, or a sigil's delimiter.
    pub delimiter: Option<String>,
    /// The indentation of a heredoc or sigil heredoc.
    pub indentation: Option<i64>,
    /// The closing position of a sigil, or the second location of a merged `not in`.
    pub end: Option<(u32, u32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub line: u32,
    pub column: u32,
    pub meta: Meta,
}

/// A comment, as `Code.string_to_quoted_with_comments/2` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub line: u32,
    pub column: u32,
    pub previous_eol_count: u32,
    pub next_eol_count: u32,
    /// The comment text from `#` up to, not including, the line break.
    pub text: String,
}

/// The result of a successful tokenization.
#[derive(Debug, Clone, PartialEq)]
pub struct Tokenized {
    pub tokens: Vec<Token>,
    pub comments: Vec<Comment>,
}

/// Extra metadata on an error, as the Erlang error tuple carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorMeta {
    pub opening_delimiter: String,
    pub closing_delimiter: Option<String>,
    pub expected_delimiter: String,
    pub end_line: u32,
    pub end_column: u32,
    pub error_type: Option<String>,
}

/// A tokenizer error: the position, the message, the offending token text, and optional metadata.
/// The Erlang message is a `{prefix, suffix}` pair; here the two are joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenError {
    pub line: u32,
    pub column: u32,
    pub message: String,
    pub token: String,
    pub meta: Option<ErrorMeta>,
}

/// Tokenizes `source` the way `Code.format_string!/2` does.
pub fn tokenize(source: &str) -> Result<Tokenized, TokenError> {
    let mut lexer = Lexer::new(source);
    match lexer.run(false)? {
        Stop::Eof => Ok(Tokenized {
            tokens: lexer.tokens,
            comments: lexer.comments,
        }),
        Stop::Brace { .. } => unreachable!("a top-level tokenization never stops at an unmatched brace"),
    }
}

// ---------------------------------------------------------------------------------------------
// Character classes and operator tables (the macros at the top of elixir_tokenizer.erl).
// ---------------------------------------------------------------------------------------------

fn is_hs(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn is_sp(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn is_hex(c: char) -> bool {
    c.is_ascii_hexdigit()
}

fn is_bin(c: char) -> bool {
    c == '0' || c == '1'
}

fn is_oct(c: char) -> bool {
    ('0'..='7').contains(&c)
}

fn is_sigil_delim(c: char) -> bool {
    matches!(c, '/' | '<' | '"' | '\'' | '[' | '(' | '{' | '|')
}

fn is_bidi(c: char) -> bool {
    matches!(
        c as u32,
        0x202A | 0x202B | 0x202D | 0x202E | 0x2066 | 0x2067 | 0x2068 | 0x202C | 0x2069
    )
}

fn is_break(c: char) -> bool {
    matches!(c as u32, 0x0B | 0x0C | 0x0D | 0x85 | 0x2028 | 0x2029)
}

fn sigil_terminator(c: char) -> char {
    match c {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        other => other,
    }
}

fn terminator_of(start: &str) -> &'static str {
    match start {
        "fn" | "do" => "end",
        "(" => ")",
        "[" => "]",
        "{" => "}",
        "<<" => ">>",
        _ => "",
    }
}

/// `unescape_map/1` of elixir_interpolation.erl, for the escapes that name one character.
fn unescape_char(c: char) -> char {
    match c {
        '0' => '\0',
        'a' => '\u{7}',
        'b' => '\u{8}',
        'd' => '\u{7f}',
        'e' => '\u{1b}',
        'f' => '\u{c}',
        'n' => '\n',
        'r' => '\r',
        's' => ' ',
        't' => '\t',
        'v' => '\u{b}',
        other => other,
    }
}

/// The escaped spelling and the name of the control characters `handle_char/1` describes.
fn handle_char(c: char) -> Option<(&'static str, &'static str)> {
    Some(match c as u32 {
        0 => ("\\0", "null byte"),
        7 => ("\\a", "alert"),
        8 => ("\\b", "backspace"),
        127 => ("\\d", "delete"),
        27 => ("\\e", "escape"),
        12 => ("\\f", "form feed"),
        10 => ("\\n", "newline"),
        13 => ("\\r", "carriage return"),
        32 => ("\\s", "space"),
        9 => ("\\t", "tab"),
        11 => ("\\v", "vertical tab"),
        _ => return None,
    })
}

/// Keyword lookup for identifiers (`keyword_or_unsafe_to_atom/5`): the keyword and its family.
fn keyword_kind(text: &str) -> Option<&'static str> {
    Some(match text {
        "fn" | "do" | "end" => "terminator",
        "true" | "false" | "nil" => "token",
        "not" => "unary_op",
        "and" => "and_op",
        "or" => "or_op",
        "when" => "when_op",
        "in" => "in_op",
        "after" | "else" | "catch" | "rescue" => "block",
        _ => return None,
    })
}

fn op_kind_of(name: &str) -> OpKind {
    match name {
        "unary_op" => OpKind::UnaryOp,
        "dual_op" => OpKind::DualOp,
        "mult_op" => OpKind::MultOp,
        "power_op" => OpKind::PowerOp,
        "concat_op" => OpKind::ConcatOp,
        "range_op" => OpKind::RangeOp,
        "arrow_op" => OpKind::ArrowOp,
        "comp_op" => OpKind::CompOp,
        "rel_op" => OpKind::RelOp,
        "and_op" => OpKind::AndOp,
        "or_op" => OpKind::OrOp,
        "xor_op" => OpKind::XorOp,
        "in_match_op" => OpKind::InMatchOp,
        "match_op" => OpKind::MatchOp,
        "type_op" => OpKind::TypeOp,
        "stab_op" => OpKind::StabOp,
        "pipe_op" => OpKind::PipeOp,
        "when_op" => OpKind::WhenOp,
        "in_op" => OpKind::InOp,
        "assoc_op" => OpKind::AssocOp,
        "ternary_op" => OpKind::TernaryOp,
        "capture_op" => OpKind::CaptureOp,
        "ellipsis_op" => OpKind::EllipsisOp,
        _ => OpKind::AtOp,
    }
}

/// The operator families for each two-character and three-character operator.
fn op3_family(s: &str) -> Option<&'static str> {
    Some(match s {
        "~~~" => "unary_op",
        "^^^" => "xor_op",
        "===" | "!==" => "comp_op",
        "&&&" => "and_op",
        "|||" => "or_op",
        "<<<" | ">>>" | "~>>" | "<<~" | "<~>" | "<|>" => "arrow_op",
        "+++" | "---" => "concat_op",
        "..." => "ellipsis_op",
        _ => return None,
    })
}

fn op2_family(s: &str) -> Option<&'static str> {
    Some(match s {
        "==" | "=~" | "!=" => "comp_op",
        "<=" | ">=" => "rel_op",
        "&&" => "and_op",
        "||" => "or_op",
        "|>" | "~>" | "<~" => "arrow_op",
        "<-" | "\\\\" => "in_match_op",
        "++" | "--" | "<>" => "concat_op",
        "**" => "power_op",
        "->" => "stab_op",
        ".." => "range_op",
        "::" => "type_op",
        _ => return None,
    })
}

/// `:` before an operator makes an atom; this is the set of operators that do so.
fn is_atom_operator(s: &str) -> bool {
    matches!(s, "@" | "!" | "^" | "&" | "+" | "-" | "*" | "/" | "<" | ">" | "=" | "|" | ".")
}

/// The decimal spelling of `digits` read in `base`, for integers of any size.
fn to_decimal(digits: &str, base: u32) -> String {
    const LIMB: u64 = 1_000_000_000;
    let mut limbs: Vec<u64> = vec![0];
    for ch in digits.chars() {
        let mut carry = ch.to_digit(base).unwrap_or(0) as u64;
        for limb in limbs.iter_mut() {
            let value = *limb * base as u64 + carry;
            *limb = value % LIMB;
            carry = value / LIMB;
        }
        while carry > 0 {
            limbs.push(carry % LIMB);
            carry /= LIMB;
        }
    }
    let mut out = String::new();
    let mut rest = limbs.iter().rev();
    if let Some(first) = rest.next() {
        out.push_str(&first.to_string());
    }
    for limb in rest {
        out.push_str(&format!("{limb:09}"));
    }
    out
}

/// The `\uXXXX` spelling that Erlang's `~4.16.0B` produces.
fn code_point_hex(c: char) -> String {
    format!("{:04X}", c as u32)
}

/// Erlang's `unexpected_token/5` message for one character.
fn unexpected_message(c: char, column: u32) -> String {
    match handle_char(c) {
        Some((_, explanation)) => format!("{explanation} (column {column}, code point U+{})", code_point_hex(c)),
        None => format!("\"{c}\" (column {column}, code point U+{})", code_point_hex(c)),
    }
}

// ---------------------------------------------------------------------------------------------
// The tokenizer state.
// ---------------------------------------------------------------------------------------------

/// Why a run of the state machine stopped.
enum Stop {
    /// The input ended with no open terminator.
    Eof,
    /// An unmatched `}` inside an interpolation; `pos` is the brace, not yet consumed.
    Brace { line: u32, column: u32, pos: usize },
}

#[derive(Clone)]
struct Opener {
    start: String,
    line: u32,
    column: u32,
    indentation: u32,
}

#[derive(Clone)]
enum Hint {
    Opener { start: String, line: u32 },
    End { line: u32 },
}

/// How a delimited body ends: one character, or a heredoc's three.
#[derive(Clone, Copy)]
enum Last {
    Single(char),
    Triple(char),
}

impl Last {
    fn text(self) -> String {
        match self {
            Last::Single(c) => c.to_string(),
            Last::Triple(c) => format!("{c}{c}{c}"),
        }
    }
}

/// The result of extracting a delimited body.
struct Extracted {
    line: u32,
    column: u32,
    parts: Vec<Part>,
    pos: usize,
}

/// An extraction error. `Str` is the `{string, ...}` form, which the caller turns into a
/// `TokenError` with the opening delimiter. `Tok` is already a complete error.
enum ExtractError {
    Str {
        end_line: u32,
        end_column: u32,
        message: String,
    },
    Tok(TokenError),
}

/// One identifier scanned by the identifier tokenizer.
enum IdKind {
    Alias,
    Identifier,
    Atom,
}

enum Scan {
    Empty,
    /// The identifier stops at a character that cannot continue it; `len` counts up to and
    /// including that character.
    Unexpected { len: usize },
    Found {
        kind: IdKind,
        text: String,
        len: usize,
        ascii: bool,
        at: bool,
        punct: bool,
    },
}

struct Lexer {
    chars: Vec<char>,
    /// `Scope#elixir_tokenizer.column`: the column of a line's first character.
    base_column: u32,
    /// `Scope#elixir_tokenizer.indentation`.
    indentation: u32,
    pos: usize,
    line: u32,
    column: u32,
    tokens: Vec<Token>,
    terminators: Vec<Opener>,
    hints: Vec<Hint>,
    comments: Vec<Comment>,
}

/// The state an interpolation must not leak into the enclosing tokenization.
struct Saved {
    tokens: Vec<Token>,
    terminators: Vec<Opener>,
    indentation: u32,
    hints: Vec<Hint>,
}

impl Lexer {
    fn new(source: &str) -> Lexer {
        Lexer {
            chars: source.chars().collect(),
            base_column: 1,
            indentation: 0,
            pos: 0,
            line: 1,
            column: 1,
            tokens: Vec::new(),
            terminators: Vec::new(),
            hints: Vec::new(),
            comments: Vec::new(),
        }
    }

    fn at(&self, i: usize) -> Option<char> {
        self.chars.get(i).copied()
    }

    fn starts(&self, i: usize, s: &str) -> bool {
        s.chars().enumerate().all(|(k, c)| self.at(i + k) == Some(c))
    }

    fn error(&self, line: u32, column: u32, message: &str, token: &str) -> TokenError {
        TokenError {
            line,
            column,
            message: message.to_string(),
            token: token.to_string(),
            meta: None,
        }
    }

    /// `unexpected_token/5`: the error at the character `p` names.
    fn unexpected_at(&self, p: usize, line: u32, column: u32) -> TokenError {
        let c = self.at(p).unwrap_or(' ');
        self.error(line, column, "unexpected token: ", &unexpected_message(c, column))
    }

    fn push(&mut self, tok: Tok, line: u32, column: u32, meta: Meta) {
        self.tokens.push(Token { tok, line, column, meta });
    }

    fn head_is_punct(&self, name: &str) -> bool {
        matches!(self.tokens.last(), Some(Token { tok: Tok::Punct(p), .. }) if p == name)
    }

    /// `previous_was_eol/1`: the count of a trailing `,`, `;` or eol, or nothing.
    fn previous_was_eol(&self) -> Option<u32> {
        match self.tokens.last() {
            Some(Token { tok: Tok::Punct(p), meta, .. }) if p == "," || p == ";" || p == "eol" => {
                meta.newlines.filter(|count| *count > 0)
            }
            _ => None,
        }
    }

    /// `add_token_with_eol/2`: a non-unary operator or bracket replaces a trailing eol.
    fn add_token_with_eol(&mut self, token: Token) {
        let is_unary = matches!(token.tok, Tok::Op(OpKind::UnaryOp, _));
        if !is_unary && matches!(self.tokens.last(), Some(Token { tok: Tok::Punct(p), .. }) if p == "eol") {
            self.tokens.pop();
        }
        self.tokens.push(token);
    }

    /// `eol/3`: a newline extends a trailing `,`, `;` or eol, or starts a new eol token.
    fn push_eol(&mut self, line: u32, column: u32) {
        match self.tokens.last_mut() {
            Some(Token { tok: Tok::Punct(p), meta, .. }) if p == "," || p == ";" || p == "eol" => {
                meta.newlines = Some(meta.newlines.unwrap_or(0) + 1);
            }
            _ => self.push(
                Tok::Punct("eol".to_string()),
                line,
                column,
                Meta {
                    newlines: Some(1),
                    ..Meta::default()
                },
            ),
        }
    }

    /// `reset_eol/1`: a trailing eol restarts its count at zero, after a comment.
    fn reset_eol(&mut self) {
        if let Some(Token { tok: Tok::Punct(p), meta, .. }) = self.tokens.last_mut() {
            if p == "eol" {
                meta.newlines = Some(0);
            }
        }
    }

    /// `strip_horizontal_space/4`: skips spaces and tabs, and `\` at a line end. Returns the
    /// new position, line and column.
    fn strip_hs(&self, mut p: usize, mut line: u32, mut column: u32) -> (usize, u32, u32) {
        loop {
            match self.at(p) {
                Some(c) if is_hs(c) => {
                    p += 1;
                    column += 1;
                }
                Some('\\') if self.at(p + 1) == Some('\n') && p + 2 < self.chars.len() => {
                    p += 2;
                    line += 1;
                    column = self.base_column;
                }
                Some('\\') if self.starts(p, "\\\r\n") && p + 3 < self.chars.len() => {
                    p += 3;
                    line += 1;
                    column = self.base_column;
                }
                _ => return (p, line, column),
            }
        }
    }

    /// `tokenize_eol/4`: moves past a newline whose `\n` is at `line`, to the next line's first
    /// token, and sets the indentation from its leading spaces.
    fn newline_then(&mut self, p: usize, line: u32) {
        let (p, line, column) = self.strip_hs(p, line + 1, self.base_column);
        self.indentation = column - 1;
        self.pos = p;
        self.line = line;
        self.column = column;
    }

    fn save(&mut self) -> Saved {
        Saved {
            tokens: std::mem::take(&mut self.tokens),
            terminators: std::mem::take(&mut self.terminators),
            indentation: self.indentation,
            hints: self.hints.clone(),
        }
    }

    fn restore(&mut self, saved: Saved) -> Vec<Token> {
        let inner = std::mem::replace(&mut self.tokens, saved.tokens);
        self.terminators = saved.terminators;
        self.indentation = saved.indentation;
        self.hints = saved.hints;
        inner
    }

    fn missing_terminator(&self) -> Option<TokenError> {
        let top = self.terminators.last()?;
        let end = terminator_of(&top.start);
        let hint = self
            .hints
            .iter()
            .find_map(|hint| match hint {
                Hint::Opener { start, line } if *start == top.start => Some(format!(
                    "\nhint: it looks like the \"{}\" on line {} does not have a matching \"{}\"",
                    top.start, line, end
                )),
                _ => None,
            })
            .unwrap_or_default();
        Some(TokenError {
            line: top.line,
            column: top.column,
            message: format!("missing terminator: {end}{hint}"),
            token: String::new(),
            meta: Some(ErrorMeta {
                opening_delimiter: top.start.clone(),
                closing_delimiter: None,
                expected_delimiter: end.to_string(),
                end_line: self.line,
                end_column: self.column,
                error_type: None,
            }),
        })
    }

    /// The main loop: runs `step` until the input ends or an unmatched `}` ends an interpolation.
    fn run(&mut self, interp: bool) -> Result<Stop, TokenError> {
        loop {
            if self.at(self.pos).is_none() {
                if let Some(error) = self.missing_terminator() {
                    return Err(error);
                }
                return Ok(Stop::Eof);
            }
            if let Some(stop) = self.step(interp)? {
                return Ok(stop);
            }
        }
    }

    /// One token, or one run of whitespace, or one error. Returns a stop only for an
    /// interpolation's closing brace.
    fn step(&mut self, interp: bool) -> Result<Option<Stop>, TokenError> {
        let p = self.pos;
        let line = self.line;
        let col = self.column;
        let c = self.chars[p];
        let n1 = self.at(p + 1);
        let n2 = self.at(p + 2);

        // Version control markers, at the start of a line only.
        if col == 1 && self.starts(p, "<<<<<<<") {
            let first: String = self.chars[p..].iter().take_while(|c| **c != '\n' && **c != '\r').collect();
            return Err(self.error(
                line,
                1,
                "found an unexpected version control marker, please resolve the conflicts: ",
                &first,
            ));
        }

        // Base integers: 0x, 0b, 0o.
        if c == '0' {
            match n1 {
                Some('x') if n2.is_some_and(is_hex) => return self.base_integer(p, 16).map(|_| None),
                Some('b') if n2.is_some_and(is_bin) => return self.base_integer(p, 2).map(|_| None),
                Some('o') if n2.is_some_and(is_oct) => return self.base_integer(p, 8).map(|_| None),
                _ => {}
            }
        }

        // Comments.
        if c == '#' {
            self.comment(p, line, col, true)?;
            return Ok(None);
        }

        // Sigils.
        if c == '~' && n1.is_some_and(|x| x.is_ascii_alphabetic()) {
            return self.sigil(p, line, col).map(|_| None);
        }

        // Character literals.
        if c == '?' {
            if n1 == Some('\\') && n2 == Some('\r') {
                return Err(self.error(
                    line,
                    col,
                    "invalid bare carriage return after ?\\, use ?\\r instead: ",
                    "\\u000D",
                ));
            }
            if n1 == Some('\\') {
                if let Some(escaped) = n2 {
                    let value = unescape_char(escaped);
                    let token = format!("?\\{escaped}");
                    return self.char_token(p, 3, value as u32, token, line, col, escaped == '\n');
                }
            }
            if n1 == Some('\r') {
                return Err(self.error(
                    line,
                    col,
                    "invalid bare carriage return after ?, use ?\\r instead: ",
                    "\\u000D",
                ));
            }
            if let Some(ch) = n1 {
                return self.char_token(p, 2, ch as u32, format!("?{ch}"), line, col, ch == '\n');
            }
        }

        // Heredocs.
        if self.starts(p, "\"\"\"") {
            return self.heredoc_token('"', p, line, col).map(|_| None);
        }
        if self.starts(p, "'''") {
            return self.heredoc_token('\'', p, line, col).map(|_| None);
        }

        // Strings.
        if c == '"' || c == '\'' {
            return self.string_token(c, p, line, col).map(|_| None);
        }

        // Keywords written as `name:` with a space after the colon, for operators that are names.
        for (lit, name) in [
            (".:", "."),
            ("<<>>:", "<<>>"),
            ("%{}:", "%{}"),
            ("%:", "%"),
            ("&:", "&"),
            ("{}:", "{}"),
            ("..//:", "..//"),
        ] {
            if self.starts(p, lit) && self.at(p + lit.chars().count()).is_some_and(is_sp) {
                let len = lit.chars().count();
                self.push(
                    Tok::KwIdentifier(name.to_string()),
                    line,
                    col,
                    Meta::default(),
                );
                self.pos = p + len;
                self.column = col + len as u32;
                return Ok(None);
            }
        }

        // Atoms spelled as names of operators.
        for lit in [":<<>>", ":%{}", ":%", ":{}", ":..//"] {
            if self.starts(p, lit) {
                let len = lit.chars().count();
                let name = lit[1..].to_string();
                self.push(Tok::Atom(name), line, col, Meta::default());
                self.pos = p + len;
                self.column = col + len as u32;
                return Ok(None);
            }
        }

        // Three-character operators, and the atoms made from them.
        if c == ':' && p + 3 < self.chars.len() {
            let three: String = self.chars[p + 1..p + 4].iter().collect();
            if op3_family(&three).is_some() {
                self.push(Tok::Atom(three), line, col, Meta::default());
                self.pos = p + 4;
                self.column = col + 4;
                return Ok(None);
            }
        }
        if self.starts(p, ":::") {
            self.push(Tok::Atom("::".to_string()), line, col, Meta::default());
            self.pos = p + 3;
            self.column = col + 3;
            return Ok(None);
        }

        // Two-character operators after a colon make atoms.
        if c == ':' {
            if let (Some(a), Some(b)) = (n1, n2) {
                let two: String = [a, b].iter().collect();
                if op2_family(&two).is_some() && two != "::" {
                    self.push(Tok::Atom(two), line, col, Meta::default());
                    self.pos = p + 3;
                    self.column = col + 3;
                    return Ok(None);
                }
            }
        }
        if c == ':' {
            if let Some(a) = n1 {
                if is_atom_operator(&a.to_string()) {
                    self.push(Tok::Atom(a.to_string()), line, col, Meta::default());
                    self.pos = p + 2;
                    self.column = col + 2;
                    return Ok(None);
                }
            }
        }

        // `=>`.
        if self.starts(p, "=>") {
            let newlines = self.previous_was_eol();
            self.add_token_with_eol(Token {
                tok: Tok::Op(OpKind::AssocOp, "=>".to_string()),
                line,
                column: col,
                meta: Meta {
                    newlines,
                    ..Meta::default()
                },
            });
            self.pos = p + 2;
            self.column = col + 2;
            return Ok(None);
        }

        // `..//`, the function reference, which must be followed by a slash.
        if self.starts(p, "..//") {
            let (q, l, cc) = self.strip_hs(p + 4, line, col + 4);
            if self.at(q) == Some('/') {
                self.push(Tok::Identifier("..//".to_string()), line, col, Meta::default());
                self.pos = q;
                self.line = l;
                self.column = cc;
                return Ok(None);
            }
            return Err(self.unexpected_at(p, line, col));
        }

        // Three-character operators.
        if p + 2 < self.chars.len() {
            let three: String = self.chars[p..p + 3].iter().collect();
            if let Some(family) = op3_family(&three) {
                let kind = op_kind_of(family);
                if family == "unary_op" || family == "ellipsis_op" {
                    return self.unary_op(p + 3, line, col, kind, &three).map(|_| None);
                }
                return self.binary_op(p + 3, line, col, kind, &three).map(|_| None);
            }
        }

        // The comma.
        if c == ',' {
            self.push(
                Tok::Punct(",".to_string()),
                line,
                col,
                Meta {
                    newlines: Some(0),
                    ..Meta::default()
                },
            );
            self.pos = p + 1;
            self.column = col + 1;
            return Ok(None);
        }

        // `<<` and `>>`.
        if c == '<' && n1 == Some('<') {
            self.push_terminator("<<", p + 2, line, col, Meta::default(), interp)?;
            return Ok(None);
        }
        if c == '>' && n1 == Some('>') {
            let meta = Meta {
                newlines: self.previous_was_eol(),
                ..Meta::default()
            };
            self.push_terminator(">>", p + 2, line, col, meta, interp)?;
            return Ok(None);
        }

        // A brace right after `%`, with a space between them.
        if c == '{' && self.head_is_punct("%") {
            return Err(self.error(
                line,
                col,
                "unexpected space between % and {\n\n\
                 If you want to define a map, write %{...}, with no spaces.\n\
                 If you want to define a struct, write %StructName{...}.\n\n\
                 Syntax error before: ",
                "{",
            ));
        }

        // Openers and closers.
        if c == '(' || c == '{' || c == '[' {
            self.push_terminator(&c.to_string(), p + 1, line, col, Meta::default(), interp)?;
            return Ok(None);
        }
        if c == ')' || c == '}' || c == ']' {
            let meta = Meta {
                newlines: self.previous_was_eol(),
                ..Meta::default()
            };
            if c == '}' && interp && self.terminators.is_empty() {
                return Ok(Some(Stop::Brace { line, column: col, pos: p }));
            }
            self.push_terminator(&c.to_string(), p + 1, line, col, meta, interp)?;
            return Ok(None);
        }

        // Two-character operators.
        if c == '/' && n1 == Some('/') {
            let newlines = self.previous_was_eol();
            self.add_token_with_eol(Token {
                tok: Tok::Op(OpKind::TernaryOp, "//".to_string()),
                line,
                column: col,
                meta: Meta {
                    newlines,
                    ..Meta::default()
                },
            });
            self.pos = p + 2;
            self.column = col + 2;
            return Ok(None);
        }
        if let Some(b) = n1 {
            let two: String = [c, b].iter().collect();
            if let Some(family) = op2_family(&two) {
                return self.binary_op(p + 2, line, col, op_kind_of(family), &two).map(|_| None);
            }
        }

        // Single-character `&`, the capture operator, or a function name written `&/`.
        if c == '&' {
            let kind = {
                let (q, _, _) = self.strip_hs(p + 1, line, 0);
                match self.at(q) {
                    Some(d) if d.is_ascii_digit() && q == p + 1 => "capture_int",
                    Some('/') => {
                        let (r, _, _) = self.strip_hs(q + 1, line, 0);
                        if self.at(r) == Some('/') {
                            "capture_op"
                        } else {
                            "identifier"
                        }
                    }
                    _ => "capture_op",
                }
            };
            let meta = Meta::default();
            match kind {
                "capture_int" => self.push(Tok::CaptureInt("&".to_string()), line, col, meta),
                "identifier" => self.push(Tok::Identifier("&".to_string()), line, col, meta),
                _ => self.push(Tok::Op(OpKind::CaptureOp, "&".to_string()), line, col, meta),
            }
            self.pos = p + 1;
            self.column = col + 1;
            return Ok(None);
        }

        // Single-character operators.
        if c == '@' {
            return self.unary_op(p + 1, line, col, OpKind::AtOp, "@").map(|_| None);
        }
        if c == '!' || c == '^' {
            return self.unary_op(p + 1, line, col, OpKind::UnaryOp, &c.to_string()).map(|_| None);
        }
        if c == '+' || c == '-' {
            return self.unary_op(p + 1, line, col, OpKind::DualOp, &c.to_string()).map(|_| None);
        }
        if c == '<' || c == '>' {
            return self.binary_op(p + 1, line, col, OpKind::RelOp, &c.to_string()).map(|_| None);
        }
        if c == '*' || c == '/' {
            return self.binary_op(p + 1, line, col, OpKind::MultOp, &c.to_string()).map(|_| None);
        }
        if c == '=' {
            return self.binary_op(p + 1, line, col, OpKind::MatchOp, "=").map(|_| None);
        }
        if c == '|' {
            return self.binary_op(p + 1, line, col, OpKind::PipeOp, "|").map(|_| None);
        }

        // Quoted atoms.
        if c == ':' && n1.is_some_and(|q| q == '"' || q == '\'') {
            let quote = n1.unwrap_or('"');
            return self.quoted_atom(p, line, col, quote).map(|_| None);
        }

        // Plain atoms.
        if c == ':' {
            return match self.scan_identifier(p + 1, false) {
                Scan::Found { text, len, .. } => {
                    self.check_identifier_length(&text, line, col)?;
                    self.push(Tok::Atom(text.clone()), line, col, Meta {
                        text: Some(text),
                        ..Meta::default()
                    });
                    self.pos = p + 1 + len;
                    self.column = col + 1 + len as u32;
                    Ok(None)
                }
                Scan::Unexpected { len } => Err(self.unexpected_at(p + len, line, col + len as u32)),
                Scan::Empty => Err(self.unexpected_at(p, line, col)),
            };
        }

        // Numbers.
        if c.is_ascii_digit() {
            return self.number(p).map(|_| None);
        }

        // Horizontal space, and the space-sensitive operators it may introduce.
        if is_hs(c) {
            let (q, l, cc) = self.strip_hs(p + 1, line, col + 1);
            self.pos = q;
            self.line = l;
            self.column = cc;
            self.space_sensitive(q, l, cc);
            return Ok(None);
        }

        // Semicolons.
        if c == ';' {
            if self.tokens.is_empty() {
                self.push(
                    Tok::Punct(";".to_string()),
                    line,
                    col,
                    Meta {
                        newlines: Some(0),
                        ..Meta::default()
                    },
                );
                self.pos = p + 1;
                self.column = col + 1;
                return Ok(None);
            }
            if !matches!(self.tokens.last(), Some(Token { tok: Tok::Punct(p), .. }) if p == ";") {
                self.push(
                    Tok::Punct(";".to_string()),
                    line,
                    col,
                    Meta {
                        newlines: Some(0),
                        ..Meta::default()
                    },
                );
                self.pos = p + 1;
                self.column = col + 1;
                return Ok(None);
            }
            return Err(self.unexpected_at(p, line, col));
        }

        // Escapes at the end of a line, and at the end of the input.
        if c == '\\' {
            if n1.is_none() {
                return Err(self.error(line, col, "invalid escape \\ at end of file", ""));
            }
            if n1 == Some('\n') && p + 2 == self.chars.len() {
                return Err(self.error(line, col, "invalid escape \\ at end of file", ""));
            }
            if self.starts(p, "\\\r\n") && p + 3 == self.chars.len() {
                return Err(self.error(line, col, "invalid escape \\ at end of file", ""));
            }
            if n1 == Some('\n') {
                self.newline_then(p + 2, line);
                return Ok(None);
            }
            if self.starts(p, "\\\r\n") {
                self.newline_then(p + 3, line);
                return Ok(None);
            }
        }

        // Line breaks.
        if c == '\n' {
            self.push_eol(line, col);
            self.newline_then(p + 1, line);
            return Ok(None);
        }
        if c == '\r' && n1 == Some('\n') {
            self.push_eol(line, col);
            self.newline_then(p + 2, line);
            return Ok(None);
        }

        // `%`, `%{`, and the errors for `%(` and `%[`.
        if c == '%' {
            match n1 {
                Some('(') | Some('[') => {
                    let token: String = [c, n1.unwrap_or('(')].iter().collect();
                    return Err(self.error(
                        line,
                        col,
                        "expected %{ to define a map, got: ",
                        &token,
                    ));
                }
                Some('{') => {
                    self.push(Tok::Punct("%{}".to_string()), line, col, Meta::default());
                    // Erlang gives the brace the column of the percent sign.
                    self.push_terminator("{", p + 2, line, col, Meta::default(), interp)?;
                    self.column = col + 2;
                    return Ok(None);
                }
                _ => {
                    self.push(Tok::Punct("%".to_string()), line, col, Meta::default());
                    self.pos = p + 1;
                    self.column = col + 1;
                    return Ok(None);
                }
            }
        }

        // The dot, and the call names that follow it.
        if c == '.' {
            return self.dot(p + 1, line, col + 1, line, col).map(|_| None);
        }

        // Identifiers, aliases and keywords.
        self.identifier(p, line, col).map(|_| None)
    }

    /// The character literal `?x`, `?\x`: `len` source characters, one code point value.
    #[allow(clippy::too_many_arguments)]
    fn char_token(
        &mut self,
        p: usize,
        len: usize,
        value: u32,
        token: String,
        line: u32,
        col: u32,
        is_newline: bool,
    ) -> Result<Option<Stop>, TokenError> {
        self.push(
            Tok::Char(value),
            line,
            col,
            Meta {
                text: Some(token),
                ..Meta::default()
            },
        );
        if is_newline {
            // A literal line feed still ends the line, but emits no eol token.
            self.newline_then(p + len, line);
        } else {
            self.pos = p + len;
            self.column = col + len as u32;
        }
        Ok(None)
    }

    /// `unary_op`, `dual_op` and friends: a prefix operator, with no eol bookkeeping. A keyword
    /// argument (`op:`) or a function reference (`op/`) changes the token.
    fn unary_op(&mut self, q: usize, line: u32, col: u32, kind: OpKind, op: &str) -> Result<(), TokenError> {
        if self.at(q) == Some(':') && self.at(q + 1).is_some_and(is_sp) {
            self.push(Tok::KwIdentifier(op.to_string()), line, col, Meta::default());
            self.pos = q + 1;
            self.column = col + op.chars().count() as u32 + 1;
            return Ok(());
        }
        let (r, l, cc) = self.strip_hs(q, line, col + op.chars().count() as u32);
        if self.at(r) == Some('/') {
            self.push(Tok::Identifier(op.to_string()), line, col, Meta::default());
        } else {
            self.push(Tok::Op(kind, op.to_string()), line, col, Meta::default());
        }
        self.pos = r;
        self.line = l;
        self.column = cc;
        Ok(())
    }

    /// `handle_op/8`: an infix operator, which may drop a trailing eol and records one.
    fn binary_op(&mut self, q: usize, line: u32, col: u32, kind: OpKind, op: &str) -> Result<(), TokenError> {
        let len = op.chars().count() as u32;
        if self.at(q) == Some(':') && self.at(q + 1).is_some_and(is_sp) {
            self.push(Tok::KwIdentifier(op.to_string()), line, col, Meta::default());
            self.pos = q + 1;
            self.column = col + len + 1;
            return Ok(());
        }
        let (r, l, cc) = self.strip_hs(q, line, col + len);
        if self.at(r) == Some('/') {
            self.push(Tok::Identifier(op.to_string()), line, col, Meta::default());
        } else {
            let newlines = self.previous_was_eol();
            self.add_token_with_eol(Token {
                tok: Tok::Op(kind, op.to_string()),
                line,
                column: col,
                meta: Meta {
                    newlines,
                    ..Meta::default()
                },
            });
        }
        self.pos = r;
        self.line = l;
        self.column = cc;
        Ok(())
    }

    /// `handle_space_sensitive_tokens/5`: `foo -1` reads `-` as a unary operator on an operator
    /// identifier, and `foo - 1` does not.
    fn space_sensitive(&mut self, q: usize, line: u32, col: u32) {
        let Some(sign) = self.at(q) else { return };
        if sign != '+' && sign != '-' {
            return;
        }
        if self.at(q + 1) == Some(':') && self.at(q + 2).is_some_and(is_sp) {
            return;
        }
        let Some(marker) = self.at(q + 1) else { return };
        let is_identifier = matches!(self.tokens.last(), Some(Token { tok: Tok::Identifier(_), .. }));
        if is_sp(marker) || marker == sign || marker == '/' || marker == '>' || marker == '\\' || !is_identifier {
            return;
        }
        if let Some(Token { tok, .. }) = self.tokens.last_mut() {
            if let Tok::Identifier(name) = tok {
                *tok = Tok::OpIdentifier(std::mem::take(name));
            }
        }
        self.push(
            Tok::Op(OpKind::DualOp, sign.to_string()),
            line,
            col,
            Meta::default(),
        );
        self.pos = q + 1;
        self.column = col + 1;
    }

    /// `handle_terminator/6`: pushes an opening or closing bracket or keyword, checking its match.
    fn push_terminator(
        &mut self,
        name: &str,
        next: usize,
        line: u32,
        col: u32,
        meta: Meta,
        _interp: bool,
    ) -> Result<(), TokenError> {
        if name == "(" {
            if let Some(Token { tok: Tok::Alias(alias), .. }) = self.tokens.last() {
                let alias = alias.clone();
                return Err(self.error(
                    line,
                    col,
                    &format!(
                        "unexpected ( after alias {alias}. Function names and identifiers in Elixir \
                         start with lowercase characters or underscore. For example:\n\n    \
                         hello_world()\n    _starting_with_underscore()\n    numb3rs_are_allowed()\n    \
                         may_finish_with_question_mark?()\n    may_finish_with_exclamation_mark!()\n\n\
                         Unexpected token: "
                    ),
                    "(",
                ));
            }
        }
        self.check_terminator(name, line, col)?;
        self.push(Tok::Punct(name.to_string()), line, col, meta);
        self.pos = next;
        self.column = col + name.chars().count() as u32;
        Ok(())
    }

    /// `check_terminator/3`: the pairing of openers with closers, and the hints for a missing `end`.
    fn check_terminator(&mut self, name: &str, line: u32, col: u32) -> Result<(), TokenError> {
        match name {
            "(" | "[" | "{" | "<<" => {
                self.terminators.push(Opener {
                    start: name.to_string(),
                    line,
                    column: col,
                    indentation: self.indentation,
                });
                Ok(())
            }
            "fn" | "do" => {
                if let Some(top) = self.terminators.last() {
                    if top.start == name && self.indentation <= top.indentation {
                        let hint = Hint::Opener {
                            start: top.start.clone(),
                            line: top.line,
                        };
                        self.hints.push(hint);
                    }
                }
                self.terminators.push(Opener {
                    start: name.to_string(),
                    line,
                    column: col,
                    indentation: self.indentation,
                });
                Ok(())
            }
            "end" if matches!(self.terminators.last(), Some(top) if top.start == "do") => {
                let top = self.terminators.pop().expect("a do is open");
                if self.indentation > top.indentation {
                    self.hints.push(Hint::End { line });
                }
                Ok(())
            }
            "end" | ")" | "]" | "}" | ">>" => match self.terminators.last().cloned() {
                Some(top) => {
                    let expected = terminator_of(&top.start);
                    if expected == name {
                        self.terminators.pop();
                        Ok(())
                    } else {
                        let kind = if name == "end" {
                            "unexpected reserved word: "
                        } else {
                            "unexpected token: "
                        };
                        Err(TokenError {
                            line: top.line,
                            column: top.column,
                            message: kind.to_string(),
                            token: name.to_string(),
                            meta: Some(ErrorMeta {
                                opening_delimiter: top.start.clone(),
                                closing_delimiter: Some(name.to_string()),
                                expected_delimiter: expected.to_string(),
                                end_line: line,
                                end_column: col,
                                error_type: Some("mismatched_delimiter".to_string()),
                            }),
                        })
                    }
                }
                None if name == "end" => {
                    let suffix = self
                        .hints
                        .iter()
                        .find_map(|hint| match hint {
                            Hint::End { line: hint_line } => Some(format!(
                                "\nhint: the \"end\" on line {hint_line} may not have a matching \"do\" \
                                 defined before it (based on indentation)"
                            )),
                            _ => None,
                        })
                        .unwrap_or_default();
                    Err(self.error(line, col, &format!("unexpected reserved word: {suffix}"), "end"))
                }
                None => Err(self.error(line, col, "unexpected token: ", name)),
            },
            _ => Ok(()),
        }
    }

    /// `tokenize_dot/6` and `handle_dot/6`: `.` followed by comments and line breaks, then by an
    /// operator, a call name, a quoted name, `(`, or nothing. `p` is the position after the dot.
    fn dot(&mut self, mut p: usize, mut line: u32, mut col: u32, dot_line: u32, dot_col: u32) -> Result<(), TokenError> {
        loop {
            let (q, l, cc) = self.strip_hs(p, line, col);
            if self.at(q) == Some('#') {
                let (rest, text) = self.comment_text_at(q, l, cc)?;
                self.push_comment(l, cc, rest, text);
                p = rest;
                line = l;
                col = self.base_column;
                continue;
            }
            if self.starts(q, "\r\n") {
                p = q + 2;
                line = l + 1;
                col = self.base_column;
                continue;
            }
            if self.at(q) == Some('\n') {
                p = q + 1;
                line = l + 1;
                col = self.base_column;
                continue;
            }
            return self.handle_dot(q, l, cc, dot_line, dot_col);
        }
    }

    fn handle_dot(&mut self, q: usize, line: u32, col: u32, dot_line: u32, dot_col: u32) -> Result<(), TokenError> {
        let dot_meta = Meta::default();
        let dot_token = |line: u32, column: u32| Token {
            tok: Tok::Punct(".".to_string()),
            line,
            column,
            meta: dot_meta.clone(),
        };
        let c = self.at(q);
        let n1 = self.at(q + 1);
        let n2 = self.at(q + 2);

        // Three-character operators after the dot.
        if let (Some(a), Some(b), Some(d)) = (c, n1, n2) {
            let three: String = [a, b, d].iter().collect();
            if matches!(op3_family(&three), Some(family) if family != "ellipsis_op") {
                return self.call_after_dot(q + 3, line, col, dot_line, dot_col, &three, 3);
            }
        }
        // Two-character operators after the dot.
        if let (Some(a), Some(b)) = (c, n1) {
            let two: String = [a, b].iter().collect();
            if matches!(op2_family(&two), Some(family) if family != "range_op" && family != "stab_op") {
                return self.call_after_dot(q + 2, line, col, dot_line, dot_col, &two, 2);
            }
        }
        // One-character operators after the dot.
        if let Some(a) = c {
            if matches!(a, '@' | '!' | '^' | '&' | '+' | '-' | '*' | '/' | '<' | '>' | '=' | '|') {
                return self.call_after_dot(q + 1, line, col, dot_line, dot_col, &a.to_string(), 1);
            }
        }
        // `.(`, the call of a function value.
        if c == Some('(') {
            self.add_token_with_eol(Token {
                tok: Tok::DotCallOp,
                line: dot_line,
                column: dot_col,
                meta: Meta::default(),
            });
            self.pos = q;
            self.line = line;
            self.column = col;
            return Ok(());
        }
        // A quoted call name.
        if let Some(quote) = c.filter(|x| *x == '"' || *x == '\'') {
            return self.quoted_call(q, line, col, dot_line, dot_col, quote);
        }
        // The dot alone.
        self.add_token_with_eol(dot_token(dot_line, dot_col));
        self.pos = q;
        self.line = line;
        self.column = col;
        Ok(())
    }

    /// `handle_call_identifier/8`: the operator or name after a dot, which becomes a call.
    #[allow(clippy::too_many_arguments)]
    fn call_after_dot(
        &mut self,
        after: usize,
        line: u32,
        col: u32,
        dot_line: u32,
        dot_col: u32,
        op: &str,
        len: usize,
    ) -> Result<(), TokenError> {
        let tok = self.call_token(op, after, line, col);
        self.add_token_with_eol(Token {
            tok: Tok::Punct(".".to_string()),
            line: dot_line,
            column: dot_col,
            meta: Meta::default(),
        });
        self.push(tok, line, col, Meta {
            text: Some(op.to_string()),
            ..Meta::default()
        });
        self.pos = after;
        self.line = line;
        self.column = col + len as u32;
        Ok(())
    }

    /// `check_call_identifier/5`: the name is a paren or bracket call when `(` or `[` follows it.
    fn call_token(&self, name: &str, after: usize, _line: u32, _col: u32) -> Tok {
        match self.at(after) {
            Some('(') => Tok::ParenIdentifier(name.to_string()),
            Some('[') => Tok::BracketIdentifier(name.to_string()),
            _ => Tok::Identifier(name.to_string()),
        }
    }

    /// The quoted call after a dot, such as `foo."bar"`.
    fn quoted_call(
        &mut self,
        q: usize,
        line: u32,
        col: u32,
        dot_line: u32,
        dot_col: u32,
        quote: char,
    ) -> Result<(), TokenError> {
        let extracted = self
            .extract(line, col + 1, true, q + 1, Last::Single(quote))
            .map_err(|e| self.wrap_str(e, format!(" (for function name starting at line {line})"), line, col, quote, quote))?;
        if extracted.parts.len() != 1 {
            return Err(self.error(
                line,
                col,
                "interpolation is not allowed when calling function/macro. Found interpolation in a call starting with: ",
                &quote.to_string(),
            ));
        }
        let Part::Text(name) = &extracted.parts[0] else {
            return Err(self.error(
                line,
                col,
                "interpolation is not allowed when calling function/macro. Found interpolation in a call starting with: ",
                &quote.to_string(),
            ));
        };
        self.check_atom_length(name, line, col)?;
        let name = name.clone();
        let tok = self.call_token(&name, extracted.pos, line, col);
        self.add_token_with_eol(Token {
            tok: Tok::Punct(".".to_string()),
            line: dot_line,
            column: dot_col,
            meta: Meta::default(),
        });
        self.push(tok, line, col, Meta {
            delimiter: Some(quote.to_string()),
            ..Meta::default()
        });
        self.pos = extracted.pos;
        self.line = extracted.line;
        self.column = extracted.column;
        Ok(())
    }

    /// `unsafe_to_atom/4` for a quoted name, a binary: the limit counts bytes.
    fn check_atom_length(&self, text: &str, line: u32, col: u32) -> Result<(), TokenError> {
        if text.len() > 255 {
            return Err(self.error(line, col, "atom length must be less than system limit: ", text));
        }
        Ok(())
    }

    /// `unsafe_to_atom/4` for an unquoted name, a char list: the limit counts code points.
    fn check_identifier_length(&self, text: &str, line: u32, col: u32) -> Result<(), TokenError> {
        if text.chars().count() > 255 {
            return Err(self.error(line, col, "atom length must be less than system limit: ", text));
        }
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // Identifiers.
    // -----------------------------------------------------------------------------------------

    /// The identifier tokenizer (`String.Tokenizer.tokenize/1`), reading from `p`.
    fn scan_identifier(&self, p: usize, _maybe_keyword: bool) -> Scan {
        let Some(head) = self.at(p) else {
            return Scan::Empty;
        };
        let mut acc: Vec<char> = vec![head];
        let mut ascii = head.is_ascii();
        let kind = if head.is_ascii_uppercase() {
            IdKind::Alias
        } else if head.is_ascii_lowercase() || head == '_' {
            IdKind::Identifier
        } else if head.is_uppercase() {
            ascii = false;
            IdKind::Atom
        } else if is_xid_start(head) || nfkc_single(head).is_some_and(is_xid_start) {
            ascii = false;
            IdKind::Identifier
        } else {
            return Scan::Empty;
        };
        let mut at = false;
        let mut punct = false;
        let mut q = p + 1;
        while let Some(c) = self.at(q) {
            if c == '!' || c == '?' {
                acc.push(c);
                punct = true;
                break;
            }
            if c == '@' {
                acc.push(c);
                q += 1;
                at = true;
                continue;
            }
            if c.is_ascii_alphanumeric() || c == '_' {
                acc.push(c);
                q += 1;
                continue;
            }
            if c.is_ascii() {
                break;
            }
            if is_xid_continue(c) || c.is_uppercase() || nfkc_single(c).is_some_and(is_xid_continue) {
                acc.push(c);
                ascii = false;
                q += 1;
                continue;
            }
            return Scan::Unexpected { len: acc.len() + 1 };
        }
        let original: String = acc.iter().collect();
        let text = if ascii {
            original
        } else {
            original.nfkc().collect()
        };
        Scan::Found {
            kind,
            text,
            len: acc.len(),
            ascii,
            at,
            punct,
        }
    }

    /// `tokenize_identifier/5` and the identifier clause of `tokenize/5`.
    fn identifier(&mut self, p: usize, line: u32, col: u32) -> Result<(), TokenError> {
        let maybe_keyword = !matches!(self.tokens.last(), Some(Token { tok: Tok::Punct(d), .. }) if d == ".");
        match self.scan_identifier(p, maybe_keyword) {
            Scan::Empty => Err(self.unexpected_at(p, line, col)),
            Scan::Unexpected { len } => Err(self.unexpected_at(p + len - 1, line, col + len as u32 - 1)),
            Scan::Found { kind, text, len, ascii, at, punct } => {
                let q = p + len;
                let rest_is_keyword_ok = match self.at(q) {
                    Some(':') => self.at(q + 1) == Some(':'),
                    _ => true,
                };
                if maybe_keyword && rest_is_keyword_ok {
                    if let Some(family) = keyword_kind(&text) {
                        return self.keyword(family, &text, p + len, line, col, len);
                    }
                }
                        let rest = self.at(q);
                if rest == Some(':') && self.at(q + 1).is_some_and(is_sp) {
                    self.check_identifier_length(&text, line, col)?;
                    self.push(Tok::KwIdentifier(text.clone()), line, col, Meta {
                        text: Some(text),
                        ..Meta::default()
                    });
                    self.pos = q + 1;
                    self.column = col + len as u32 + 1;
                    return Ok(());
                }
                if rest == Some(':') && self.at(q + 1).is_some() && self.at(q + 1) != Some(':') {
                    return Err(self.error(
                        line,
                        col,
                        "keyword argument must be followed by space after: ",
                        &format!("{text}:"),
                    ));
                }
                if at {
                    let c = if matches!(kind, IdKind::Alias) { "alias" } else { "identifier" };
                    return Err(self.error(
                        line,
                        col,
                        &format!("invalid character \"@\" (code point U+0040) in {c}: "),
                        &text,
                    ));
                }
                if text == "__aliases__" || text == "__block__" {
                    return Err(self.error(line, col, "reserved token: ", &text));
                }
                match kind {
                    IdKind::Alias => {
                        if !ascii || punct {
                            let invalid = text.chars().find(|c| (*c < 'A') || (*c > '\u{7f}')).unwrap_or('!');
                            return Err(self.error(
                                line,
                                col,
                                &format!(
                                    "invalid character \"{invalid}\" (code point U+{}) in alias (only ASCII characters, without punctuation, are allowed): ",
                                    code_point_hex(invalid)
                                ),
                                &text,
                            ));
                        }
                        self.check_identifier_length(&text, line, col)?;
                        self.push(Tok::Alias(text.clone()), line, col, Meta {
                            text: Some(text),
                            ..Meta::default()
                        });
                    }
                    IdKind::Identifier => {
                        self.check_identifier_length(&text, line, col)?;
                        let tok = self.call_token(&text, q, line, col);
                        self.push(tok, line, col, Meta {
                            text: Some(text),
                            ..Meta::default()
                        });
                    }
                    IdKind::Atom => return Err(self.unexpected_at(p, line, col)),
                }
                self.pos = q;
                self.column = col + len as u32;
                Ok(())
            }
        }
    }

    /// `tokenize_keyword/8`: `fn`, `do`, `end`, `true`, `not`, `and`, `in` and the block words.
    fn keyword(&mut self, family: &str, text: &str, q: usize, line: u32, col: u32, len: usize) -> Result<(), TokenError> {
        let after = col + len as u32;
        match family {
            "terminator" => {
                if text == "do" {
                    if let Some(Token { tok: Tok::Identifier(name), meta, line: il, column: ic }) = self.tokens.last().cloned() {
                        self.tokens.pop();
                        self.tokens.push(Token {
                            tok: Tok::DoIdentifier(name),
                            line: il,
                            column: ic,
                            meta,
                        });
                    } else if matches!(self.tokens.last(), Some(Token { tok: Tok::Punct(f), .. }) if f == "fn") {
                        return Err(self.error(
                            line,
                            col,
                            "unexpected reserved word: . Anonymous functions are written as:\n\n    fn pattern -> expression end\n\nPlease remove the \"do\" keyword",
                            "do",
                        ));
                    } else if !self.is_valid_do() {
                        return Err(self.error(
                            line,
                            col,
                            "unexpected reserved word: . In case you wanted to write a \"do\" expression, you must either use do-blocks or separate the keyword argument with comma. For example, you should either write:\n\n    if some_condition? do\n      :this\n    else\n      :that\n    end\n\nor the equivalent construct:\n\n    if(some_condition?, do: :this, else: :that)\n\nwhere \"some_condition?\" is the first argument and the second argument is a keyword list.\n\nYou may see this error if you forget a trailing comma before the \"do\" in a \"do\" block",
                            "do",
                        ));
                    }
                    // `do` after a line break drops the eol token, as an operator does.
                    if matches!(self.tokens.last(), Some(Token { tok: Tok::Punct(e), .. }) if e == "eol") {
                        self.tokens.pop();
                    }
                }
                self.check_terminator(text, line, col)?;
                self.push(Tok::Punct(text.to_string()), line, col, Meta::default());
                self.pos = q;
                self.column = after;
                Ok(())
            }
            "token" => {
                self.push(Tok::Punct(text.to_string()), line, col, Meta::default());
                self.pos = q;
                self.column = after;
                Ok(())
            }
            "block" => {
                self.push(Tok::BlockIdentifier(text.to_string()), line, col, Meta::default());
                self.pos = q;
                self.column = after;
                Ok(())
            }
            _ => {
                let mut strip_pos = q;
                let (r, _, _) = self.strip_hs(strip_pos, line, col);
                strip_pos = r;
                if self.at(strip_pos) == Some('/') {
                    self.push(Tok::Identifier(text.to_string()), line, col, Meta::default());
                } else {
                    let newlines = self.previous_was_eol();
                    let kind = op_kind_of(family);
                    let merged_not = matches!(family, "in_op")
                        && matches!(self.tokens.last(), Some(Token { tok: Tok::Op(OpKind::UnaryOp, n), .. }) if n == "not");
                    if merged_not {
                        let not = self.tokens.pop().expect("a not is open");
                        self.add_token_with_eol(Token {
                            tok: Tok::Op(OpKind::InOp, "not in".to_string()),
                            line: not.line,
                            column: not.column,
                            meta: Meta {
                                newlines: not.meta.newlines,
                                end: Some((line, col)),
                                ..Meta::default()
                            },
                        });
                    } else {
                        self.add_token_with_eol(Token {
                            tok: Tok::Op(kind, text.to_string()),
                            line,
                            column: col,
                            meta: Meta {
                                newlines,
                                ..Meta::default()
                            },
                        });
                    }
                }
                self.pos = q;
                self.column = after;
                Ok(())
            }
        }
    }

    /// `is_valid_do/1`: a `do` may not follow a comma, a semicolon, or one of the block
    /// operators, which would make it a keyword argument instead.
    fn is_valid_do(&self) -> bool {
        match self.tokens.last() {
            Some(Token { tok: Tok::Punct(p), .. }) if p == "," || p == ";" => false,
            Some(Token { tok: Tok::Op(_, name), .. }) => {
                !matches!(name.as_str(), "not" | "and" | "or" | "when" | "in")
            }
            Some(Token { tok: Tok::BlockIdentifier(_), .. }) => false,
            _ => true,
        }
    }

    // -----------------------------------------------------------------------------------------
    // Numbers.
    // -----------------------------------------------------------------------------------------

    /// `tokenize_base_integer/9` with the `0x`, `0b` or `0o` prefix at `p`.
    fn base_integer(&mut self, p: usize, base: u32) -> Result<(), TokenError> {
        let line = self.line;
        let col = self.column;
        let mut q = p + 2;
        let mut digits = String::new();
        let mut original = String::from(&self.chars[p..p + 2].iter().collect::<String>());
        while let Some(c) = self.at(q) {
            if c.is_digit(base) {
                digits.push(c);
                original.push(c);
                q += 1;
            } else if c == '_' && self.at(q + 1).is_some_and(|d| d.is_digit(base)) {
                original.push('_');
                let d = self.at(q + 1).unwrap_or('0');
                digits.push(d);
                original.push(d);
                q += 2;
            } else {
                break;
            }
        }
        let value = to_decimal(&digits, base);
        self.push(Tok::Int(value), line, col, Meta {
            text: Some(original),
            ..Meta::default()
        });
        self.pos = q;
        self.column = col + (q - p) as u32;
        Ok(())
    }

    /// `tokenize_number/5` and the number clauses of `tokenize/5`, for a number starting at `p`.
    fn number(&mut self, p: usize) -> Result<(), TokenError> {
        let line = self.line;
        let col = self.column;
        let mut q = p + 1;
        let mut original = String::new();
        original.push(self.chars[p]);
        let mut digits = String::new();
        digits.push(self.chars[p]);
        let mut is_float = false;
        loop {
            let Some(c) = self.at(q) else { break };
            let next = self.at(q + 1);
            if c == '.' && !is_float && next.is_some_and(|d| d.is_ascii_digit()) {
                let d = next.unwrap_or('0');
                original.push('.');
                original.push(d);
                digits.push('.');
                digits.push(d);
                is_float = true;
                q += 2;
            } else if c == '_' && next.is_some_and(|d| d.is_ascii_digit()) {
                let d = next.unwrap_or('0');
                original.push('_');
                original.push(d);
                digits.push(d);
                q += 2;
            } else if is_float && (c == 'e' || c == 'E') && next.is_some_and(|s| s == '+' || s == '-')
                && self.at(q + 2).is_some_and(|d| d.is_ascii_digit())
            {
                let s = next.unwrap_or('+');
                let d = self.at(q + 2).unwrap_or('0');
                original.push(c);
                original.push(s);
                original.push(d);
                digits.push(c);
                digits.push(s);
                digits.push(d);
                q += 3;
            } else if is_float && (c == 'e' || c == 'E') && next.is_some_and(|d| d.is_ascii_digit()) {
                let d = next.unwrap_or('0');
                original.push(c);
                original.push(d);
                digits.push(c);
                digits.push(d);
                q += 2;
            } else if c.is_ascii_digit() {
                original.push(c);
                digits.push(c);
                q += 1;
            } else {
                break;
            }
        }
        if let Some(i) = self.at(q).filter(|c| c.is_ascii_alphabetic() || *c == '_') {
            return Err(self.error(
                line,
                col,
                &format!(
                    "invalid character \"{i}\" after number {original}. If you intended to write a number, make sure to separate the number from the character (using comma, space, etc). If you meant to write a function name or a variable, note that identifiers in Elixir cannot start with numbers. Unexpected token: "
                ),
                &i.to_string(),
            ));
        }
        let length = (q - p) as u32;
        if is_float {
            match digits.parse::<f64>() {
                Ok(value) if value.is_finite() => {
                    self.push(Tok::Float(value), line, col, Meta {
                        text: Some(original),
                        ..Meta::default()
                    });
                }
                _ => {
                    return Err(self.error(line, col, "invalid float number ", &original));
                }
            }
        } else {
            self.push(Tok::Int(to_decimal(&digits, 10)), line, col, Meta {
                text: Some(original),
                ..Meta::default()
            });
        }
        self.pos = q;
        self.column = col + length;
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // Comments.
    // -----------------------------------------------------------------------------------------

    /// A comment token at `p`. `Lexer::comment` is the form used from the main loop.
    fn comment(&mut self, p: usize, line: u32, col: u32, reset: bool) -> Result<(), TokenError> {
        let (rest, text) = self.comment_text_at(p, line, col)?;
        self.push_comment(line, col, rest, text);
        if reset {
            self.reset_eol();
        }
        self.pos = rest;
        self.line = line;
        self.column = col;
        Ok(())
    }

    /// `comment_text` with the error positioned at the comment's own location.
    fn comment_text_at(&self, p: usize, line: u32, col: u32) -> Result<(usize, String), TokenError> {
        let mut q = p;
        let mut text = String::new();
        while let Some(c) = self.at(q) {
            if c == '\n' || (c == '\r' && self.at(q + 1) == Some('\n')) {
                break;
            }
            if is_bidi(c) {
                return Err(self.error(line, col, "invalid bidirectional formatting character in comment: ", &format!("\\u{}", code_point_hex(c))));
            }
            if is_break(c) {
                return Err(self.error(line, col, "invalid line break character in comment: ", &format!("\\u{}", code_point_hex(c))));
            }
            text.push(c);
            q += 1;
        }
        Ok((q, text))
    }

    /// `preserve_comments/6` of `Code.string_to_quoted_with_comments/2`.
    fn push_comment(&mut self, line: u32, col: u32, rest: usize, text: String) {
        let previous = match self.tokens.last() {
            Some(Token { tok: Tok::Punct(p), meta, .. }) if (p == "eol" || p == "," || p == ";") && meta.newlines.unwrap_or(0) > 0 => {
                meta.newlines.unwrap_or(0)
            }
            None => 1,
            _ => 0,
        };
        let distance = self
            .comments
            .last()
            .map(|last| line.saturating_sub(last.line));
        let previous_eol_count = match distance {
            Some(d) => previous.min(d),
            None => previous,
        };
        let mut next = 0;
        let mut q = rest;
        loop {
            match self.at(q) {
                Some(' ') | Some('\t') => q += 1,
                Some('\n') => {
                    next += 1;
                    q += 1;
                }
                Some('\r') if self.at(q + 1) == Some('\n') => {
                    next += 1;
                    q += 2;
                }
                _ => break,
            }
        }
        self.comments.push(Comment {
            line,
            column: col,
            previous_eol_count,
            next_eol_count: next,
            text,
        });
    }

    // -----------------------------------------------------------------------------------------
    // Strings, heredocs, sigils, and quoted atoms.
    // -----------------------------------------------------------------------------------------

    /// `handle_strings/6`: a string at quote position `p` (`column` is that quote's column).
    fn string_token(&mut self, quote: char, p: usize, line: u32, col: u32) -> Result<(), TokenError> {
        let extracted = self
            .extract(line, col + 1, true, p + 1, Last::Single(quote))
            .map_err(|e| self.wrap_str(e, format!(" (for string starting at line {line})"), line, col, quote, quote))?;
        let kind = if quote == '"' { StrKind::Bin } else { StrKind::List };
        if self.at(extracted.pos) == Some(':') && self.at(extracted.pos + 1).is_some_and(is_sp) {
            let token_column = col;
            let key = match extracted.parts.as_slice() {
                [Part::Text(text)] => {
                    self.check_atom_length(text, line, token_column)?;
                    Tok::KwIdentifier(text.clone())
                }
                _ => Tok::KwIdentifierInterp(extracted.parts.clone()),
            };
            self.push(key, line, token_column, Meta {
                delimiter: Some(quote.to_string()),
                ..Meta::default()
            });
            self.pos = extracted.pos + 1;
            self.line = extracted.line;
            self.column = extracted.column + 1;
            return Ok(());
        }
        self.push(Tok::String(kind, extracted.parts), line, col, Meta::default());
        self.pos = extracted.pos;
        self.line = extracted.line;
        self.column = extracted.column;
        Ok(())
    }

    /// `handle_heredocs/6` for the `"""` or `'''` at `p`.
    fn heredoc_token(&mut self, quote: char, p: usize, line: u32, col: u32) -> Result<(), TokenError> {
        let out = self.heredoc(quote, p + 3, line, col, true)?;
        let kind = if quote == '"' { StrKind::BinHeredoc } else { StrKind::ListHeredoc };
        self.push(Tok::String(kind, out.parts), line, col, Meta {
            indentation: Some(out.indentation),
            ..Meta::default()
        });
        self.pos = out.pos;
        self.line = out.line;
        self.column = out.column;
        Ok(())
    }

    /// `extract_heredoc_with_interpolation/6`: the body of a heredoc whose opening delimiter ends
    /// just before `start`. `col` is the column of the opening delimiter.
    fn heredoc(&mut self, quote: char, start: usize, line: u32, col: u32, interp: bool) -> Result<HeredocOut, TokenError> {
        let triple = format!("{quote}{quote}{quote}");
        let mut q = start;
        while self.at(q).is_some_and(is_hs) {
            q += 1;
        }
        let newline = match self.at(q) {
            Some('\n') => q,
            Some('\r') if self.at(q + 1) == Some('\n') => q + 1,
            _ => {
                return Err(self.error(
                    line,
                    col + 3,
                    "heredoc allows only whitespace characters followed by a new line after opening ",
                    &triple,
                ));
            }
        };
        let extracted = self
            .extract(line, col, interp, newline, Last::Triple(quote))
            .map_err(|e| self.wrap_str(e, format!(" (for heredoc starting at line {line})"), line, col, &triple, &triple))?;
        let indentation = extracted.column as i64 - self.base_column as i64 - 3;
        let mut parts = Vec::with_capacity(extracted.parts.len());
        for part in extracted.parts {
            match part {
                Part::Text(text) => parts.push(Part::Text(trim_heredoc_text(&text, indentation))),
                other => parts.push(other),
            }
        }
        if let Some(Part::Text(first)) = parts.first_mut() {
            if first.starts_with('\n') {
                first.remove(0);
            }
        }
        Ok(HeredocOut {
            line: extracted.line,
            column: extracted.column,
            pos: extracted.pos,
            parts,
            indentation,
        })
    }

    /// `sigil_terminator`-delimited sigils: `~name<delim>...<closing>modifiers`, starting at `p`.
    fn sigil(&mut self, p: usize, line: u32, col: u32) -> Result<(), TokenError> {
        let mut q = p + 1;
        let mut name = String::new();
        let first = self.at(q).unwrap_or('a');
        name.push(first);
        q += 1;
        if first.is_ascii_lowercase() {
            if self.at(q).is_some_and(|c| c.is_ascii_lowercase()) {
                return Err(self.sigil_name_error(p, line, col));
            }
        } else {
            while let Some(c) = self.at(q).filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
                name.push(c);
                q += 1;
            }
            if self.at(q).is_some_and(|c| c.is_ascii_lowercase()) {
                return Err(self.sigil_name_error(p, line, col));
            }
        }
        let column_after_name = col + 1 + (q - (p + 1)) as u32;
        let Some(delim) = self.at(q) else {
            return Err(self.error(
                line,
                column_after_name,
                &format!("missing opening delimiter for sigil ~{name}"),
                "",
            ));
        };
        let interp = first.is_ascii_lowercase();
        let delim_col = column_after_name;
        if self.starts(q, "\"\"\"") || self.starts(q, "'''") {
            let quote = delim;
            let out = self.heredoc(quote, q + 3, line, delim_col, interp)?;
            return self.sigil_token(
                &name,
                line,
                col,
                delim_col,
                out.line,
                out.column,
                out.pos,
                out.parts,
                Some(out.indentation),
                format!("{quote}{quote}{quote}"),
            );
        }
        if is_sigil_delim(delim) {
            let closing = sigil_terminator(delim);
            let extracted = self
                .extract(line, delim_col + 1, interp, q + 1, Last::Single(closing))
                .map_err(|e| {
                    self.wrap_str(
                        e,
                        format!(" (for sigil ~{name} starting at line {line})"),
                        line,
                        delim_col,
                        delim,
                        closing,
                    )
                })?;
            return self.sigil_token(
                &name,
                line,
                col,
                delim_col,
                extracted.line,
                extracted.column,
                extracted.pos,
                extracted.parts,
                None,
                delim.to_string(),
            );
        }
        let message = format!(
            "\"{delim}\" (column {delim_col}, code point U+{}). The available delimiters are: //, ||, \"\", '', (), [], {{}}, <>",
            code_point_hex(delim)
        );
        Err(self.error(
            line,
            delim_col.saturating_sub(1 + name.chars().count() as u32),
            "invalid sigil delimiter: ",
            &message,
        ))
    }

    fn sigil_name_error(&self, p: usize, line: u32, col: u32) -> TokenError {
        let rest: String = self.chars[p..].iter().collect();
        self.error(
            line,
            col,
            "invalid sigil name, it should be either a one-letter lowercase letter or an uppercase letter optionally followed by uppercase letters and digits, got: ",
            &rest,
        )
    }

    /// `add_sigil_token/12`: the sigil token, with its modifiers collected after the closing delimiter.
    #[allow(clippy::too_many_arguments)]
    fn sigil_token(
        &mut self,
        name: &str,
        line: u32,
        _col: u32,
        delim_col: u32,
        end_line: u32,
        end_column: u32,
        pos: usize,
        parts: Vec<Part>,
        indentation: Option<i64>,
        delimiter: String,
    ) -> Result<(), TokenError> {
        let token_column = delim_col - 1 - name.chars().count() as u32;
        let mut q = pos;
        let mut modifiers = String::new();
        while let Some(c) = self.at(q).filter(|c| c.is_ascii_alphanumeric()) {
            modifiers.push(c);
            q += 1;
        }
        let end_column_with_modifiers = end_column + modifiers.len() as u32;
        self.push(
            Tok::Sigil {
                name: format!("sigil_{name}"),
                parts,
                modifiers,
            },
            line,
            token_column,
            Meta {
                delimiter: Some(delimiter),
                indentation,
                end: Some((end_line, end_column_with_modifiers)),
                ..Meta::default()
            },
        );
        self.pos = q;
        self.line = end_line;
        self.column = end_column_with_modifiers;
        Ok(())
    }

    /// `:"..."`, a quoted atom at the colon `p`.
    fn quoted_atom(&mut self, p: usize, line: u32, col: u32, quote: char) -> Result<(), TokenError> {
        let extracted = self
            .extract(line, col + 2, true, p + 2, Last::Single(quote))
            .map_err(|e| self.wrap_str(e, format!(" (for atom starting at line {line})"), line, col + 1, quote, quote))?;
        let meta = Meta {
            delimiter: Some(quote.to_string()),
            ..Meta::default()
        };
        let tok = match extracted.parts.as_slice() {
            [Part::Text(text)] => {
                self.check_atom_length(text, line, col)?;
                Tok::AtomQuoted(text.clone())
            }
            _ => Tok::AtomInterp(extracted.parts),
        };
        self.push(tok, line, col, meta);
        self.pos = extracted.pos;
        self.line = extracted.line;
        self.column = extracted.column;
        Ok(())
    }

    /// Converts an extraction error to a `TokenError`, adding the delimiter to a `Str` error.
    fn wrap_str(&self, error: ExtractError, suffix: String, line: u32, col: u32, open: impl ToString, close: impl ToString) -> TokenError {
        match error {
            ExtractError::Tok(e) => e,
            ExtractError::Str {
                end_line,
                end_column,
                message,
            } => TokenError {
                line,
                column: col,
                message: format!("{message}{suffix}"),
                token: String::new(),
                meta: Some(ErrorMeta {
                    opening_delimiter: open.to_string(),
                    closing_delimiter: None,
                    expected_delimiter: close.to_string(),
                    end_line,
                    end_column,
                    error_type: None,
                }),
            },
        }
    }

    // -----------------------------------------------------------------------------------------
    // Extraction of a delimited body (elixir_interpolation:extract/6).
    // -----------------------------------------------------------------------------------------

    /// Reads a body from `start` up to `last`, with `#{...}` interpolation when `interp`.
    /// `line` and `column` are where the body's first character is.
    fn extract(&mut self, line0: u32, column0: u32, interp: bool, start: usize, last: Last) -> Result<Extracted, ExtractError> {
        let (mut line, mut column, mut p) = (line0, column0, start);
        let mut buffer: Vec<char> = Vec::new();
        let mut output: Vec<Part> = Vec::new();
        loop {
            let Some(c) = self.at(p) else {
                return Err(ExtractError::Str {
                    end_line: line,
                    end_column: column,
                    message: format!("missing terminator: {}", last.text()),
                });
            };
            let n1 = self.at(p + 1);
            let n2 = self.at(p + 2);

            if let Last::Single(l) = last {
                if c == l {
                    return Ok(finish(p + 1, line, column + 1, buffer, output));
                }
            }

            // Line breaks, including the escaped ones.
            let newline = if c == '\\' && n1 == Some('\r') && n2 == Some('\n') {
                Some((3, vec!['\\', '\r', '\n']))
            } else if c == '\\' && n1 == Some('\n') {
                Some((2, vec!['\\', '\n']))
            } else if c == '\r' && n1 == Some('\n') {
                Some((2, vec!['\r', '\n']))
            } else if c == '\n' {
                Some((1, vec!['\n']))
            } else {
                None
            };
            if let Some((len, chars)) = newline {
                buffer.extend(chars);
                match self.after_newline(p + len, line, last, &mut buffer) {
                    Nl::Done { p: q, line: l, column: cc } => {
                        return Ok(finish(q, l, cc, buffer, output));
                    }
                    Nl::Continue { p: q, line: l, column: cc } => {
                        p = q;
                        line = l;
                        column = cc;
                        continue;
                    }
                }
            }

            // An escaped closing delimiter.
            if let Last::Single(l) = last {
                if c == '\\' && n1 == Some(l) {
                    buffer.push(l);
                    column += 2;
                    p += 2;
                    continue;
                }
            }
            if let Last::Triple(h) = last {
                if c == '\\' && self.starts(p + 1, &format!("{h}{h}{h}")) {
                    buffer.extend([h, h, h]);
                    column += 4;
                    p += 4;
                    continue;
                }
            }

            // Interpolation, and the escape that keeps `#{` literal.
            if interp && c == '\\' && n1 == Some('#') && n2 == Some('{') {
                buffer.extend(['\\', '#', '{']);
                column += 3;
                p += 3;
                continue;
            }
            if interp && c == '#' && n1 == Some('{') {
                if !buffer.is_empty() {
                    output.push(Part::Text(buffer.drain(..).collect()));
                }
                let saved = self.save();
                self.pos = p + 2;
                self.line = line;
                self.column = column + 2;
                let result = self.run(true);
                let inner = self.restore(saved);
                match result {
                    Ok(Stop::Brace { line: end_line, column: end_column, pos: brace }) => {
                        output.push(Part::Interpolation {
                            line,
                            column,
                            end_line,
                            end_column,
                            tokens: inner,
                        });
                        p = brace + 1;
                        line = end_line;
                        column = end_column + 1;
                        continue;
                    }
                    Ok(Stop::Eof) => {
                        return Err(ExtractError::Str {
                            end_line: line,
                            end_column: column,
                            message: "missing interpolation terminator: \"}\"".to_string(),
                        }
                        );
                    }
                    Err(error) => return Err(ExtractError::Tok(error)),
                }
            }

            // A backslash keeps the next character as written.
            if c == '\\' {
                buffer.push('\\');
                let next = self.extract_char(p + 1, line, column + 1, &mut buffer)?;
                p = next;
                column += 2;
                continue;
            }

            // Plain characters, two at a time while both are Latin-1 (as the Erlang clause does).
            if let Some(next_char) = n1 {
                if (c as u32) <= 255 && (next_char as u32) <= 255 && !is_break(c) {
                    buffer.push(c);
                    column += 1;
                    p += 1;
                    continue;
                }
            }

            // Any other character, or a grapheme cluster.
            let next = self.extract_char(p, line, column, &mut buffer)?;
            p = next;
            column += 1;
        }
    }

    /// `extract_char/8`: one grapheme cluster at `p`, appended to `buffer`. Returns the next position.
    fn extract_char(&self, p: usize, line: u32, column: u32, buffer: &mut Vec<char>) -> Result<usize, ExtractError> {
        let Some(first) = self.at(p) else {
            return Err(ExtractError::Str {
                end_line: line,
                end_column: column,
                message: "missing terminator".to_string(),
            }
            );
        };
        let len = self.grapheme_len(p);
        if len == 1 && (is_bidi(first) || is_break(first)) {
            let token = format!("\\u{}", code_point_hex(first));
            let message = if is_bidi(first) {
                "invalid bidirectional formatting character in string: "
            } else {
                "invalid line break character in string: "
            };
            let suffix = format!(". If you want to use such character, use it in its escaped {token} form instead");
            return Err(ExtractError::Tok(TokenError {
                line,
                column,
                message: format!("{message}{suffix}"),
                token,
                meta: None,
            }));
        }
        buffer.extend(self.chars[p..p + len].iter().copied());
        Ok(p + len)
    }

    /// The length, in code points, of the grapheme cluster starting at `p`.
    fn grapheme_len(&self, p: usize) -> usize {
        let end = (p + 64).min(self.chars.len());
        let window: String = self.chars[p..end].iter().collect();
        window.graphemes(true).next().map_or(1, |g| g.chars().count().max(1))
    }

    /// `extract_nl/7`: after a line break inside a body. A heredoc closes when its delimiter
    /// starts the next line, after its indentation.
    fn after_newline(&self, p: usize, line: u32, last: Last, buffer: &mut Vec<char>) -> Nl {
        match last {
            Last::Triple(h) => {
                let mut q = p;
                while self.at(q).is_some_and(is_hs) {
                    q += 1;
                }
                let column = self.base_column + (q - p) as u32;
                if self.starts(q, &format!("{h}{h}{h}")) {
                    return Nl::Done {
                        p: q + 3,
                        line: line + 1,
                        column: column + 3,
                    };
                }
                buffer.extend(self.chars[p..q].iter().copied());
                Nl::Continue {
                    p: q,
                    line: line + 1,
                    column,
                }
            }
            Last::Single(_) => Nl::Continue {
                p,
                line: line + 1,
                column: self.base_column,
            },
        }
    }
}

enum Nl {
    Done { p: usize, line: u32, column: u32 },
    Continue { p: usize, line: u32, column: u32 },
}

struct HeredocOut {
    line: u32,
    column: u32,
    pos: usize,
    parts: Vec<Part>,
    indentation: i64,
}

/// `finish_extraction/7`: the parts of a finished body, with an empty string as one empty part.
fn finish(p: usize, line: u32, column: u32, buffer: Vec<char>, mut output: Vec<Part>) -> Extracted {
    if !buffer.is_empty() {
        output.push(Part::Text(buffer.into_iter().collect()));
    }
    if output.is_empty() {
        output.push(Part::Text(String::new()));
    }
    Extracted {
        line,
        column,
        parts: output,
        pos: p,
    }
}

/// `trim_space/2` applied after each line break in a heredoc's text: up to `indentation`
/// horizontal spaces are removed from the start of every line that has them.
fn trim_heredoc_text(text: &str, indentation: i64) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        out.push(c);
        i += 1;
        if c == '\n' {
            let mut spaces = indentation;
            while spaces > 0 && i < chars.len() && is_hs(chars[i]) {
                i += 1;
                spaces -= 1;
            }
        }
    }
    out
}

/// The NFKC form of `c` when it is a single code point.
fn nfkc_single(c: char) -> Option<char> {
    let mut iter = c.nfkc();
    let first = iter.next()?;
    if iter.next().is_some() {
        return None;
    }
    Some(first)
}

// ---------------------------------------------------------------------------------------------
// Tests.
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(source: &str) -> Vec<Tok> {
        match tokenize(source) {
            Ok(t) => t.tokens.into_iter().map(|t| t.tok).collect(),
            Err(e) => panic!("unexpected error {e:?} for {source:?}"),
        }
    }

    fn full(source: &str) -> Vec<Token> {
        match tokenize(source) {
            Ok(t) => t.tokens,
            Err(e) => panic!("unexpected error {e:?} for {source:?}"),
        }
    }

    fn err(source: &str) -> TokenError {
        match tokenize(source) {
            Ok(t) => panic!("expected an error for {source:?}, got {:?}", t.tokens),
            Err(e) => e,
        }
    }

    fn op(kind: OpKind, text: &str) -> Tok {
        Tok::Op(kind, text.to_string())
    }

    fn punct(text: &str) -> Tok {
        Tok::Punct(text.to_string())
    }

    fn text(s: &str) -> Part {
        Part::Text(s.to_string())
    }

    #[test]
    fn identifiers_and_aliases() {
        assert_eq!(toks("foo"), vec![Tok::Identifier("foo".into())]);
        assert_eq!(toks("_foo?"), vec![Tok::Identifier("_foo?".into())]);
        assert_eq!(toks("Foo.Bar"), vec![
            Tok::Alias("Foo".into()),
            punct("."),
            Tok::Alias("Bar".into()),
        ]);
        assert_eq!(toks("foo!"), vec![Tok::Identifier("foo!".into())]);
    }

    #[test]
    fn call_identifiers_by_the_next_character() {
        assert_eq!(toks("foo(1)"), vec![
            Tok::ParenIdentifier("foo".into()),
            punct("("),
            Tok::Int("1".into()),
            punct(")"),
        ]);
        assert_eq!(toks("foo[1]"), vec![
            Tok::BracketIdentifier("foo".into()),
            punct("["),
            Tok::Int("1".into()),
            punct("]"),
        ]);
    }

    #[test]
    fn keyword_keys_need_a_space_after_the_colon() {
        assert_eq!(toks("do: 1"), vec![Tok::KwIdentifier("do".into()), Tok::Int("1".into())]);
        let e = err("foo:bar");
        assert_eq!(e.message, "keyword argument must be followed by space after: ");
        assert_eq!(e.token, "foo:");
    }

    #[test]
    fn keywords_and_literals() {
        assert_eq!(toks("true nil false"), vec![punct("true"), punct("nil"), punct("false")]);
        assert_eq!(toks("x and y"), vec![
            Tok::Identifier("x".into()),
            op(OpKind::AndOp, "and"),
            Tok::Identifier("y".into()),
        ]);
        assert_eq!(toks("a not in b"), vec![
            Tok::Identifier("a".into()),
            op(OpKind::InOp, "not in"),
            Tok::Identifier("b".into()),
        ]);
        assert_eq!(toks("x.do"), vec![Tok::Identifier("x".into()), punct("."), Tok::Identifier("do".into())]);
    }

    #[test]
    fn do_blocks_and_block_words() {
        // The identifier before `do` becomes a do-identifier, even across a space.
        assert_eq!(toks("if x do\n1\nelse\n2\nend"), vec![
            Tok::Identifier("if".into()),
            Tok::DoIdentifier("x".into()),
            punct("do"),
            punct("eol"),
            Tok::Int("1".into()),
            punct("eol"),
            Tok::BlockIdentifier("else".into()),
            punct("eol"),
            Tok::Int("2".into()),
            punct("eol"),
            punct("end"),
        ]);
    }

    #[test]
    fn do_after_identifier_is_a_do_identifier() {
        let t = toks("foo do\n:ok\nend");
        assert_eq!(t[0], Tok::DoIdentifier("foo".into()));
        assert_eq!(t[1], punct("do"));
    }

    #[test]
    fn integers_in_every_base() {
        assert_eq!(toks("0xFF"), vec![Tok::Int("255".into())]);
        assert_eq!(toks("0b1010"), vec![Tok::Int("10".into())]);
        assert_eq!(toks("0o17"), vec![Tok::Int("15".into())]);
        assert_eq!(toks("1_000"), vec![Tok::Int("1000".into())]);
    }

    #[test]
    fn integers_are_unbounded() {
        assert_eq!(
            toks("123456789012345678901234567890"),
            vec![Tok::Int("123456789012345678901234567890".into())]
        );
        assert_eq!(toks("0xFFFFFFFFFFFFFFFFFFFF"), vec![Tok::Int("1208925819614629174706175".into())]);
    }

    #[test]
    fn integer_text_keeps_underscores() {
        let t = full("1_000");
        assert_eq!(t[0].meta.text.as_deref(), Some("1_000"));
    }

    #[test]
    fn floats_with_exponents() {
        assert_eq!(toks("1.5"), vec![Tok::Float(1.5)]);
        assert_eq!(toks("1.0e-3"), vec![Tok::Float(0.001)]);
        assert_eq!(toks("2.5E+2"), vec![Tok::Float(250.0)]);
    }

    #[test]
    fn a_float_that_overflows_is_an_error() {
        let e = err("1.0e400");
        assert_eq!(e.message, "invalid float number ");
        assert_eq!(e.token, "1.0e400");
    }

    #[test]
    fn a_number_followed_by_a_letter_is_an_error() {
        let e = err("1a");
        assert!(e.message.starts_with("invalid character \"a\" after number 1."));
        assert_eq!(e.token, "a");
    }

    #[test]
    fn character_literals() {
        assert_eq!(toks("?a"), vec![Tok::Char(97)]);
        assert_eq!(toks("?\\n"), vec![Tok::Char(10)]);
        assert_eq!(toks("?\\s"), vec![Tok::Char(32)]);
        assert_eq!(toks("?\\0"), vec![Tok::Char(0)]);
        let t = full("?\\n");
        assert_eq!(t[0].meta.text.as_deref(), Some("?\\n"));
    }

    #[test]
    fn a_bare_carriage_return_after_a_character_mark_is_an_error() {
        assert_eq!(err("?\r").message, "invalid bare carriage return after ?, use ?\\r instead: ");
        assert_eq!(err("?\\\r").message, "invalid bare carriage return after ?\\, use ?\\r instead: ");
    }

    #[test]
    fn double_quoted_strings_keep_their_raw_text() {
        assert_eq!(toks("\"a\\nb\""), vec![Tok::String(StrKind::Bin, vec![text("a\\nb")])]);
        assert_eq!(toks("\"\""), vec![Tok::String(StrKind::Bin, vec![text("")])]);
    }

    #[test]
    fn single_quoted_strings_are_list_strings() {
        assert_eq!(toks("'ab'"), vec![Tok::String(StrKind::List, vec![text("ab")])]);
    }

    #[test]
    fn interpolation_nests_a_token_list() {
        let t = toks("\"a#{1 + 2}b\"");
        let Tok::String(StrKind::Bin, parts) = &t[0] else { panic!("{t:?}") };
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0], text("a"));
        let Part::Interpolation { tokens, .. } = &parts[1] else { panic!() };
        assert_eq!(tokens.len(), 3);
        assert_eq!(tokens.iter().map(|t| t.tok.clone()).collect::<Vec<_>>(), vec![
            Tok::Int("1".into()),
            op(OpKind::DualOp, "+"),
            Tok::Int("2".into()),
        ]);
        assert_eq!(parts[2], text("b"));
    }

    #[test]
    fn an_escaped_interpolation_stays_text() {
        let t = toks("\"\\#{x}\"");
        assert_eq!(t, vec![Tok::String(StrKind::Bin, vec![text("\\#{x}")])]);
    }

    #[test]
    fn a_string_key_followed_by_colon_space_is_a_keyword() {
        let t = full("\"a\": 1");
        assert_eq!(t[0].tok, Tok::KwIdentifier("a".into()));
        assert_eq!(t[0].meta.delimiter.as_deref(), Some("\""));
    }

    #[test]
    fn an_unterminated_string_is_an_error_with_its_opening_position() {
        let e = err("\"abc");
        assert_eq!(e.message, "missing terminator: \" (for string starting at line 1)");
        assert_eq!(e.line, 1);
        assert_eq!(e.column, 1);
    }

    #[test]
    fn heredocs_remove_the_indentation_of_the_closing_delimiter() {
        let t = full("x = \"\"\"\n  a\n  b\n  \"\"\"");
        let Tok::String(StrKind::BinHeredoc, parts) = &t[2].tok else { panic!("{:?}", t[2]) };
        assert_eq!(parts, &vec![text("a\nb\n")]);
        assert_eq!(t[2].meta.indentation, Some(2));
    }

    #[test]
    fn a_heredoc_must_open_on_its_own_line() {
        let e = err("\"\"\"abc\n\"\"\"");
        assert_eq!(e.message, "heredoc allows only whitespace characters followed by a new line after opening ");
        assert_eq!(e.token, "\"\"\"");
    }

    #[test]
    fn a_single_quoted_heredoc_is_a_list_heredoc() {
        let t = toks("'''\nab\n'''");
        assert_eq!(t, vec![Tok::String(StrKind::ListHeredoc, vec![text("ab\n")])]);
    }

    #[test]
    fn sigils_with_modifiers() {
        let t = full("~r/a+/i");
        assert_eq!(t[0].tok, Tok::Sigil {
            name: "sigil_r".into(),
            parts: vec![text("a+")],
            modifiers: "i".into(),
        });
        assert_eq!(t[0].meta.delimiter.as_deref(), Some("/"));
        assert_eq!(t[0].meta.indentation, None);
    }

    #[test]
    fn an_uppercase_sigil_does_not_interpolate() {
        let t = toks("~S{a#{b}");
        assert_eq!(t, vec![Tok::Sigil {
            name: "sigil_S".into(),
            parts: vec![text("a#{b")],
            modifiers: String::new(),
        }]);
    }

    #[test]
    fn a_sigil_heredoc_carries_its_indentation() {
        let t = full("~s\"\"\"\n  x\n  \"\"\"");
        let Tok::Sigil { parts, .. } = &t[0].tok else { panic!() };
        assert_eq!(parts, &vec![text("x\n")]);
        assert_eq!(t[0].meta.indentation, Some(2));
    }

    #[test]
    fn an_invalid_sigil_name_is_an_error() {
        assert!(err("~ab/x/").message.starts_with("invalid sigil name"));
    }

    #[test]
    fn a_sigil_with_an_invalid_delimiter_is_an_error() {
        assert!(err("~r!a!").message.starts_with("invalid sigil delimiter"));
    }

    #[test]
    fn quoted_atoms_and_plain_atoms() {
        assert_eq!(toks(":foo"), vec![Tok::Atom("foo".into())]);
        assert_eq!(toks(":\"a b\""), vec![Tok::AtomQuoted("a b".into())]);
        assert_eq!(toks(":+"), vec![Tok::Atom("+".into())]);
        assert_eq!(toks(":<<>>"), vec![Tok::Atom("<<>>".into())]);
        let t = toks(":\"a#{1}\"");
        let Tok::AtomInterp(parts) = &t[0] else { panic!("{t:?}") };
        assert_eq!(parts[0], text("a"));
        let Part::Interpolation { line, column, end_line, end_column, tokens } = &parts[1] else { panic!() };
        assert_eq!((*line, *column, *end_line, *end_column), (1, 4, 1, 7));
        assert_eq!(tokens[0].tok, Tok::Int("1".into()));
    }

    #[test]
    fn operators_of_each_length() {
        assert_eq!(toks("a == b"), vec![
            Tok::Identifier("a".into()),
            op(OpKind::CompOp, "=="),
            Tok::Identifier("b".into()),
        ]);
        assert_eq!(toks("a |> b"), vec![
            Tok::Identifier("a".into()),
            op(OpKind::ArrowOp, "|>"),
            Tok::Identifier("b".into()),
        ]);
        assert_eq!(toks("1..2")[1], op(OpKind::RangeOp, ".."));
        assert_eq!(toks("1...2")[1], op(OpKind::EllipsisOp, "..."));
        assert_eq!(toks("a <> b")[1], op(OpKind::ConcatOp, "<>"));
        assert_eq!(toks("a ** b")[1], op(OpKind::PowerOp, "**"));
        assert_eq!(toks("a ^^^ b")[1], op(OpKind::XorOp, "^^^"));
        assert_eq!(toks("a::b")[1], op(OpKind::TypeOp, "::"));
    }

    #[test]
    fn space_sensitive_unary_minus_after_an_identifier() {
        assert_eq!(toks("foo -1"), vec![
            Tok::OpIdentifier("foo".into()),
            op(OpKind::DualOp, "-"),
            Tok::Int("1".into()),
        ]);
        assert_eq!(toks("foo - 1"), vec![
            Tok::Identifier("foo".into()),
            op(OpKind::DualOp, "-"),
            Tok::Int("1".into()),
        ]);
    }

    #[test]
    fn captures_and_function_references() {
        assert_eq!(toks("&1"), vec![Tok::CaptureInt("&".into()), Tok::Int("1".into())]);
        assert_eq!(toks("&foo/1"), vec![
            op(OpKind::CaptureOp, "&"),
            Tok::Identifier("foo".into()),
            op(OpKind::MultOp, "/"),
            Tok::Int("1".into()),
        ]);
        assert_eq!(toks("&(&1)")[0], Tok::Op(OpKind::CaptureOp, "&".into()));
    }

    #[test]
    fn commas_semicolons_and_newlines_count_eols() {
        let t = full("a,\n\n b");
        assert_eq!(t[1].tok, punct(","));
        assert_eq!(t[1].meta.newlines, Some(2));
        let t = full("a\n\n\nb");
        assert_eq!(t[1].tok, punct("eol"));
        assert_eq!(t[1].meta.newlines, Some(3));
        assert_eq!(toks("a; b"), vec![Tok::Identifier("a".into()), punct(";"), Tok::Identifier("b".into())]);
        assert!(err("a;;b").message.starts_with("unexpected token"));
    }

    #[test]
    fn a_line_continuation_is_not_an_eol() {
        assert_eq!(toks("a \\\n b"), vec![Tok::Identifier("a".into()), Tok::Identifier("b".into())]);
        assert_eq!(err("a \\").message, "invalid escape \\ at end of file");
    }

    #[test]
    fn brackets_and_the_list_of_terminators() {
        assert_eq!(toks("[1]")[0], punct("["));
        assert_eq!(toks("%{a: 1}")[0], punct("%{}"));
        assert_eq!(toks("<<1>>")[0], punct("<<"));
        assert_eq!(toks("<<1>>")[2], punct(">>"));
        let e = err("(]");
        assert_eq!(e.message, "unexpected token: ");
        assert_eq!(e.token, "]");
        assert_eq!(err("(").message, "missing terminator: )");
    }

    #[test]
    fn a_missing_terminator_names_the_expected_closer() {
        let e = err("foo(1");
        assert_eq!(e.message, "missing terminator: )");
        assert_eq!((e.line, e.column), (1, 4));
    }

    #[test]
    fn dots_calls_and_dot_call_op() {
        assert_eq!(toks("f.(1)")[1], Tok::DotCallOp);
        assert_eq!(toks("a.b")[1], punct("."));
        assert_eq!(toks("a.+ b")[2], Tok::Identifier("+".into()));
        assert_eq!(toks("a.\"b\"")[2], Tok::Identifier("b".into()));
    }

    #[test]
    fn comments_are_collected_with_eol_counts() {
        let t = tokenize("a # first\n\n# second\nb").expect("tokenizes");
        assert_eq!(t.comments.len(), 2);
        assert_eq!(t.comments[0].text, "# first");
        assert_eq!(t.comments[0].line, 1);
        assert_eq!(t.comments[0].column, 3);
        assert_eq!(t.comments[0].next_eol_count, 2);
        assert_eq!(t.comments[1].previous_eol_count, 2);
        assert_eq!(t.comments[1].next_eol_count, 1);
    }

    #[test]
    fn an_invalid_comment_character_is_an_error() {
        let e = err("# \u{202e}");
        assert_eq!(e.message, "invalid bidirectional formatting character in comment: ");
        assert_eq!(e.token, "\\u202E");
    }

    #[test]
    fn unicode_identifiers_are_normalised_to_nfkc() {
        let t = toks("cafe\u{301}");
        assert_eq!(t, vec![Tok::Identifier("caf\u{e9}".into())]);
        let t = toks("\u{b5}s");
        assert_eq!(t, vec![Tok::Identifier("\u{3bc}s".into())]);
    }

    #[test]
    fn columns_count_code_points() {
        let t = full("é + 1");
        assert_eq!(t[1].column, 3);
    }

    #[test]
    fn the_keyword_do_after_a_comma_is_invalid() {
        assert!(err("foo a, do\n1\nend").message.starts_with("unexpected reserved word"));
    }

    #[test]
    fn an_unmatched_end_is_an_error() {
        assert_eq!(err("end").token, "end");
    }

    #[test]
    fn a_mismatched_closer_reports_both_delimiters() {
        let e = err("[1)");
        let meta = e.meta.expect("meta");
        assert_eq!(meta.opening_delimiter, "[");
        assert_eq!(meta.expected_delimiter, "]");
        assert_eq!(meta.error_type.as_deref(), Some("mismatched_delimiter"));
    }

    #[test]
    fn the_map_and_list_errors() {
        assert!(err("%(").message.starts_with("expected %{ to define a map"));
        assert!(err("% {}").message.starts_with("unexpected space between % and {"));
    }

    #[test]
    fn a_version_control_marker_at_column_one_is_an_error() {
        assert!(err("<<<<<<< HEAD").message.starts_with("found an unexpected version control marker"));
    }

    #[test]
    fn the_oracle_corpus_tokenizes_without_error() {
        let Some(dir) = std::env::var_os("ORACLE_DIR") else {
            println!("ORACLE_DIR is not set; skipping the tokenizer corpus check");
            return;
        };
        let input = std::path::Path::new(&dir).join("input");
        let mut failures = Vec::new();
        for entry in std::fs::read_dir(&input).expect("oracle input directory") {
            let path = entry.expect("directory entry").path();
            let source = std::fs::read_to_string(&path).expect("readable oracle input");
            if let Err(e) = tokenize(&source) {
                failures.push(format!("{}: {}{}", path.display(), e.message, e.token));
            }
        }
        assert!(failures.is_empty(), "{} inputs failed:\n{}", failures.len(), failures.join("\n"));
    }
}
