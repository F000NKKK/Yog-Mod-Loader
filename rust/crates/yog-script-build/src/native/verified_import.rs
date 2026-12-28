//! Checked authored call sites for an offline-verified Rust import adapter.
//! Each adapter has its own wire types, and result records stay lexical.
use super::{
    NativeImportPlan, Result,
    emit::{self, Scope},
};
use yog_codegen_ys::interop::{RecordBinding, RustLayout};
use yog_script_analyze::{
    MethodUse, Type, Types,
    ast::{Arg, Expr, ExprKind, TypeKind},
};

pub(super) fn selected<'a>(
    method: &MethodUse,
    scope: &Scope<'a>,
) -> Option<(usize, &'a NativeImportPlan)> {
    scope
        .classes?
        .verified_imports
        .iter()
        .enumerate()
        .find(|(_, plan)| {
            let binding = &plan.generated.binding;
            method.owner.as_deref() == Some(&binding.class_name)
                && method.name == binding.method_name
        })
}

pub(super) fn record<'a>(name: &str, scope: &Scope<'a>) -> Option<&'a RecordBinding> {
    scope
        .classes?
        .verified_imports
        .iter()
        .flat_map(|plan| &plan.generated.binding.records)
        .find(|record| record.name == name)
}

pub(super) fn call(
    e: &Expr,
    callee: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let method = types.method(e)?;
    let (index, plan) = selected(method, scope)?;
    Some((|| {
        let binding = &plan.generated.binding;
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Err("verified Rust import requires its generated class receiver".into());
        };
        if scope.host_services.is_none()
            || scope.stateless_mod.is_none()
            || method.owner_arity != 0
            || method.overload != 0
            || method.generics != 0
            || method.extension
            || !matches!(&expr.kind, ExprKind::Ident(owner) if owner == &binding.class_name && !types.is_local(expr))
            || name.text != binding.method_name
            || args.len() != binding.parameters.len()
            || method.taken.len() != args.len()
        {
            return Err("verified Rust import requires its exact stateless signature".into());
        }
        let generator = Arguments {
            index,
            plan,
            types,
            scope,
        };
        let values = args
            .iter()
            .zip(&binding.parameters)
            .zip(&method.taken)
            .map(|((arg, field), wanted)| {
                if types.of(&arg.value) != Some(wanted) {
                    return Err("verified Rust import argument type mismatch".into());
                }
                generator.value(arg, &field.layout)
            })
            .collect::<Result<Vec<_>>>()?;
        scope
            .host_services
            .ok_or("verified import requires SDK")?
            .set(true);
        Ok(format!(
            "yog_verified_import_{index}::invoke({})",
            values.join(", ")
        ))
    })())
}

struct Arguments<'a, 's> {
    index: usize,
    plan: &'a NativeImportPlan,
    types: &'s Types,
    scope: &'s Scope<'a>,
}

