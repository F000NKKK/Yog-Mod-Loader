//! Narrow owned-class lowering: inline sealed objects, explicit transfers
//! and checked borrowing. Class references never become general Rust values.
use super::{Result, Scope, expression, numeric_type, ty};
use yog_script_analyze::{
    Type, Types,
    ast::{Arg, Expr, ExprKind, Pass},
};

impl Scope<'_> {
    pub(in crate::native) fn class_name<'t>(&self, ty: &'t Type) -> Option<&'t str> {
        let Type::Own(name, args) = ty else {
            return None;
        };
        (args.is_empty()
            && self
                .classes
                .is_some_and(|classes| classes.sealed.contains(name.as_str())))
        .then_some(name.as_str())
    }

    pub(in crate::native) fn owned_local(&self, e: &Expr, types: &Types) -> bool {
        matches!(e.kind, ExprKind::Ident(_))
            && types.is_local(e)
            && !self.borrowed_parameter(e, types)
            && types.of(e).is_some_and(|ty| self.class_name(ty).is_some())
    }

    pub(in crate::native) fn owned_class_place<'t>(
        &self,
        e: &Expr,
        types: &'t Types,
    ) -> Option<&'t str> {
        if self.owned_local(e, types) || self.instance_field(e, types).is_some() {
            self.class_name(types.of(e)?)
        } else {
            None
        }
    }

    pub(super) fn class_argument(&self, arg: &Arg, types: &Types) -> Result<String> {
        match arg.pass {
            Some(Pass::In) if self.borrowed_class(&arg.value, types).is_some() => {
                expression(&arg.value, types, self)
            }
            Some(Pass::In) if self.owned_class_place(&arg.value, types).is_some() => {
                Ok(format!("&{}", expression(&arg.value, types, self)?))
            }
            Some(Pass::Move) if self.owned_local(&arg.value, types) => {
                expression(&arg.value, types, self)
            }
            None => {
                let ExprKind::Move(source) = &arg.value.kind else {
                    return Err("native owned class arguments require explicit move".into());
                };
                if !self.owned_local(source, types) {
                    return Err("native class move requires an owned local".into());
                }
                expression(source, types, self)
            }
            _ => Err("unsupported native class argument".into()),
        }
    }

    /// The callee itself is lowered in the same project and can only return
    /// its own fresh array (never storage or an in parameter).
    pub(super) fn detached_array_call(&self, e: &Expr, types: &Types) -> bool {
        let ExprKind::Call { callee, .. } = &e.kind else {
            return false;
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return false;
        };
        let Some(owner) = self.owned_class_place(expr, types) else {
            return false;
        };
        self.classes.is_some_and(|classes| {
            classes
                .readonly_methods
                .get(owner)
                .is_some_and(|members| members.contains(name.text.as_str()))
        }) && types.method(e).is_some_and(|method| {
            method.owner.as_deref() == Some(owner) && matches!(method.ret, Type::Array(_, 1))
        })
    }
}

/// A fresh object can only invoke one known public constructor with exact
/// scalar arguments. No object initializers, conversions or dynamic allocation
/// identity are introduced.
pub(super) fn new_class(e: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    let ExprKind::New {
        ty: Some(declared),
        args,
        init,
        items,
    } = &e.kind
    else {
        return Err("native class allocation requires an explicit type".into());
    };
    let class = scope
        .class_name(ty(types, e)?)
        .ok_or("unsupported native class allocation")?;
    if scope.sealed_class_decl(declared) != Some(class) || !init.is_empty() || !items.is_empty() {
        return Err("unsupported native class initializer".into());
    }
    let params = scope
        .classes
        .and_then(|classes| classes.constructors.get(class))
        .ok_or("native class allocation requires one public constructor")?;
    let args = args.as_deref().unwrap_or_default();
    if args.len() != params.len()
        || types.constructor(e).is_some_and(|index| index != 0)
        || types.constructor_rest(e).is_some()
    {
        return Err("unsupported native resolved constructor".into());
    }
    let mut values = Vec::new();
    for (arg, param) in args.iter().zip(*params) {
        let actual = ty(types, &arg.value)?;
        if arg.name.is_some()
            || arg.pass.is_some()
            || param.pass.is_some()
            || param.params
            || param.default.is_some()
            || scope.decl_type(&param.ty)? != numeric_type(actual)?
        {
            return Err("native class constructor needs exact scalar arguments".into());
        }
        values.push(expression(&arg.value, types, scope)?);
    }
    Ok(format!("Ys{class}::new({})", values.join(", ")))
}
