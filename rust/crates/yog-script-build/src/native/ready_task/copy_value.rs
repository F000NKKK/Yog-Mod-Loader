//! Immutable, closed native task values. Positional records use their actual
//! generated Copy layout; no arbitrary object, reference, or provider ABI is
//! admitted by this lowering.

use yog_script_analyze::{
    Type,
    ast::{self, Expr, ExprKind, TypeKind},
};

use super::{ReadyBody, Result, emit};

pub(super) fn declaration(scope: &emit::Scope<'_>, ty: &ast::Type) -> Result<String> {
    if let TypeKind::Path { path, args } = &ty.kind
        && path.len() == 1
        && args.is_empty()
        && scope.record_types.contains(path[0].text.as_str())
    {
        return scope.decl_type(ty);
    }
    if let TypeKind::Path { path, args } = &ty.kind
        && path.len() == 1
        && args.is_empty()
        && let Some(scalar) = yog_script_analyze::builtin_type(&path[0].text)
    {
        return Ok(emit::local_scalar(&scalar)?.into());
    }
    Err("native task requires a scalar or generated immutable record".into())
}

/// The same checked layout is used by tasks and channel endpoints.
pub(super) fn checked(scope: &emit::Scope<'_>, ty: &Type) -> Result<String> {
    if scope.record_name(ty).is_some() {
        return scope.checked_type(ty);
    }
    Ok(emit::local_scalar(ty)?.into())
}

impl ReadyBody<'_> {
    pub(super) fn value_type(&self, ty: &Type) -> Result<String> {
        checked(self.scope, ty)
    }

    /// Only constructors and primary-component reads are known infallible.
    /// Computed getters and record methods need independent effect analysis.
    pub(super) fn record_expression(&self, value: &Expr) -> Result<Option<String>> {
        match &value.kind {
            ExprKind::New { .. } if self.scope.record_name(self.checked(value)?).is_some() => {
                emit::new_value_with(value, self.types, self.scope, |argument| {
                    self.copy_expression(argument)
                })
                .map(Some)
            }
            ExprKind::Member {
                expr,
                name,
                safe: false,
            } => {
                let Some(record) = self
                    .types
                    .of(expr)
                    .and_then(|ty| self.scope.record_name(ty))
                else {
                    return Ok(None);
                };
                self.checked(expr)?;
                let part = self
                    .scope
                    .value_constructor_shapes
                    .get(record)
                    .ok_or("missing native task record shape")?
                    .iter()
                    .find(|part| part.name.text == name.text)
                    .ok_or("native task supports only primary record components")?;
                if self.value_type(self.checked(value)?)? != declaration(self.scope, &part.ty)? {
                    return Err("native task record component type mismatch".into());
                }
                Ok(Some(format!(
                    "({}).{}()",
                    self.copy_expression(expr)?,
                    emit::ident("ys", &name.text)?
                )))
            }
            _ => Ok(None),
        }
    }
}
