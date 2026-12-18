//! `mix format` on one file: `Code.format_string!/2` (parse, convert to the formatter's quoted form,
//! attach comments, `Code.Formatter.to_algebra/2`, render at the line width) plus the final newline.

use crate::algebra;
use crate::ast;
use crate::convert;
use crate::formatter::{self, State};

/// `Code.format_string!/2`: the formatted source without a trailing newline.
pub fn format_string(src: &str, width: usize) -> Result<String, String> {
    let (ast, comments) = ast::parse(src)?;
    let quoted = convert::to_quoted(&ast)?;
    let quoted = convert::attach_comments(quoted, convert::to_comments(&comments));
    let doc = formatter::to_algebra(&quoted, State::default());
    Ok(algebra::format(&doc, Some(width)))
}

/// What `mix format` writes for a file: `format_string/2` followed by a newline.
pub fn format(src: &str, width: usize) -> Result<String, String> {
    Ok(format!("{}\n", format_string(src, width)?))
}
