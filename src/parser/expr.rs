//! Operator expressions: the precedence table of `elixir_parser.yrl`, the Pratt loop over binary
//! operators, prefix operators and `build_op/3` with its special cases.

use super::helpers::{combine_class, op_meta};
use super::{loc, Class, Cx, Ex, Parser, Res};
use crate::quoted::{Args, Q};
use crate::tokenizer::{OpKind, Tok, Token};

/// The precedence of `dot_op` (`.`, and the postfix calls that share its level).
pub const DOT_PREC: u32 = 310;
/// The precedence of prefix `!`, `^`, `not`, `~~~`, `+` and `-`; their operand binds tighter than every binary
/// operator below it.
pub const UNARY_PREC: u32 = 300;

/// A binary operator: its precedence, its associativity, and its token.
pub struct Bin {
    pub prec: u32,
    pub right: bool,
    pub tok: Token,
}

/// `Left` precedence and associativity of the binary operators of `elixir_parser.yrl`.
pub fn binary_precedence(tok: &Tok) -> Option<(u32, bool)> {
    match tok {
        Tok::Op(kind, _) => match kind {
            OpKind::InMatchOp => Some((40, false)),
            OpKind::WhenOp => Some((50, true)),
            OpKind::TypeOp => Some((60, true)),
            OpKind::PipeOp => Some((70, true)),
            OpKind::MatchOp => Some((100, true)),
            OpKind::OrOp => Some((120, false)),
            OpKind::AndOp => Some((130, false)),
            OpKind::CompOp => Some((140, false)),
            OpKind::RelOp => Some((150, false)),
            OpKind::ArrowOp => Some((160, false)),
            OpKind::InOp => Some((170, false)),
            OpKind::XorOp => Some((180, false)),
            OpKind::TernaryOp => Some((190, true)),
            OpKind::ConcatOp | OpKind::RangeOp => Some((200, true)),
            OpKind::DualOp => Some((210, false)),
            OpKind::MultOp => Some((220, false)),
            OpKind::PowerOp => Some((230, false)),
            _ => None,
        },
        _ => None,
    }
}

/// The operator tokens that may begin an operand, so that they are unary there.
pub fn starts_unary(tok: &Tok) -> bool {
    matches!(tok, Tok::Op(OpKind::UnaryOp | OpKind::DualOp | OpKind::AtOp | OpKind::CaptureOp | OpKind::EllipsisOp | OpKind::TernaryOp, _))
}

/// A unary operator's precedence for its operand, as `build_unary_op` in the grammar uses it.
fn unary_operand_prec(tok: &Tok) -> u32 {
    match tok {
        Tok::Op(OpKind::AtOp, _) => 321,
        Tok::Op(OpKind::CaptureOp | OpKind::EllipsisOp, _) => 91,
        _ => UNARY_PREC + 1,
    }
}

impl Parser {
    /// The next binary operator, if any.
    pub fn peek_binary(&self) -> Option<Bin> {
        let tok = self.peek()?;
        let (prec, right) = binary_precedence(&tok.tok)?;
        Some(Bin { prec, right, tok: tok.clone() })
    }

    /// `expr`: a Pratt loop over binary operators at or above `min`.
    pub fn expr(&mut self, min: u32, cx: Cx) -> Res<Ex> {
        self.enter()?;
        let result = self.expr_loop(min, cx);
        self.leave();
        result
    }

    fn expr_loop(&mut self, min: u32, cx: Cx) -> Res<Ex> {
        let left = self.prefix(min, cx)?;
        self.continue_expr(left, min, cx)
    }

    /// The binary operators at or above `min` after an operand that is already parsed.
    pub fn continue_expr(&mut self, mut left: Ex, min: u32, cx: Cx) -> Res<Ex> {
        while let Some(bin) = self.peek_binary() {
            if bin.prec < min {
                break;
            }
            self.bump();
            let op = self.with_eol(bin.tok);
            let next_min = if bin.right { bin.prec } else { bin.prec + 1 };
            let right = if matches!(op.tok, Tok::Op(OpKind::WhenOp, _)) && self.at_kw() {
                Ex { q: Q::List(self.kw_list(Cx::ARG_FIRST)?), class: Class::Matched }
            } else {
                self.expr(next_min, cx)?
            };
            left = build_op(left, op, right)?;
        }
        Ok(left)
    }

    /// An operand: a prefix operator applied to an operand, or a primary with its postfix forms.
    pub fn prefix(&mut self, min: u32, cx: Cx) -> Res<Ex> {
        let Some(tok) = self.peek().cloned() else {
            return self.error("syntax error: unexpected end of file");
        };
        if starts_unary(&tok.tok) && self.unary_has_operand(&tok.tok) {
            self.bump();
            let op = self.with_eol(tok.clone());
            let operand_min = unary_operand_prec(&tok.tok);
            let mut operand = self.expr(operand_min, cx)?;
            // `unmatched_expr -> unary_op_eol unmatched_expr` has no terminal to give it a precedence,
            // so the parser shifts every operator after an operand that holds a `do` block.
            if operand.class == Class::Unmatched {
                operand = self.continue_expr(operand, 0, cx)?;
            }
            let ex = build_unary(op, operand);
            if matches!(tok.tok, Tok::Op(OpKind::AtOp, _)) {
                // `bracket_at_expr`: one bracket argument of its own, applied to the attribute.
                let ex = if self.at_punct("[") { Ex { q: self.bracket_access(ex.q)?, class: Class::Matched } } else { ex };
                return self.postfix(ex, min, cx);
            }
            return Ok(ex);
        }
        self.primary(min, cx)
    }

