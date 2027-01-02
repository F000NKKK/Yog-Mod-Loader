//! Narrow owned-class lowering: inline sealed objects, explicit transfers
//! and checked borrowing. Class references never become general Rust values.
use super::{Result, Scope, expression, ident, ty};
use yog_script_analyze::{
    CollectionKind, Type, Types,
    ast::{Arg, Expr, ExprKind, Param, Pass},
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

    pub(super) fn promoted_class<'t>(&self, e: &Expr, types: &'t Types) -> Option<&'t str> {
        let binding = types.local_binding(e)?;
        let name = self.class_name(types.of(e)?)?;
        (self.promoted_classes.contains_key(&binding)
            && self.classes?.local_owners?.bindings.get(&binding)?.as_str() == name)
            .then_some(name)
    }

    pub(super) fn promoted_place(&self, e: &Expr) -> Result<String> {
        let ExprKind::Ident(name) = &e.kind else {
            return Err("native authored owner requires a local binding".into());
        };
        ident("v", name)
    }

    pub(super) fn promoted_loan_view(&self, arg: &Arg, types: &Types) -> Option<&str> {
        self.promoted_class(&arg.value, types)?;
        if arg.pass != Some(Pass::In) {
            return None;
        }
        let loan = types.interface_loan_at(&arg.value)?;
        if types.local_binding(&arg.value) != Some(loan.binding) {
            return None;
        }
        self.classes?
            .local_owners?
            .views
            .iter()
            .find_map(|(contract, view)| (contract == &loan.contract).then_some(view.as_str()))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn promoted_call(
        &self,
        receiver: &Expr,
        class: &str,
        name: &str,
        method: &yog_script_analyze::MethodUse,
        args: &[Arg],
        arguments: &[String],
        result: &Type,
        types: &Types,
    ) -> Result<String> {
        let classes = self.classes.ok_or("missing native class members")?;
        let readonly = classes
            .readonly_methods
            .get(class)
            .is_some_and(|names| names.contains(name));
        let mutable = classes
            .mutating_methods
            .get(class)
            .is_some_and(|names| names.contains(name));
        if method.owner.as_deref() != Some(class)
            || method.owner_arity != 0
            || method.overload != 0
            || method.generics != 0
            || method.extension
            || method.rest_from.is_some()
            || (!readonly && !mutable)
            || (!readonly
                && types
                    .local_binding(receiver)
                    .and_then(|id| self.promoted_classes.get(&id))
                    != Some(&true))
            || method.taken.len() != args.len()
            || args.iter().zip(&method.taken).any(|(arg, want)| {
                arg.pass.is_some()
                    || types.of(&arg.value) != Some(want)
                    || super::local_scalar(want).is_err()
            })
            || result != &method.ret
            || (!matches!(result, Type::Void) && super::local_scalar(result).is_err())
        {
            return Err("unsupported native authored concrete instance call".into());
        }
        let owner = self.promoted_place(receiver)?;
        let symbol = ident("ys", name)?;
        let names = (0..arguments.len())
            .map(|i| format!("__yog_arg_{i}"))
            .collect::<Vec<_>>();
        let evaluate = if arguments.is_empty() {
            String::new()
        } else {
            format!(
                "let ({},) = ({},); ",
                names.join(", "),
                arguments.join(", ")
            )
        };
        Ok(format!(
            r#"{{ {evaluate}{owner}.access_local::<Ys{class}, _>(|instance| instance.{symbol}({})).expect("checked authored concrete instance") }}"#,
            names.join(", ")
        ))
    }

    pub(in crate::native) fn owned_local(&self, e: &Expr, types: &Types) -> bool {
        matches!(e.kind, ExprKind::Ident(_))
            && types.is_local(e)
            && !self.borrowed_parameter(e, types)
            && self.promoted_class(e, types).is_none()
            && types.of(e).is_some_and(|ty| self.class_name(ty).is_some())
    }

    pub(in crate::native) fn owned_class_place<'t>(
        &self,
        e: &Expr,
        types: &'t Types,
    ) -> Option<&'t str> {
        if self.owned_local(e, types)
            || self.instance_field(e, types).is_some()
            || self.owned_list_element(e, types).is_some()
        {
            self.class_name(types.of(e)?)
        } else {
            None
        }
    }

    /// Indexing an owned class list may only borrow the element in place.
    /// No alias or copy of the object is introduced.
    pub(super) fn owned_list_element<'e>(
        &self,
        value: &'e Expr,
        types: &Types,
    ) -> Option<&'e Expr> {
        let ExprKind::Index {
            expr,
            args,
            safe: false,
        } = &value.kind
        else {
            return None;
        };
        let [index] = args.as_slice() else {
            return None;
        };
        let (kind, item) = self.collections.checked(types.of(expr)?)?;
        (kind == CollectionKind::List
            && self.class_name(item).is_some()
            && types.of(value)? == item
            && types.of(index)? == &Type::I32
            && (self.instance_field(expr, types).is_some()
                || matches!(expr.kind, ExprKind::Ident(_))
                    && types.is_local(expr)
                    && !self.borrowed_parameter(expr, types)))
        .then_some(expr.as_ref())
    }

    /// Read one element directly from a flat readonly indexed class
    /// collection. The generated borrow cannot escape as an owner.
    pub(super) fn borrowed_class_element<'e>(
        &self,
        value: &'e Expr,
        types: &Types,
    ) -> Option<&'e Expr> {
        let ExprKind::Index {
            expr,
            args,
            safe: false,
        } = &value.kind
        else {
            return None;
        };
        let [index] = args.as_slice() else {
            return None;
        };
        if (!(self.borrowed_parameter(expr, types) && matches!(expr.kind, ExprKind::Ident(_)))
            && !self.readonly_collection_property(expr, types))
            || self.mutable_borrowed_parameter(expr, types)
            || types.of(index)? != &Type::I32
        {
            return None;
        }
        let item = match types.of(expr)? {
            Type::Array(item, 1) => item.as_ref(),
            collection => {
                let (kind, item) = self.collections.checked(collection)?;
                if !matches!(kind, CollectionKind::List | CollectionKind::ReadOnlyList) {
                    return None;
                }
                item
            }
        };
        (self.class_name(item).is_some() && types.of(value)? == item).then_some(expr.as_ref())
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