impl Arguments<'_, '_> {
    fn value(&self, arg: &Arg, layout: &RustLayout) -> Result<String> {
        if arg.name.is_some()
            || arg.pass.is_some()
            || self.types.conversion(&arg.value).is_some()
            || self.types.recast(&arg.value).is_some()
        {
            return Err("verified Rust import requires exact positional arguments".into());
        }
        match layout {
            RustLayout::Scalar { scalar } => {
                let expected =
                    scalar_type(*scalar).ok_or("unsupported verified Rust argument scalar")?;
                if self.types.of(&arg.value) != Some(&expected) {
                    return Err("verified Rust scalar width mismatch".into());
                }
                let value = emit::expression(&arg.value, self.types, self.scope)?;
                Ok(if expected == Type::String {
                    format!("({value}).to_owned()")
                } else {
                    value
                })
            }
            RustLayout::Record { name, .. } => {
                let (record_index, record) = self
                    .plan
                    .generated
                    .binding
                    .records
                    .iter()
                    .enumerate()
                    .find(|(_, r)| &r.wire_name == name)
                    .ok_or("missing verified request record")?;
                let ExprKind::New {
                    ty: Some(declared),
                    args: Some(args),
                    init,
                    items,
                } = &arg.value.kind
                else {
                    return Err(
                        "verified request record requires direct positional construction".into(),
                    );
                };
                if !matches!(&declared.kind, TypeKind::Path {path,args} if path.len()==1 && args.is_empty() && path[0].text==record.name)
                    || !matches!(self.types.of(&arg.value), Some(Type::Own(name, generic)) if name==&record.name && generic.is_empty())
                    || !init.is_empty()
                    || !items.is_empty()
                    || self.types.constructor_rest(&arg.value).is_some()
                    || args.len() != record.fields.len()
                {
                    return Err("verified request record layout mismatch".into());
                }
                let fields = args
                    .iter()
                    .zip(&record.fields)
                    .enumerate()
                    .map(|(i, (arg, field))| {
                        Ok(format!("part_{i}: {}", self.value(arg, &field.layout)?))
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(format!(
                    "yog_verified_import_{}::YogImportWire{record_index} {{ {} }}",
                    self.index,
                    fields.join(", ")
                ))
            }
            _ => Err(
                "verified native request currently requires exact scalars or constructed records"
                    .into(),
            ),
        }
    }
}

fn scalar_type(scalar: yog_codegen_ys::interop::RustScalar) -> Option<Type> {
    use yog_codegen_ys::interop::RustScalar as S;
    Some(match scalar {
        S::Bool => Type::Bool,
        S::I8 => Type::I8,
        S::I16 => Type::I16,
        S::I32 => Type::I32,
        S::I64 => Type::I64,
        S::U8 => Type::U8,
        S::U16 => Type::U16,
        S::U32 => Type::U32,
        S::U64 => Type::U64,
        S::F32 => Type::F32,
        S::F64 => Type::F64,
        S::String => Type::String,
        _ => return None,
    })
}

/// Keep the result's record borrowed from its immutable Result local. Only
/// an exact checked Unwrap of a verified nullable record is admitted.
pub(super) fn local(
    item: &Type,
    declared: Option<&yog_script_analyze::ast::Type>,
    value: &Expr,
    mutable: bool,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let Type::Own(name, args) = item else {
        return None;
    };
    if !args.is_empty() || record(name, scope).is_none() {
        return None;
    }
    Some((|| {
        if mutable
            || !types
                .method(value)
                .is_some_and(|m| m.name == yog_script_ids::members::UNWRAP)
        {
            return Err("verified Rust record local requires immutable Result.Unwrap()".into());
        }
        if let Some(declared) = declared {
            let TypeKind::Nullable(inner) = &declared.kind else {
                return Err("verified Rust record local requires exact nullable type".into());
            };
            if !matches!(&inner.kind, TypeKind::Path{path,args} if path.len()==1 && args.is_empty() && path[0].text==*name)
            {
                return Err("verified Rust record local type mismatch".into());
            }
        }
        super::rust_import::result::method(value, types, scope)
            .ok_or_else(|| "verified Rust record local requires its checked Result".to_owned())?
    })())
}

/// The exact scalar field of a narrowed lexical imported record; strings
/// borrow the decoded owner and numeric widths are never inferred from ranges.
pub(super) fn read(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &e.kind
    else {
        return None;
    };
    let ExprKind::Ident(owner) = &expr.kind else {
        return None;
    };
    let (binding, item) = scope.nullable_values.get(owner)?;
    let Type::Own(record_name, generics) = item else {
        return None;
    };
    if !generics.is_empty() {
        return None;
    }
    let record = record(record_name, scope)?;
    Some((|| {
        if types.local_binding(expr) != Some(*binding)
            || types.of(expr) != Some(item)
            || types.conversion(expr).is_some()
            || types.recast(expr).is_some()
        {
            return Err(
                "verified Rust record projection requires its checked non-null owner".into(),
            );
        }
        let (index, field) = record
            .fields
            .iter()
            .enumerate()
            .find(|(_, f)| f.name == name.text)
            .ok_or("unknown verified Rust record property")?;
        let RustLayout::Scalar { scalar } = field.layout else {
            return Err(
                "verified native record projection currently requires scalar or text".into(),
            );
        };
        let expected = scalar_type(scalar).ok_or("unsupported verified native record scalar")?;
        if types.of(e) != Some(&expected)
            || types.conversion(e).is_some()
            || types.recast(e).is_some()
        {
            return Err("verified native record property type mismatch".into());
        }
        let field = format!(
            "({}).as_ref().expect(\"checked non-null Rust import record\").part_{index}",
            emit::ident("v", owner)?
        );
        Ok(if expected == Type::String {
            format!("({field}).as_str()")
        } else {
            field
        })
    })())
}
