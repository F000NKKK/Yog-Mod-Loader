//! Direct Rust callbacks for native Yog Script. A parameter is a nonescaping
//! callable, monomorphized at its Rust caller rather than boxed on the bus.

use super::{Result, Scope, checked_type, expression, ident};
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, Expr, ExprKind, Type as Written, TypeKind},
};
use yog_script_ids::system::{ACTION, FUNC, ROOT};

/// The Rust-facing signature of a built-in Action or Func parameter.
#[derive(Clone)]
pub(in crate::native) struct Callback {
    inputs: Vec<String>,
    output: String,
}

impl Callback {
    /// Scalar results and scalar/borrowed-string inputs use the selected
    /// backend ABI. The arity follows the checked System delegate.
    pub(in crate::native) fn read(ty: &Written, types: &Types) -> Option<Result<Self>> {
        let TypeKind::Path { path, args } = &ty.kind else {
            return None;
        };
        if path.len() > 1 && (path.len() != 2 || path[0].text != ROOT) {
            return None;
        }
        let name = path.last()?.text.as_str();
        if !types.library_delegate(name, args.len()) {
            return None;
        }
        let (inputs, output) = match name {
            ACTION => (args.as_slice(), None),
            FUNC if !args.is_empty() => (&args[..args.len() - 1], args.last()),
            _ => return None,
        };
        Some((|| {
            let input = |item: &Written| {
                let value = super::decl_type(item)?;
                if value.starts_with("Vec<") {
                    return Err("native callback parameters require scalar values".into());
                }
                Ok(value)
            };
            Ok(Self {
                inputs: inputs
                    .iter()
                    .map(|item| {
                        if super::text::written_string(item) {
                            Ok("&str".into())
                        } else {
                            input(item)
                        }
                    })
                    .collect::<Result<Vec<_>>>()?,
                output: output
                    .map(input)
                    .transpose()?
                    .unwrap_or_else(|| "()".into()),
            })
        })())
    }

    pub(in crate::native) fn rust_type(&self) -> String {
        format!("impl FnMut({}) -> {}", self.inputs.join(", "), self.output)
    }
}

/// A callback use must name its exact parameter, not a same-spelled local.
pub(super) fn call(
    expression_node: &Expr,
    callee: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let receiver = match &callee.kind {
        ExprKind::Ident(_) => callee,
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if name.text == yog_script_ids::clr::INVOKE => expr,
        _ => return None,
    };
    let signature = scope.callbacks.get(&types.local_binding(receiver)?)?;
    Some((|| {
        let ExprKind::Ident(name) = &receiver.kind else {
            return Err("native callback must refer to its parameter".into());
        };
        let output = match types.of(expression_node) {
            Some(Type::Void) => "()".into(),
            Some(t) => checked_type(t)?,
            None => return Err("native callback result needs a checked type".into()),
        };
        if args.len() != signature.inputs.len() || output != signature.output {
            return Err("native callback requires its exact checked signature".into());
        }
        let args = args
            .iter()
            .zip(&signature.inputs)
            .map(|(arg, expected)| {
                if arg.name.is_some()
                    || arg.pass.is_some()
                    || types.conversion(&arg.value).is_some()
                    || types.recast(&arg.value).is_some()
                    || types
                        .of(&arg.value)
                        .map(|t| {
                            if *t == Type::String {
                                Ok("&str".into())
                            } else {
                                checked_type(t)
                            }
                        })
                        .transpose()?
                        .as_ref()
                        != Some(expected)
                {
                    return Err("native callback requires exact positional scalar or borrowed string arguments".into());
                }
                expression(&arg.value, types, scope)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(format!("{}({})", ident("v", name)?, args.join(", ")))
    })())
}
