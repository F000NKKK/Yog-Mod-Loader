//! Direct Rust callbacks for native Yog Script. A parameter is a nonescaping
//! callable, monomorphized at its Rust caller rather than boxed on the bus.

use super::{Result, Scope, checked_type, expression, ident};
use yog_script_analyze::{
    MethodUse, Type, Types,
    ast::{Arg, Expr, ExprKind, LambdaBody, Param, Type as Written, TypeKind},
};
use yog_script_ids::system::{ACTION, FUNC, ROOT};

/// The Rust-facing signature of a built-in Action or Func parameter.
#[derive(Clone)]
pub(in crate::native) struct Callback {
    inputs: Vec<String>,
    output: Output,
    requires_sdk: bool,
}

/// Callback results are scalar values, proven immutable native records, or
/// flat primitive arrays transferred as owned Vec storage. None borrow the
/// host's input storage.
#[derive(Clone)]
enum Output {
    Void,
    Scalar(String),
    ValueRecord(String),
    OwnedArray(String),
}

impl Output {
    fn read(item: Option<&Written>, types: &Types, scope: &Scope<'_>) -> Result<Self> {
        let Some(item) = item else {
            return Ok(Self::Void);
        };
        if let Some(layout) =
            super::vector::declared(item, types).or_else(|| super::sdk_value::declared(item, types))
        {
            return Ok(Self::ValueRecord(layout.into()));
        }
        if let TypeKind::Path { path, args } = &item.kind
            && path.len() == 1
            && args.is_empty()
            && scope.record_types.contains(path[0].text.as_str())
        {
            return Ok(Self::ValueRecord(scope.decl_type(item)?));
        }
        let ty = super::decl_type(item)?;
        if matches!(item.kind, TypeKind::Array { rank: 1, .. }) {
            Ok(Self::OwnedArray(ty))
        } else {
            Ok(Self::Scalar(ty))
        }
    }

    fn rust_type(&self) -> &str {
        match self {
            Self::Void => "()",
            Self::Scalar(ty) | Self::ValueRecord(ty) | Self::OwnedArray(ty) => ty,
        }
    }
}

impl Callback {
    /// Nonescaping scalar/text inputs and owned value results
    /// use the selected backend ABI. Arity follows the checked System delegate.
    pub(in crate::native) fn read(
        ty: &Written,
        types: &Types,
        scope: &Scope<'_>,
    ) -> Option<Result<Self>> {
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
                if let Some(layout) = super::vector::declared(item, types)
                    .or_else(|| super::sdk_value::declared(item, types))
                {
                    return Ok(layout.into());
                }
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
                output: Output::read(output, types, scope)?,
                requires_sdk: args.iter().any(|item| {
                    super::vector::declared(item, types).is_some()
                        || super::sdk_value::declared(item, types).is_some()
                }),
            })
        })())
    }

    /// Register the signature on its checked parameter binding; SDK value
    /// carriers link the facade without granting access to host services.
    pub(in crate::native) fn bind(self, param: &Param, scope: &mut Scope<'_>) -> Result<String> {
        if param.pass.is_some()
            || param.extension
            || param.params
            || param.lifetime.is_some()
            || param.default.is_some()
        {
            return Err("native callbacks require an ordinary nonescaping parameter".into());
        }
        if self.requires_sdk {
            scope.require_sdk_dependency()?;
        }
        let signature = self.rust_type();
        scope.callbacks.insert(Types::binding_id(&param.name), self);
        Ok(signature)
    }

    pub(in crate::native) fn trait_type(&self) -> String {
        format!(
            "FnMut({}) -> {}",
            self.inputs.join(", "),
            self.output.rust_type()
        )
    }

    pub(in crate::native) fn rust_type(&self) -> String {
        format!("impl {}", self.trait_type())
    }
}