pub(super) fn is_owned_class_call(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    let ExprKind::Call { callee, .. } = &value.kind else {
        return false;
    };
    matches!(&callee.kind, ExprKind::Member { expr, safe: false, .. }
        if scope.owned_class_place(expr, types).is_some() || scope.promoted_class(expr, types).is_some())
}

/// A fresh object can only invoke one known public constructor with exact
/// scalar arguments, fresh arrays or explicit moves of resolved owned
/// array/Shared locals. No object
/// initializers, conversions or dynamic allocation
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
    let overloads = scope
        .classes
        .and_then(|classes| classes.constructors.get(class))
        .ok_or("native class allocation requires a public constructor")?;
    let index = types.constructor(e).unwrap_or(0);
    if overloads.len() > 1 && types.constructor(e).is_none() {
        return Err("native class allocation requires a checked overload".into());
    }
    let params = overloads
        .get(index)
        .and_then(|param| *param)
        .ok_or("native class allocation requires a public constructor")?;
    let args = args.as_deref().unwrap_or_default();
    if args.len() != params.len() || types.constructor_rest(e).is_some() {
        return Err("unsupported native resolved constructor".into());
    }
    let mut values = Vec::new();
    for (arg, param) in args.iter().zip(params) {
        if let Some(value) = crate::native::di::constructor_argument(arg, param, types, scope) {
            values.push(value?);
            continue;
        }
        let actual = ty(types, &arg.value)?;
        if let Some(array) = owned_array_argument(arg, param, types, scope) {
            values.push(array?);
            continue;
        }
        if arg.name.is_some() || param.params || param.default.is_some() || arg.pass != param.pass {
            return Err("native class constructor needs exact arguments".into());
        }
        if param.pass.is_none()
            && let Some(layout) = super::optional_scalar_type(&param.ty)
        {
            let item = layout
                .strip_prefix("Option<")
                .and_then(|v| v.strip_suffix('>'))
                .ok_or("native nullable scalar constructor layout")?;
            values.push(super::nullable::scalar_value(
                &arg.value, item, types, scope,
            )?);
        } else if param.pass == Some(Pass::Move)
            && matches!(
                scope.collections.written(&param.ty),
                Some((yog_script_analyze::CollectionKind::List, _))
            )
            && scope.decl_type(&param.ty)? == scope.checked_type(actual)?
        {
            values.push(super::collections::move_list_argument(
                &arg.value, types, scope,
            )?);
        } else if param.pass == Some(Pass::Move)
            && actual == &Type::String
            && super::text::written_string(&param.ty)
        {
            values.push(super::text::move_argument(&arg.value, types, scope)?);
        } else if param.pass.is_none()
            && actual == &Type::String
            && super::text::written_string(&param.ty)
        {
            values.push(expression(&arg.value, types, scope)?);
        } else if param.pass.is_none()
            && let Some(layout) = super::vector::layout(actual, types)
        {
            let declaration = scope
                .classes
                .and_then(|classes| classes.class_types.get(class))
                .and_then(|types| super::vector::declared(&param.ty, types));
            if declaration != Some(layout)
                || types.conversion(&arg.value).is_some()
                || types.recast(&arg.value).is_some()
            {
                return Err(
                    "native numerical vector constructor requires an exact checked value".into(),
                );
            }
            values.push(expression(&arg.value, types, scope)?);
        } else if param.pass.is_none()
            && (scope.record_name(actual).is_some() || scope.struct_name(actual).is_some())
        {
            // Only already-proven inline Copy value layouts enter this path.
            // Class identity, collection ownership and conversions do not.
            if scope.decl_type(&param.ty)? != scope.checked_type(actual)?
                || types.conversion(&arg.value).is_some()
                || types.recast(&arg.value).is_some()
            {
                return Err("native value constructor requires an exact checked value".into());
            }
            values.push(expression(&arg.value, types, scope)?);
        } else if param.pass == Some(Pass::In)
            && matches!(actual, Type::Array(_, 1))
            && scope.decl_type(&param.ty)? == scope.checked_type(actual)?
            && (types.is_local(&arg.value) || scope.instance_field(&arg.value, types).is_some())
        {
            values.push(format!("&({})[..]", expression(&arg.value, types, scope)?));
        } else if param.pass.is_none()
            && scope.decl_type(&param.ty)? == super::local_scalar(actual)?
        {
            values.push(expression(&arg.value, types, scope)?);
        } else {
            return Err(
                "native class constructor needs exact scalars or checked array ownership".into(),
            );
        }
    }
    Ok(format!(
        "Ys{class}::{}({})",
        crate::native::constructor_symbol(index),
        values.join(", ")
    ))
}

