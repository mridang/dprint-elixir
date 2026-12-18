//! `mix format` on one file: `Code.format_string!/2` (parse, convert to the formatter's quoted form,
//! attach comments, `Code.Formatter.to_algebra/2`, render at the line width) plus the final newline.

use crate::algebra;
use crate::ast;
use crate::convert;
use crate::formatter::{self, default_locals_without_parens, Arity, State};
use serde::Serialize;

/// The `.formatter.exs` options that change the output, with the defaults `mix format` uses.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    /// The maximum line width the formatter fills to.
    pub line_width: usize,
    /// Calls written without parentheses in addition to the built-in list (`locals_without_parens`).
    pub locals_without_parens: Vec<(String, Arity)>,
    /// `force_do_end_blocks`: every `do` block is written with `do`/`end`, never keyword style.
    pub force_do_end_blocks: bool,
    /// `migrate_bitstring_modifiers`: normalise the modifiers of `<<>>` segments.
    pub normalize_bitstring_modifiers: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            line_width: 98,
            locals_without_parens: Vec::new(),
            force_do_end_blocks: false,
            normalize_bitstring_modifiers: false,
        }
    }
}

impl Options {
    fn state(&self) -> State {
        let mut locals = self.locals_without_parens.clone();
        locals.extend(default_locals_without_parens());
        State {
            force_do_end_blocks: self.force_do_end_blocks,
            locals_without_parens: locals,
            migrate_bitstring_modifiers: self.normalize_bitstring_modifiers,
            ..State::default()
        }
    }
}

/// Parses a `locals_without_parens` entry written as `name/arity` or `name/*`.
pub fn parse_local(entry: &str) -> Option<(String, Arity)> {
    let (name, arity) = entry.rsplit_once('/')?;
    if name.is_empty() {
        return None;
    }
    let arity = match arity {
        "*" => Arity::Any,
        digits => Arity::N(digits.parse().ok()?),
    };
    Some((name.to_string(), arity))
}

/// `Code.format_string!/2`: the formatted source without a trailing newline.
pub fn format_string_with(src: &str, options: &Options) -> Result<String, String> {
    let (ast, comments) = ast::parse(src)?;
    let quoted = convert::to_quoted(&ast)?;
    let quoted = convert::attach_comments(quoted, convert::to_comments(&comments));
    let doc = formatter::to_algebra(&quoted, options.state());
    Ok(algebra::format(&doc, Some(options.line_width)))
}

/// `format_string_with/2` at the given width, with the default options.
pub fn format_string(src: &str, width: usize) -> Result<String, String> {
    format_string_with(src, &Options { line_width: width, ..Options::default() })
}

/// What `mix format` writes for a file: `format_string_with/2` followed by a newline.
pub fn format_with(src: &str, options: &Options) -> Result<String, String> {
    Ok(format!("{}\n", format_string_with(src, options)?))
}

/// `format_with/2` at the given width, with the default options.
pub fn format(src: &str, width: usize) -> Result<String, String> {
    format_with(src, &Options { line_width: width, ..Options::default() })
}