fn receiver(callee: &Expr) -> Option<&Expr> {
    match &callee.kind {
        ExprKind::Ident(_) => Some(callee),
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if name.text == yog_script_ids::clr::INVOKE => Some(expr),
        _ => None,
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
    let receiver = receiver(callee)?;
    let signature = scope.callbacks.get(&types.local_binding(receiver)?)?;
    Some((|| {
        let ExprKind::Ident(name) = &receiver.kind else {
            return Err("native callback must refer to its parameter".into());
        };
        let output = match types.of(expression_node) {
            Some(Type::Void) => "()".into(),
            Some(t)
                if scope.record_name(t).is_some()
                    || super::vector::layout(t, types).is_some()
                    || super::sdk_value::layout(t).is_some() =>
            {
                scope.checked_type(t)?
            }
            Some(t) => checked_type(t)?,
            None => return Err("native callback result needs a checked type".into()),
        };
        if args.len() != signature.inputs.len() || output != signature.output.rust_type() {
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
                            } else if super::vector::layout(t, types).is_some()
                                || super::sdk_value::layout(t).is_some() {
                                scope.checked_type(t)
                            } else {
                                checked_type(t)
                            }
                        })
                        .transpose()?
                        .as_ref()
                        != Some(expected)
                {
                    return Err("native callback requires exact positional value or borrowed string arguments".into());
                }
                expression(&arg.value, types, scope)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(format!("{}({})", ident("v", name)?, args.join(", ")))
    })())
}

/// A checked invocation returning an owned array can initialize/return a
/// native owned local. Unknown calls and borrowed arrays retain their guards.
pub(super) fn detached_array(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    let ExprKind::Call { callee, .. } = &value.kind else {
        return false;
    };
    let Some(receiver) = receiver(callee) else {
        return false;
    };
    matches!(types.of(value), Some(Type::Array(_, 1)))
        && types
            .local_binding(receiver)
            .and_then(|binding| scope.callbacks.get(&binding))
            .is_some_and(|signature| matches!(signature.output, Output::OwnedArray(_)))
}

/// Forward only the exact parameter, by a fresh borrow that cannot escape
/// the selected native synchronous method. All other scalar arguments
/// are evaluated before the reborrows, so they cannot alias a live borrow.
pub(super) fn check_forwarded_arguments(
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Result<bool> {
    let mut seen = std::collections::BTreeSet::new();
    for arg in args {
        if let Some(binding) = types.local_binding(&arg.value)
            && scope.callbacks.contains_key(&binding)
        {
            if !seen.insert(binding) {
                return Err("native callback cannot be borrowed twice by one call".into());
            }
        } else if !seen.is_empty() {
            return Err("native forwarded callbacks must follow evaluated scalar arguments".into());
        }
    }
    Ok(!seen.is_empty())
}

pub(super) fn forward(
    arg: &Arg,
    index: usize,
    method: Option<&MethodUse>,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    scope.callbacks.get(&types.local_binding(&arg.value)?)?;
    Some((|| {
        let ExprKind::Ident(name) = &arg.value.kind else {
            return Err("native forwarded callback requires its exact parameter".into());
        };
        let method = method.ok_or("native callback forwarding requires a checked method")?;
        if !authored_nonescaping(method, scope)
            || arg.name.is_some()
            || arg.pass.is_some()
            || types.conversion(&arg.value).is_some()
            || types.recast(&arg.value).is_some()
            || types.of(&arg.value) != method.taken.get(index)
        {
            return Err("native callback must forward to its exact nonescaping parameter".into());
        }
        Ok(format!("&mut *{}", ident("v", name)?))
    })())
}

/// A generated synchronous method is the sole supported destination. Its
/// built-in delegate parameters are lowered to nonescaping FnMut values.
fn authored_nonescaping(method: &MethodUse, scope: &Scope<'_>) -> bool {
    let Some(owner) = method.owner.as_deref() else {
        return false;
    };
    let native_class_method = scope.classes.is_some_and(|classes| {
        classes.sealed.contains(owner)
            && (classes
                .readonly_methods
                .get(owner)
                .is_some_and(|methods| methods.contains(method.name.as_str()))
                || classes
                    .mutating_methods
                    .get(owner)
                    .is_some_and(|methods| methods.contains(method.name.as_str())))
    });
    let native_stateless_method = scope.stateless_mod.is_some()
        && (scope.stateless_mod == Some(owner)
            && scope.static_methods.contains(method.name.as_str())
            || scope.classes.is_some_and(|classes| {
                classes
                    .stateless_mod_methods
                    .get(owner)
                    .is_some_and(|methods| methods.contains(method.name.as_str()))
            }));
    let native_readonly_value_method = scope.struct_fields.contains_key(owner)
        && scope
            .value_methods
            .get(owner)
            .is_some_and(|methods| methods.contains(method.name.as_str()));
    (scope.owner.is_some() && native_class_method
        || native_stateless_method
        || native_readonly_value_method)
        && method.owner_arity == 0
        && method.overload == 0
        && method.generics == 0
        && !method.extension
        && method.rest_from.is_none()
}

/// The nominal bundled delegate and the checked lambda have different type
/// representations. Normalize only the exact System Action/Func signature.
pub(super) fn inline_matches(arg: &Arg, expected: &Type, types: &Types) -> bool {
    if !matches!(arg.value.kind, ExprKind::Lambda { .. }) {
        return false;
    }
    let Some((inputs, output)) = inline_signature(expected, types) else {
        return false;
    };
    types.of(&arg.value) == Some(&Type::Fn(inputs.to_vec(), Box::new(output)))
}

fn inline_signature<'a>(expected: &'a Type, types: &Types) -> Option<(&'a [Type], Type)> {
    let Type::Own(name, arguments) = expected else {
        return None;
    };
    if !types.library_delegate(name, arguments.len()) {
        return None;
    }
    match name.as_str() {
        ACTION => Some((arguments.as_slice(), Type::Void)),
        FUNC if !arguments.is_empty() => {
            Some((&arguments[..arguments.len() - 1], arguments.last()?.clone()))
        }
        _ => None,
    }
}

