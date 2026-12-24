//! Emit the binding expression in its Yog Script model or row scope.

use crate::ui::vm::expr::{Ex, Head, INDEX, ITEM, Scope, VM};
use std::fmt::Write as _;
use yog_data::Diagnostic;

fn script_args(args: &Option<Vec<Ex>>, scope: Scope) -> Result<String, Diagnostic> {
    args.as_ref().map_or_else(
        || Ok(String::new()),
        |args| {
            let parts = args
                .iter()
                .map(|expr| script_expr(expr, scope))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!("({})", parts.join(", ")))
        },
    )
}

pub(super) fn script_expr(expr: &Ex, scope: Scope) -> Result<String, Diagnostic> {
    Ok(match expr {
        Ex::Not(inner) => format!("!{}", script_expr(inner, scope)?),
        Ex::Cmp(left, operator, right) => {
            format!(
                "{} {operator} {}",
                script_expr(left, scope)?,
                script_expr(right, scope)?
            )
        }
        Ex::Post(head, segments) => {
            let mut out = match head {
                Head::Lit(literal) => literal.clone(),
                Head::Paren(inner) => format!("({})", script_expr(inner, scope)?),
                Head::Type(..) => {
                    return Err("use Yog Script member expressions, not Rust type paths".into());
                }
                Head::Ident(name, None) if name == "null" => "null".into(),
                Head::Ident(name, args)
                    if name == VM
                        || (scope == Scope::Template && matches!(name.as_str(), ITEM | INDEX)) =>
                {
                    format!("{name}{}", script_args(args, scope)?)
                }
                Head::Ident(name, args) => {
                    let owner = if scope == Scope::Template { ITEM } else { VM };
                    format!("{owner}.{name}{}", script_args(args, scope)?)
                }
            };
            for segment in segments {
                let sep = if segment.opt { "?." } else { "." };
                let _ = write!(
                    out,
                    "{sep}{}{}",
                    segment.name,
                    script_args(&segment.args, scope)?
                );
            }
            out
        }
    })
}
