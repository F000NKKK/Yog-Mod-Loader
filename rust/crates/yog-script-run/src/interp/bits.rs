//! Primitive bit operations: signed i32/i64 and eager booleans.
//! The interpreter's Value::Int representation does not preserve the checked
//! width, and therefore must not guess a width from the numeric magnitude.

use yog_script_analyze::Type;
use yog_script_analyze::ast::{BinOp, Expr};

use super::{Interp, Run};
use crate::value::Value;

impl Interp<'_> {
    pub(super) fn bits(&self, op: BinOp, lhs: Value, rhs: Value, expr: &Expr) -> Run<Value> {
        match (lhs, rhs) {
            (Value::Bool(a), Value::Bool(b)) => match op {
                BinOp::BitAnd => Ok(Value::Bool(a & b)),
                BinOp::BitOr => Ok(Value::Bool(a | b)),
                BinOp::BitXor => Ok(Value::Bool(a ^ b)),
                _ => self.panic("booleans cannot be shifted", expr.span),
            },
            (Value::Int(a), Value::Int(b)) => {
                let narrow = i32::try_from(a).ok().and_then(|a| {
                    let b = i32::try_from(b).ok()?;
                    Some(i64::from(match op {
                        BinOp::BitAnd => a & b,
                        BinOp::BitOr => a | b,
                        BinOp::BitXor => a ^ b,
                        BinOp::Shl => a.wrapping_shl(b as u32),
                        BinOp::Shr => a.wrapping_shr(b as u32),
                        _ => return None,
                    }))
                });
                let wide = match op {
                    BinOp::BitAnd => a & b,
                    BinOp::BitOr => a | b,
                    BinOp::BitXor => a ^ b,
                    BinOp::Shl => a.wrapping_shl(b as u32),
                    BinOp::Shr => a.wrapping_shr(b as u32),
                    _ => return self.panic("not a primitive bit operator", expr.span),
                };
                self.bit_result(expr, narrow, wide)
            }
            (a, b) => self.panic(
                format!("`{a}` and `{b}` don't take this bit operator"),
                expr.span,
            ),
        }
    }

    pub(super) fn bit_not(&self, value: i64, expr: &Expr) -> Run<Value> {
        self.bit_result(
            expr,
            i32::try_from(value).ok().map(|v| i64::from(!v)),
            !value,
        )
    }

    fn bit_result(&self, expr: &Expr, narrow: Option<i64>, wide: i64) -> Run<Value> {
        match self.program.expression_type(expr) {
            Some(Type::I32) => narrow
                .map(Value::Int)
                .ok_or_else(|| self.stop("i32 bit operand out of range".to_string(), expr.span)),
            Some(Type::I64) => Ok(Value::Int(wide)),
            // Legacy Program::of callers may not supply exact checker metadata
            // (including copied expression trees). Only evaluate when both
            // supported signed widths provably produce the same result.
            None if narrow == Some(wide) => Ok(Value::Int(wide)),
            None => self.panic("bit operation requires checked integer width", expr.span),
            Some(other) => self.panic(
                format!("bit operation on `{other}` is not supported by this interpreter"),
                expr.span,
            ),
        }
    }
}