/// Inline a synchronous expression lambda into the checked nonescaping
/// delegate parameter. Rust captures borrowed values lexically; no boxing,
/// ownership transfer or interface proxy is introduced by this operation.
pub(super) fn inline(
    arg: &Arg,
    index: usize,
    method: Option<&MethodUse>,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let ExprKind::Lambda {
        params,
        body,
        asynchronous,
    } = &arg.value.kind
    else {
        return None;
    };
    Some((|| {
        let method = method.ok_or("native lambda requires a checked destination")?;
        let expected = method
            .taken
            .get(index)
            .ok_or("native lambda requires a checked delegate parameter")?;
        let (inputs, output) = inline_signature(expected, types)
            .ok_or("native lambda requires a bundled Action or Func")?;
        if !authored_nonescaping(method, scope)
            || *asynchronous
            || method.parameter_passes.get(index) != Some(&None)
            || matches!(&method.taken_result, Type::Own(name, _) if name == yog_script_ids::system::TASK)
            || arg.name.is_some()
            || arg.pass.is_some()
            || !inline_matches(arg, expected, types)
            || types.conversion(&arg.value).is_some()
            || types.recast(&arg.value).is_some()
            || params.len() != inputs.len()
        {
            return Err("native lambda requires an exact synchronous nonescaping parameter".into());
        }
        let LambdaBody::Expr(value) = body else {
            return Err("native inline lambda currently requires an expression body".into());
        };
        let mut lambda_scope = scope.clone();
        let parameters = params
            .iter()
            .zip(inputs)
            .map(|(param, ty)| {
                let binding = Types::binding_id(&param.name);
                let layout = if *ty == Type::String {
                    lambda_scope.borrowed_text.insert(binding);
                    "&str".into()
                } else if super::vector::layout(ty, types).is_some() {
                    lambda_scope.vector_locals.insert(binding);
                    scope.require_sdk_dependency()?;
                    scope.checked_type(ty)?
                } else {
                    checked_type(ty)?
                };
                if layout.starts_with("Vec<") || layout == "()" {
                    return Err(
                        "native lambda requires an exact value or borrowed string input".into(),
                    );
                }
                Ok(format!("{}: {layout}", ident("v", &param.name.text)?))
            })
            .collect::<Result<Vec<_>>>()?;
        let expression = expression(value, types, &lambda_scope)?;
        let body = if output == Type::Void {
            if types.of(value) == Some(&Type::Void) {
                format!("{{ {expression}; }}")
            } else {
                format!("{{ let _ = {expression}; }}")
            }
        } else {
            if types.of(value) != Some(&output)
                || types.conversion(value).is_some()
                || types.recast(value).is_some()
            {
                return Err("native lambda requires an exact owned result".into());
            }
            expression
        };
        Ok(format!("|{}| {body}", parameters.join(", ")))
    })())
}