    /// Whether a unary operator at the cursor has an operand. `..` and `...` alone are nullary.
    fn unary_has_operand(&self, op: &Tok) -> bool {
        // `unary_op_eol`: a newline after the operator is part of it, so the operand follows it. The
        // ellipsis is a nullary operator, `ellipsis_op`, which takes no newline.
        let mut k = 1;
        if matches!(op, Tok::Op(OpKind::EllipsisOp, _)) {
            if matches!(self.peek_ahead(1).map(|t| &t.tok), Some(Tok::Punct(p)) if p == "eol") {
                return false;
            }
        } else {
            while matches!(self.peek_ahead(k).map(|t| &t.tok), Some(Tok::Punct(p)) if p == "eol") {
                k += 1;
            }
        }
        match self.peek_ahead(k) {
            // A token that cannot begin an operand leaves the operator nullary: a closer, a separator,
            // a dot, or an operator that only ever joins two operands.
            Some(next) => {
                !matches!(&next.tok, Tok::Punct(p) if matches!(p.as_str(), ";" | ")" | "]" | "}" | ">>" | "," | "end" | "do" | "->" | "."))
                    && !matches!(next.tok, Tok::Op(OpKind::StabOp, _))
                    && (starts_unary(&next.tok) || matches!(next.tok, Tok::Op(OpKind::RangeOp | OpKind::EllipsisOp, _)) || binary_precedence(&next.tok).is_none())
            }
            None => false,
        }
    }
}

/// `build_op/3`: a binary operator applied to its operands.
pub fn build_op(left: Ex, op: Token, right: Ex) -> Res<Ex> {
    let class = combine_class(left.class, right.class);
    let Tok::Op(kind, name) = &op.tok else {
        return Err("syntax error: expected an operator".to_string());
    };
    let op_loc = op.clone();
    let newlines = op.meta.newlines.unwrap_or(0);
    let q = match (kind, name.as_str()) {
        (OpKind::TernaryOp, "//") => match left.q {
            Q::Node { form, meta, args: Args::List(mut items) } if matches!(form.as_ref(), Q::Atom(a) if a == "..") && items.len() == 2 => {
                items.push(right.q);
                Q::Node { form: Box::new(Q::Atom("..//".into())), meta, args: Args::List(items) }
            }
            _ => return Err(format!("{}:{}: the range step operator (//) must immediately follow the range definition operator (..)", op.line, op.column)),
        },
        (OpKind::InOp, "not in") => {
            let end = op.meta.end.unwrap_or((op.line, op.column));
            let not_meta = op_meta(op.line, op.column, newlines);
            let in_meta = loc(end.0, end.1);
            Q::node("not", not_meta, vec![Q::node("in", in_meta, vec![left.q, right.q])])
        }
        (OpKind::InOp, _) if is_unary_not(&left.q) => {
            let Q::Node { form, meta, args: Args::List(mut items) } = left.q else {
                unreachable!("is_unary_not checked the node")
            };
            let inner = items.pop().expect("unary operand");
            let in_node = Q::node("in", loc(op_loc.line, op_loc.column), vec![inner, right.q]);
            Q::Node { form, meta, args: Args::List(vec![in_node]) }
        }
        _ => Q::node(name, op_meta(op.line, op.column, newlines), vec![left.q, right.q]),
    };
    Ok(Ex { q, class })
}

/// `{UOp, UMeta, [Left]}` for `!` or `not` on its own: the `in` after it takes it apart.
fn is_unary_not(q: &Q) -> bool {
    matches!(q, Q::Node { form, args: Args::List(items), .. } if items.len() == 1
        && matches!(form.as_ref(), Q::Atom(a) if a == "!" || a == "not"))
}

/// `build_unary_op/2` and `build_nullary_op/1`: a prefix operator on its operand.
pub fn build_unary(op: Token, operand: Ex) -> Ex {
    let class = operand.class;
    let q = match &op.tok {
        Tok::Op(OpKind::TernaryOp, _) => {
            let inner = Q::var("/", loc(op.line, op.column), "nil");
            Q::node("/", loc(op.line, op.column + 1), vec![inner, operand.q])
        }
        Tok::Op(_, name) => Q::node(name, loc(op.line, op.column), vec![operand.q]),
        _ => operand.q,
    };
    Ex { q, class }
}

/// `build_nullary_op/1`: `..` and `...` standing alone.
pub fn build_nullary(op: &Token) -> Ex {
    let name = match &op.tok {
        Tok::Op(_, name) => name.clone(),
        _ => String::new(),
    };
    Ex { q: Q::node(&name, loc(op.line, op.column), vec![]), class: Class::Matched }
}

#[cfg(test)]
mod tests {
    use super::super::{one, sexp};

    #[test]
    fn a_prefix_operator_before_a_do_block_takes_the_operators_after_it() {
        assert_eq!(sexp(&one("!f do end || 1")), "(! (|| (f [{(__block__ do) (__block__)}]) (__block__ 1)))");
    }

    #[test]
    fn a_prefix_operator_before_a_matched_operand_binds_tighter() {
        assert_eq!(sexp(&one("!a || 1")), "(|| (! a) (__block__ 1))");
    }

    #[test]
    fn a_newline_after_a_unary_operator_leaves_its_operand_on_the_next_line() {
        assert_eq!(sexp(&one("!\na")), "(! a)");
    }

    #[test]
    fn an_ellipsis_before_a_newline_is_nullary() {
        assert_eq!(sexp(&one("...\na")), "(__block__ (...) a)");
    }

    #[test]
    fn a_nullary_ellipsis_before_a_binary_only_operator_is_its_left_side() {
        assert_eq!(sexp(&one("... not in a")), "(not (in (...) a))");
    }

    #[test]
    fn a_prefix_operator_before_a_nullary_range_takes_it_as_its_operand() {
        assert_eq!(sexp(&one("@ ..")), "(@ (..))");
    }
}
