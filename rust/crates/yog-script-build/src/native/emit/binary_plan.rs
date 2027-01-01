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
        if matches!(left, Type::I32 | Type::I64 | Type::U32 | Type::U64)
            && *right == Type::I32
            && result == left
        {
            if matches!(left, Type::U32 | Type::U64) {
                let method = if op == BinOp::Shl {
                    "wrapping_shl"
                } else {
                    "wrapping_shr"
                };
                return Ok(format!("({l}).{method}(({r}) as u32)"));
            }
            return binary(op, left, l, r);
        }
        return Err(
            "native shifts require a checked 32/64-bit integer operand and i32 count".into(),
        );
    }
    // Only the exact scalar expression is added here. Compound writes and
    // ready tasks keep their existing validation and evaluation contracts.
    if left == right && result == left && matches!(left, Type::U32 | Type::U64) {
        if let Some(sign) = match op {
            BinOp::BitAnd => Some("&"),
            BinOp::BitOr => Some("|"),
            BinOp::BitXor => Some("^"),
            _ => None,
        } {
            return Ok(format!("({l} {sign} {r})"));
        }
        let method = match op {
            BinOp::Add if *left == Type::U32 => Some("wrapping_add"),
            BinOp::Sub if *left == Type::U32 => Some("wrapping_sub"),
            BinOp::Mul if *left == Type::U32 => Some("wrapping_mul"),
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
