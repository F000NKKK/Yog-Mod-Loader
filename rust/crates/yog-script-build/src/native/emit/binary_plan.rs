//! Shared signed scalar promotion. The analyzer has already resolved the
//! operation; native lowering only accepts built-in, proven representations.

use yog_script_analyze::{Type, ast::BinOp};

use super::{Result, binary};

/// Render a checked scalar pair. Only signed i32/i64 widening is added;
/// mixed unsigned, floating and user-defined conversions remain separate.
pub(in crate::native) fn checked_binary(
    op: BinOp,
    (left, right): (&Type, &Type),
    result: &Type,
    (l, r): (&str, &str),
) -> Result<String> {
    if matches!(op, BinOp::Shl | BinOp::Shr) {
        if matches!(left, Type::I32 | Type::I64) && *right == Type::I32 && result == left {
            return binary(op, left, l, r);
        }
        return Err("native shifts require a signed operand and checked i32 count".into());
    }
    // Only the exact scalar expression is added here. Compound writes and
    // ready tasks keep their existing validation and evaluation contracts.
    if left == &Type::U64 && right == &Type::U64 && result == &Type::U64 {
        let method = match op {
            BinOp::Div => Some("wrapping_div"),
            BinOp::Rem => Some("wrapping_rem"),
            _ => None,
        };
        if let Some(method) = method {
            return Ok(format!("({l}).{method}({r})"));
        }
    }
    if left == right {
        return binary(op, left, l, r);
    }
    if !Type::signed_binary_promotion(op, (left, right), result) {
        return Err("mixed operand types require an explicit conversion in native lowering".into());
    }
    // Sign extend only the narrow completed operand, not its subexpressions:
    // i32 wrapping and evaluation order are preserved before promotion.
    match (left, right) {
        (Type::I32, Type::I64) => binary(op, &Type::I64, &format!("(({l}) as i64)"), r),
        (Type::I64, Type::I32) => binary(op, &Type::I64, l, &format!("(({r}) as i64)")),
        _ => unreachable!("checked signed widening"),
    }
}