/// Owned flat arrays can be handed to the exact selected constructor
/// without copying their storage. Field moves and borrowed places remain
/// outside this path, as does allocation of uninitialized record elements.
fn owned_array_argument(
    arg: &Arg,
    param: &Param,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    if param.pass.is_some() || !matches!(types.of(&arg.value), Some(Type::Array(_, 1))) {
        return None;
    }
    Some((|| {
        if arg.name.is_some()
            || param.params
            || param.default.is_some()
            || types.conversion(&arg.value).is_some()
            || types.recast(&arg.value).is_some()
            || scope.decl_type(&param.ty)? != scope.checked_type(ty(types, &arg.value)?)?
        {
            return Err("native owned array constructor requires an exact argument".into());
        }
        let source = match (arg.pass, &arg.value.kind) {
            (None, ExprKind::NewArray { .. }) => return expression(&arg.value, types, scope),
            (Some(Pass::Move), ExprKind::Ident(_)) => &arg.value,
            (None, ExprKind::Move(source)) => source.as_ref(),
            _ => {
                return Err(
                    "native owned array constructor requires fresh allocation or explicit move"
                        .into(),
                );
            }
        };
        if !matches!(source.kind, ExprKind::Ident(_))
            || !types.is_local(source)
            || scope.borrowed_parameter(source, types)
            || scope.mutable_borrowed_parameter(source, types)
        {
            return Err("native array constructor move requires an owned local".into());
        }
        expression(source, types, scope)
    })())
}

/// Construct the exact checked positional value shape. This is inline
/// storage, not general object allocation or a user-defined constructor.
pub(super) fn new_value(e: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    new_value_with(e, types, scope, |value| expression(value, types, scope))
}

/// Share the exact checked positional layout with restricted expression
/// emitters, which may independently reject effectful argument expressions.
pub(in crate::native) fn new_value_with(
    e: &Expr,
    types: &Types,
    scope: &Scope<'_>,
    render: impl Fn(&Expr) -> Result<String>,
) -> Result<String> {
    let ExprKind::New {
        ty: Some(declared),
        args: Some(args),
        init,
        items,
    } = &e.kind
    else {
        return Err("native value construction requires positional components".into());
    };
    let yog_script_analyze::ast::TypeKind::Path {
        path,
        args: generics,
    } = &declared.kind
    else {
        return Err("native value construction requires a checked positional shape".into());
    };
    let [name] = path.as_slice() else {
        return Err("native value construction requires one exact type".into());
    };
    if !generics.is_empty()
        || !init.is_empty()
        || !items.is_empty()
        || scope
            .record_name(ty(types, e)?)
            .or_else(|| scope.struct_name(types.of(e)?))
            != Some(name.text.as_str())
        || types.constructor_rest(e).is_some()
    {
        return Err("unsupported native value initializer".into());
    }
    let parts = scope
        .value_constructor_shapes
        .get(name.text.as_str())
        .ok_or("unknown native value constructor")?;
    let layouts = scope
        .value_constructor_layouts
        .get(name.text.as_str())
        .ok_or("missing checked native argument layouts")?;
    if parts.len() != args.len() || layouts.len() != args.len() {
        return Err("native value construction needs every positional argument".into());
    }
    let mut values = Vec::with_capacity(args.len());
    for (arg, layout) in args.iter().zip(layouts) {
        if arg.name.is_some()
            || arg.pass.is_some()
            || types.conversion(&arg.value).is_some()
            || types.recast(&arg.value).is_some()
            || scope.checked_type(ty(types, &arg.value)?)? != *layout
        {
            return Err("native value construction requires exact positional values".into());
        }
        values.push(render(&arg.value)?);
    }
    Ok(format!("Ys{}::new({})", name.text, values.join(", ")))
}
