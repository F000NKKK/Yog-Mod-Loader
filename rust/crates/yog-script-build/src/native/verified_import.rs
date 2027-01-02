//! Checked authored call sites for an offline-verified Rust import adapter.
//! Contracts share native record carriers; decoded and constructed locals stay lexical.
use super::{
    NativeImportPlan, Result,
    emit::{self, Scope},
    import_plan::Carriers,
};
use yog_codegen_ys::interop::{
    CollectionLayout, EnumBinding, EnumPayloadBinding, FieldBinding, RecordBinding, RustLayout,
};
use yog_data::schema::ShapeNode;
use yog_script_analyze::{
    MethodUse, Type, Types,
    ast::{Arg, Expr, ExprKind, Param, Pass, TypeKind},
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
        .carriers
        .iter()
        .flat_map(|carrier| carrier.records)
        .find(|record| record.name == name)
}

pub(super) fn enumeration<'a>(name: &str, scope: &Scope<'a>) -> Option<&'a EnumBinding> {
    scope
        .classes?
        .carriers
        .iter()
        .flat_map(|carrier| carrier.enums)
        .find(|enumeration| enumeration.name == name)
}

/// Resolve checked enum cases and payload construction to one canonical carrier.
pub(super) fn enum_literal(
    value: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let (member, arguments) = match &value.kind {
        ExprKind::Call { callee, args } => (callee.as_ref(), Some(args.as_slice())),
        _ => (value, None),
    };
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &member.kind
    else {
        return None;
    };
    let ExprKind::Ident(owner) = &expr.kind else {
        return None;
    };
    if types.is_local(expr) {
        return None;
    }
    let Type::Own(checked, args) = types.of(value)? else {
        return None;
    };
    if checked != owner || !args.is_empty() {
        return None;
    }
    let classes = scope.classes?;
    let (index, carrier, enumeration) =
        classes
            .carriers
            .iter()
            .enumerate()
            .find_map(|(i, carrier)| {
                carrier
                    .enums
                    .iter()
                    .find(|e| &e.name == owner)
                    .map(|e| (i, *carrier, e))
            })?;
    Some((|| {
        if types.conversion(value).is_some() || types.recast(value).is_some() {
            return Err("verified enum requires its exact checked type".into());
        }
        let case = enumeration
            .case_index(&name.text)
            .ok_or("unknown verified enum case")?;
        scope.require_sdk_dependency()?;
        classes
            .used_verified_records
            .borrow_mut()
            .insert((index, enumeration.name.clone()));
        let prefix = format!(
            "yog_verified_records::{}::Case{case}",
            super::import_plan::shared_enum_name(enumeration)
        );
        let generator = Arguments::new(carrier.records, carrier.enums, types, scope, true);
        match (&enumeration.variants[case].payload, arguments) {
            (None, None) => Ok(prefix),
            (Some(EnumPayloadBinding::Named { fields }), Some(args))
                if fields.len() == args.len() =>
            {
                let values = args
                    .iter()
                    .zip(fields)
                    .enumerate()
                    .map(|(i, (arg, field))| {
                        generator
                            .request_value(arg, field)
                            .map(|value| format!("part_{i}: {value}"))
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(format!("{prefix} {{ {} }}", values.join(", ")))
            }
            (Some(EnumPayloadBinding::Wrapped { ty, layout, shape }), Some([arg])) => {
                let field = FieldBinding {
                    name: "Value".into(),
                    wire_name: yog_data::schema::WRAPPED.into(),
                    ty: ty.clone(),
                    layout: layout.clone(),
                    required: true,
                    shape: shape.root.clone(),
                    range: None,
                };
                let value = generator.request_value(arg, &field)?;
                Ok(format!("{prefix}({value})"))
            }
            _ => Err("verified enum requires its exact case and payload arity".into()),
        }
    })())
}

/// Only exact dependency records with a nonescaping scalar/record layout
/// are admitted here. Optional and collection ownership remains explicit.
fn loanable(layout: &RustLayout) -> bool {
    match layout {
        RustLayout::Scalar { scalar } => scalar_type(*scalar).is_some(),
        RustLayout::UnitEnum { .. } => true,
        RustLayout::Record { fields, .. } => fields.iter().all(|field| loanable(&field.layout)),
        RustLayout::Optional { .. }
        | RustLayout::List { .. }
        | RustLayout::Map { .. }
        | RustLayout::Tuple { .. }
        | RustLayout::TaggedEnum { .. } => false,
    }
}

/// Owning a finite dependency value is independent of whether it can be lent
/// as a scalar record. Tagged variants retain their own payload and layout.
fn owned_value_layout(layout: &RustLayout) -> bool {
    match layout {
        RustLayout::Scalar { scalar } => scalar_type(*scalar).is_some(),
        RustLayout::UnitEnum { .. } => true,
        RustLayout::Record { fields, .. } => {
            fields.iter().all(|field| owned_value_layout(&field.layout))
        }
        RustLayout::TaggedEnum { variants, .. } => {
            variants.iter().all(|variant| match &variant.payload {
                yog_codegen_ys::interop::RustVariantLayout::Unit => true,
                yog_codegen_ys::interop::RustVariantLayout::Named { fields } => {
                    fields.iter().all(|field| owned_value_layout(&field.layout))
                }
                yog_codegen_ys::interop::RustVariantLayout::Wrapped { layout, .. } => {
                    owned_value_layout(layout)
                }
            })
        }
        RustLayout::Optional { of } | RustLayout::List { of } | RustLayout::Map { of } => {
            owned_value_layout(of)
        }
        RustLayout::Tuple { items } => items.iter().all(|item| owned_value_layout(&item.layout)),
    }
}

fn find_record<'a>(
    name: &str,
    carriers: &[Carriers<'a>],
) -> Option<(usize, Carriers<'a>, &'a RecordBinding)> {
    carriers
        .iter()
        .copied()
        .enumerate()
        .find_map(|(i, carrier)| {
            carrier
                .records
                .iter()
                .find(|r| r.name == name)
                .map(|record| (i, carrier, record))
        })
}

/// A sequence element owns a finite, verified value rather than a live
/// object reference. Records and enums share this nominal collection path.
#[derive(Clone, Copy)]
enum OwnedItem<'a> {
    Record(&'a RecordBinding),
    Enum(&'a EnumBinding),
}

fn owned_list_binding<'a>(
    name: &str,
    scope: &Scope<'a>,
) -> Option<(usize, Carriers<'a>, OwnedItem<'a>)> {
    let carriers = &scope.classes?.carriers;
    if let Some((index, carrier, record)) = find_record(name, carriers) {
        return record
            .fields
            .iter()
            .all(|field| owned_value_layout(&field.layout))
            .then_some((index, carrier, OwnedItem::Record(record)));
    }
    carriers
        .iter()
        .copied()
        .enumerate()
        .find_map(|(index, carrier)| {
            let enumeration = carrier.enums.iter().find(|item| item.name == name)?;
            let finite = enumeration.variants.iter().all(|case| match &case.payload {
                None => true,
                Some(EnumPayloadBinding::Named { fields }) => {
                    fields.iter().all(|field| owned_value_layout(&field.layout))
                }
                Some(EnumPayloadBinding::Wrapped { layout, .. }) => owned_value_layout(layout),
            });
            finite.then_some((index, carrier, OwnedItem::Enum(enumeration)))
        })
}

impl<'a> OwnedItem<'a> {
    fn identity(self) -> &'a str {
        match self {
            Self::Record(record) => &record.name,
            Self::Enum(enumeration) => &enumeration.name,
        }
    }
    fn wire_identity(self) -> &'a str {
        match self {
            Self::Record(record) => &record.wire_name,
            Self::Enum(enumeration) => &enumeration.wire_name,
        }
    }
    fn rust_type(self, carrier: Carriers<'_>) -> Result<String> {
        match self {
            Self::Record(record) => super::import_plan::owned_record_type(carrier, record),
            Self::Enum(enumeration) => Ok(format!(
                "yog_verified_records::{}",
                super::import_plan::shared_enum_name(enumeration)
            )),
        }
    }
}

pub(super) fn owned_list_item(item: &Type, scope: &Scope<'_>) -> Option<String> {
    let Type::Own(name, args) = item else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let (_, carrier, binding) = owned_list_binding(name, scope)?;
    binding.rust_type(carrier).ok()
}

pub(super) fn written_owned_list_item(
    item: &yog_script_analyze::ast::Type,
    scope: &Scope<'_>,
) -> Option<String> {
    let TypeKind::Path { path, args } = &item.kind else {
        return None;
    };
    let [name] = path.as_slice() else { return None };
    if !args.is_empty() {
        return None;
    }
    let (_, carrier, binding) = owned_list_binding(&name.text, scope)?;
    binding.rust_type(carrier).ok()
}

pub(super) fn construct_owned_list(item: &Type, scope: &Scope<'_>) -> Option<Result<String>> {
    let Type::Own(name, args) = item else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let (index, carrier, binding) = owned_list_binding(name, scope)?;
    Some((|| {
        scope.require_sdk_dependency()?;
        scope
            .classes
            .ok_or("verified value requires project scope")?
            .used_verified_records
            .borrow_mut()
            .insert((index, binding.identity().to_owned()));
        Ok(format!("Vec::<{}>::new()", binding.rust_type(carrier)?))
    })())
}

pub(super) fn owned_list_value(
    value: &Expr,
    item: &Type,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let Type::Own(name, args) = item else {
        return Err("expected imported value".into());
    };
    if !args.is_empty() || types.of(value) != Some(item) {
        return Err("imported value list requires its exact element type".into());
    }
    let (_, carrier, binding) = owned_list_binding(name, scope)
        .ok_or("imported value list requires finite owned layout")?;
    match binding {
        OwnedItem::Record(record) => {
            Arguments::new(carrier.records, carrier.enums, types, scope, true)
                .construct(record, value)
        }
        OwnedItem::Enum(_) => enum_literal(value, types, scope)
            .ok_or("imported enum list requires a fresh checked enum case")?,
    }
}

pub(super) fn readonly_parameter<'a>(
    param: &Param,
    carriers: &[Carriers<'a>],
) -> Option<(usize, &'a RecordBinding)> {
    let TypeKind::Path { path, args } = &param.ty.kind else {
        return None;
    };
    let [name] = path.as_slice() else {
        return None;
    };
    if param.pass != Some(Pass::In) || !args.is_empty() {
        return None;
    }
    let (index, _, record) = find_record(&name.text, carriers)?;
    record
        .fields
        .iter()
        .all(|field| loanable(&field.layout))
        .then_some((index, record))
}

/// Register the same checked immutable carrier and binding for every authored
/// synchronous method, independent of whether it belongs to a class or module.
pub(super) fn borrowed_parameter(param: &Param, scope: &mut Scope<'_>) -> Option<Result<String>> {
    let classes = scope.classes?;
    let (index, record) = readonly_parameter(param, &classes.carriers)?;
    Some((|| {
        if param.extension || param.params || param.default.is_some() || param.lifetime.is_some() {
            return Err("verified record loan requires an ordinary readonly parameter".into());
        }
        scope.require_sdk_dependency()?;
        classes
            .used_verified_records
            .borrow_mut()
            .insert((index, record.name.clone()));
        let id = Types::binding_id(&param.name);
        scope.verified_record_locals.insert(id);
        scope.borrowed_values.insert(id);
        let layout = super::import_plan::borrowed_record_type(classes.carriers[index], record)?;
        Ok(format!(
            "{}: &{layout}",
            emit::ident("v", &param.name.text)?
        ))
    })())
}

/// Borrow a checked dependency record at an authored synchronous call.
/// A forwarded loan stays a reference; an owned lexical local is borrowed
/// in place. No generated DTO conversion, clone or heap allocation.
pub(super) fn loan_argument(
    arg: &Arg,
    wanted: &Type,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let Type::Own(name, generic) = wanted else {
        return None;
    };
    if !generic.is_empty() {
        return None;
    }
    let (_, carrier, record) = find_record(name, &scope.classes?.carriers)?;
    Some((|| {
        if arg.name.is_some()
            || !matches!(arg.pass, None | Some(Pass::In))
            || types.of(&arg.value) != Some(wanted)
            || types.conversion(&arg.value).is_some()
            || types.recast(&arg.value).is_some()
            || !record.fields.iter().all(|field| loanable(&field.layout))
        {
            return Err("verified record loan requires its exact immutable type".into());
        }
        if let ExprKind::Ident(owner) = &arg.value.kind
            && let Some(id) = types.local_binding(&arg.value)
            && scope.verified_record_locals.contains(&id)
        {
            let place = emit::ident("v", owner)?;
            return Ok(if scope.borrowed_values.contains(&id) {
                place
            } else {
                format!("&{place}")
            });
        }
        let generator = Arguments::new(carrier.records, carrier.enums, types, scope, false);
        Ok(format!("&({})", generator.construct(record, &arg.value)?))
    })())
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
        let generator = Arguments::new(
            &plan.generated.binding.records,
            &plan.generated.binding.enums,
            types,
            scope,
            false,
        );
        let values = generator.checked_values(args, &binding.parameters, &method.taken)?;
        scope
            .host_services
            .ok_or("verified import requires SDK")?
            .set(true);
        scope
            .classes
            .ok_or("verified import requires project scope")?
            .used_verified_imports
            .borrow_mut()
            .insert(index);
        Ok(format!(
            "yog_verified_import_{index}::invoke({})",
            values.join(", ")
        ))
    })())
}

fn factory_value_type(view: &Type, nullable: bool) -> Type {
    if nullable {
        Type::Nullable(Box::new(view.clone()))
    } else {
        view.clone()
    }
}

/// Select the factory through the ordinary checked method use. The identity
/// comes from the resolved interface, not the factory's untrusted spelling.
pub(super) fn factory_call(
    e: &Expr,
    callee: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let method = types.method(e)?;
    let classes = scope.classes?;
    let (index, request, view, nullable, _) =
        classes
            .object_proxies?
            .checked_factories()
            .find(|(_, request, _, _, _)| {
                method.owner.as_deref() == Some(request.class_name.as_str())
                    && method.name == request.method_name
            })?;
    Some((|| {
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Err("object factory requires its generated class receiver".into());
        };
        if scope.host_services.is_none()
            || scope.stateless_mod.is_none()
            || method.owner_arity != 0
            || method.overload != 0
            || method.generics != 0
            || method.extension
            || method.rest_from.is_some()
            || !matches!(&expr.kind, ExprKind::Ident(owner) if owner == &request.class_name && !types.is_local(expr))
            || name.text != request.method_name
            || method.taken_result != factory_value_type(view, nullable)
            || types.of(e) != Some(&method.taken_result)
        {
            return Err("object factory requires an exact stateless signature".into());
        }
        let generator = Arguments::new(&request.records, &request.enums, types, scope, false);
        let values = generator.checked_values(args, &request.parameters, &method.taken)?;
        scope.require_sdk_dependency()?;
        scope.host_services.unwrap().set(true);
        classes.used_object_factories.borrow_mut().insert(index);
        Ok(format!(
            "yog_object_factory_{index}::invoke({}).expect(\"object transport failed\")",
            values.join(", ")
        ))
    })())
}

pub(super) fn is_factory_result(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    let Some(method) = types.method(value) else {
        return false;
    };
    scope
        .classes
        .and_then(|classes| classes.object_proxies)
        .is_some_and(|proxies| {
            proxies
                .checked_factories()
                .any(|(_, request, view, nullable, _)| {
                    method.owner.as_deref() == Some(request.class_name.as_str())
                        && method.name == request.method_name
                        && method.taken_result == factory_value_type(view, nullable)
                        && types.of(value) == Some(&method.taken_result)
                })
        })
}

struct Arguments<'a, 's> {
    records: &'a [RecordBinding],
    enums: &'a [EnumBinding],
    types: &'s Types,
    scope: &'s Scope<'a>,
    owned_text: bool,
}

impl<'a, 's> Arguments<'a, 's> {
    fn new(
        records: &'a [RecordBinding],
        enums: &'a [EnumBinding],
        types: &'s Types,
        scope: &'s Scope<'a>,
        owned_text: bool,
    ) -> Self {
        Self {
            records,
            enums,
            types,
            scope,
            owned_text,
        }
    }

    fn checked_values(
        &self,
        args: &[Arg],
        parameters: &[FieldBinding],
        taken: &[Type],
    ) -> Result<Vec<String>> {
        if args.len() != parameters.len() || args.len() != taken.len() {
            return Err("verified Rust import argument count mismatch".into());
        }
        args
            .iter()
            .zip(parameters)
            .zip(taken)
            .map(|((arg, field), wanted)| {
                let actual = self.types.of(&arg.value);
                let optional_value = match (&field.layout, wanted) {
                    (RustLayout::Optional { of }, Type::Nullable(item)) => {
                        (actual == Some(item.as_ref()) || actual == Some(&Type::Null))
                            && (matches!(of.as_ref(), RustLayout::Scalar { scalar }
                                if scalar_type(*scalar).as_ref() == Some(item.as_ref())
                                && (emit::local_scalar(item).is_ok() || item.as_ref() == &Type::String))
                                || field.collection_request().is_some_and(|(_, _, _, optional)| optional))
                    }
                    _ => false,
                };
                // Tuple element labels are source-only. The checked tuple
                // expression is lowered item by item against the exact wire
                // layouts below, including nullable promotions and widths.
                let tuple_expression = matches!(
                    (&field.layout, wanted, actual, &arg.value.kind),
                    (RustLayout::Tuple { items }, Type::Tuple(expected, _),
                        Some(Type::Tuple(given, _)), ExprKind::Tuple { items: values, .. })
                        if items.len() == expected.len() && items.len() == given.len()
                            && items.len() == values.len()
                );
                if actual != Some(wanted) && !optional_value && !tuple_expression {
                    return Err("verified Rust import argument type mismatch".into());
                }
                self.request_value(arg, field)
            })
            .collect::<Result<Vec<_>>>()
    }

    fn request_value(&self, arg: &Arg, field: &FieldBinding) -> Result<String> {
        if let Some((collection, element, shape, optional)) = field.collection_request() {
            if arg.name.is_some()
                || !matches!(arg.pass, None | Some(Pass::In | Pass::Move))
                || self.types.conversion(&arg.value).is_some()
                || self.types.recast(&arg.value).is_some()
            {
                return Err("verified collection import requires an exact readonly argument or explicit owned move".into());
            }
            if optional {
                if matches!(arg.value.kind, ExprKind::Null) {
                    return Ok("None".into());
                }
                if arg.pass != Some(Pass::Move)
                    && let Some(projected) = projection::borrow_optional_collection(
                        &arg.value, collection, element, shape, self.types, self.scope,
                    )
                {
                    return projected;
                }
            }
            if self.owned_text && arg.pass != Some(Pass::Move) {
                return Err("owned payload collection requires an explicit move".into());
            }
            let storage =
                self.collection_value(&arg.value, collection, element, shape, arg.pass)?;
            let storage = if self.owned_text {
                format!("({storage}).into_owned()")
            } else {
                storage
            };
            return Ok(if optional {
                format!("Some({storage})")
            } else {
                storage
            });
        }
        self.value(arg, &field.layout)
    }

    fn collection_value(
        &self,
        value: &Expr,
        collection: CollectionLayout,
        element: &RustLayout,
        shape: &ShapeNode,
        pass: Option<Pass>,
    ) -> Result<String> {
        if pass != Some(Pass::Move)
            && let Some(projected) = projection::borrow_collection(
                value, collection, element, shape, self.types, self.scope,
            )
        {
            return projected;
        }
        if collection == CollectionLayout::Map {
            let Some((key, expected)) = self
                .types
                .of(value)
                .and_then(|ty| self.scope.collections.dictionary(ty))
            else {
                return Err("verified map request requires an exact concrete Dictionary".into());
            };
            if key != &Type::String
                || authored_list_element(element, expected, self.scope).is_none()
            {
                return Err(
                    "verified dictionary requires its exact string key and value layout".into(),
                );
            }
            let storage = emit::dictionary::layout(key, expected, self.scope)?;
            let place = emit::dictionary::place(value, self.types, self.scope)?;
            if pass == Some(Pass::Move) {
                if !matches!(value.kind, ExprKind::Ident(_))
                    || !self.types.is_local(value)
                    || self.scope.borrowed_parameter(value, self.types)
                {
                    return Err("verified dictionary move requires an exact owned local".into());
                }
                return Ok(format!("::std::borrow::Cow::<{storage}>::Owned({place})"));
            }
            return Ok(format!(
                "::std::borrow::Cow::<{storage}>::Borrowed(::std::borrow::Borrow::borrow(&({place})))"
            ));
        }
        // A concrete authored List may lend its exact scalar or owned tuple
        // storage. Wire tuples are positional; element names are source-only.
        let Some((yog_script_analyze::CollectionKind::List, expected)) = self
            .types
            .of(value)
            .and_then(|ty| self.scope.collections.checked(ty))
        else {
            return Err("verified list request requires an exact concrete List".into());
        };
        let storage = authored_list_element(element, expected, self.scope)
            .ok_or("verified list request needs a checked native element layout")?;
        if pass == Some(Pass::Move) {
            if !matches!(value.kind, ExprKind::Ident(_))
                || !self.types.is_local(value)
                || self.scope.borrowed_parameter(value, self.types)
            {
                return Err("verified list move requires an exact owned local".into());
            }
            let owned = emit::expression(value, self.types, self.scope)?;
            return Ok(format!("::std::borrow::Cow::<[{storage}]>::Owned({owned})"));
        }
        let slice = emit::contiguous_slice(value, expected, self.types, self.scope)?;
        Ok(format!("::std::borrow::Cow::Borrowed({slice})"))
    }

    fn value(&self, arg: &Arg, layout: &RustLayout) -> Result<String> {
        if arg.name.is_none()
            && arg.pass == Some(Pass::Move)
            && let RustLayout::TaggedEnum { name, .. } = layout
            && matches!(arg.value.kind, ExprKind::Ident(_))
            && self.types.is_local(&arg.value)
            && !self.scope.borrowed_parameter(&arg.value, self.types)
        {
            let enumeration = self
                .enums
                .iter()
                .find(|e| &e.wire_name == name)
                .ok_or("missing verified request enum")?;
            if !matches!(self.types.of(&arg.value), Some(Type::Own(actual,args))
                if actual == &enumeration.name && args.is_empty())
                || self.types.conversion(&arg.value).is_some()
                || self.types.recast(&arg.value).is_some()
            {
                return Err("verified enum move requires its exact checked type".into());
            }
            if !self
                .types
                .local_binding(&arg.value)
                .is_some_and(|id| self.scope.owned_verified_enum_locals.contains(&id))
            {
                return Err("cannot move a borrowed tagged enum reply".into());
            }
            let ExprKind::Ident(local) = &arg.value.kind else {
                unreachable!()
            };
            return emit::ident("v", local);
        }
        if arg.name.is_some() || arg.pass.is_some() {
            return Err("verified Rust import requires exact positional arguments".into());
        }
        self.value_expr(&arg.value, layout)
    }

    fn value_expr(&self, value: &Expr, layout: &RustLayout) -> Result<String> {
        if self.types.conversion(value).is_some() || self.types.recast(value).is_some() {
            return Err("verified Rust import requires exact argument types".into());
        }
        match layout {
            RustLayout::Scalar { scalar } => {
                let expected =
                    scalar_type(*scalar).ok_or("unsupported verified Rust argument scalar")?;
                if self.types.of(value) != Some(&expected) {
                    return Err("verified Rust scalar width mismatch".into());
                }
                let value = emit::expression(value, self.types, self.scope)?;
                Ok(if expected == Type::String && self.owned_text {
                    format!("({value}).to_owned()")
                } else if expected == Type::String {
                    format!("::std::borrow::Cow::Borrowed({value})")
                } else {
                    value
                })
            }
            RustLayout::UnitEnum { name, .. } | RustLayout::TaggedEnum { name, .. } => {
                let enumeration = self
                    .enums
                    .iter()
                    .find(|e| &e.wire_name == name)
                    .ok_or("missing verified request enum")?;
                if !matches!(self.types.of(value), Some(Type::Own(name,args)) if name == &enumeration.name && args.is_empty())
                {
                    return Err("verified enum argument type mismatch".into());
                }
                if enumeration.tag.is_some() {
                    return enum_literal(value, self.types, self.scope).unwrap_or_else(|| {
                        Err("owned tagged enum requires construction or an explicit move".into())
                    });
                }
                emit::expression(value, self.types, self.scope)
            }
            RustLayout::Optional { of } => {
                let RustLayout::Scalar { scalar } = of.as_ref() else {
                    if matches!(value.kind, ExprKind::Null) && owned_value_layout(of) {
                        return Ok("None".into());
                    }
                    if owned_value_layout(of) {
                        return self
                            .value_expr(value, of)
                            .map(|value| format!("Some({value})"));
                    }
                    return Err(
                        "verified optional request needs a checked native value layout".into(),
                    );
                };
                let expected =
                    scalar_type(*scalar).ok_or("unsupported verified optional argument scalar")?;
                if expected == Type::String {
                    let text = emit::nullable::request_text(value, self.types, self.scope)?;
                    return Ok(if self.owned_text {
                        format!("({text}).map(::std::borrow::Cow::into_owned)")
                    } else {
                        text
                    });
                }
                let layout = emit::local_scalar(&expected)?;
                emit::nullable::scalar_value(value, layout, self.types, self.scope)
            }
            RustLayout::Tuple { items } => {
                let ExprKind::Tuple { items: values, .. } = &value.kind else {
                    return Err("verified tuple request requires an exact tuple expression".into());
                };
                if values.len() != items.len()
                    || !matches!(self.types.of(value), Some(Type::Tuple(checked, _)) if checked.len() == items.len())
                {
                    return Err("verified tuple arity mismatch".into());
                }
                let parts = values
                    .iter()
                    .zip(items)
                    .map(|(value, item)| self.value_expr(value, &item.layout))
                    .collect::<Result<Vec<_>>>()?;
                Ok(format!("({})", parts.join(", ")))
            }
            RustLayout::Record { name, .. } => {
                let record = self
                    .records
                    .iter()
                    .find(|r| &r.wire_name == name)
                    .ok_or("missing verified request record")?;
                if let Some(place) =
                    projection::borrow_record(value, record, self.types, self.scope)
                {
                    if self.owned_text {
                        return Err("owned imported record requires fresh nested values".into());
                    }
                    return self.borrow_record(record, &place?);
                }
                self.construct(record, value)
            }
            _ => Err(
                "verified native request currently requires exact scalars or constructed records"
                    .into(),
            ),
        }
    }
    fn construct(&self, record: &RecordBinding, value: &Expr) -> Result<String> {
        let ExprKind::New {
            ty: Some(declared),
            args: Some(args),
            init,
            items,
        } = &value.kind
        else {
            return Err(
                "verified request record requires direct construction or immutable checked local"
                    .into(),
            );
        };
        if !matches!(&declared.kind, TypeKind::Path {path,args} if path.len()==1 && args.is_empty() && path[0].text==record.name)
            || !matches!(self.types.of(value), Some(Type::Own(name, generic)) if name==&record.name && generic.is_empty())
            || !init.is_empty()
            || !items.is_empty()
            || self.types.conversion(value).is_some()
            || self.types.recast(value).is_some()
            || self.types.constructor_rest(value).is_some()
            || args.len() != record.fields.len()
        {
            return Err("verified request record layout mismatch".into());
        }
        let fields = args
            .iter()
            .zip(&record.fields)
            .map(|(arg, field)| self.request_value(arg, field))
            .collect::<Result<Vec<_>>>()?;
        Ok(record_literal(record, fields))
    }

    fn borrow_record(&self, record: &RecordBinding, owner: &str) -> Result<String> {
        let fields = record
            .fields
            .iter()
            .enumerate()
            .map(|(i, field)| {
                let place = format!("({owner}).part_{i}");
                if let Some((_, _, _, optional)) = field.collection_request() {
                    return Ok(if optional {
                        format!("({place}).as_ref().map(|list| ::std::borrow::Cow::Borrowed(list.as_ref()))")
                    } else {
                        format!("::std::borrow::Cow::Borrowed(({place}).as_ref())")
                    });
                }
                self.borrow_field(&field.layout, &place)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(record_literal(record, fields))
    }

    fn borrow_field(&self, layout: &RustLayout, place: &str) -> Result<String> {
        match layout {
            RustLayout::Scalar { scalar } => {
                let expected = scalar_type(*scalar).ok_or("unsupported verified record scalar")?;
                Ok(if expected == Type::String {
                    format!("::std::borrow::Cow::Borrowed(({place}).as_ref())")
                } else {
                    place.to_owned()
                })
            }
            RustLayout::UnitEnum { .. } => Ok(place.to_owned()),
            RustLayout::Record { name, .. } => {
                let record = self
                    .records
                    .iter()
                    .find(|r| &r.wire_name == name)
                    .ok_or("missing verified nested record")?;
                self.borrow_record(record, place)
            }
            _ => Err(
                "verified constructed record currently requires scalar or nested record fields"
                    .into(),
            ),
        }
    }
}

fn record_literal(record: &RecordBinding, values: Vec<String>) -> String {
    let fields = values
        .into_iter()
        .enumerate()
        .map(|(i, value)| format!("part_{i}: {value}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "yog_verified_records::{} {{ {fields} }}",
        super::import_plan::shared_record_name(record)
    )
}

/// Construct an exact dependency record once. Its immutable lexical owner
/// can be reborrowed into later calls, without copying owned string data.
pub(super) fn constructed_local(
    declared: Option<&yog_script_analyze::ast::Type>,
    value: &Expr,
    mutable: bool,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let Type::Own(name, args) = types.of(value)? else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let classes = scope.classes?;
    let (index, carrier, record) = find_record(name, &classes.carriers)?;
    Some((|| {
        if mutable || (scope.stateless_mod.is_none() &&
            !scope.owner.is_some_and(|owner| classes.sealed.contains(owner))) ||
            declared.is_some_and(|declared| !matches!(&declared.kind,
                TypeKind::Path {path,args} if path.len()==1 && args.is_empty() && path[0].text==record.name))
        {
            return Err("verified constructed record requires an immutable exact authored local".into());
        }
        let generator = Arguments::new(carrier.records, carrier.enums, types, scope, false);
        let code = generator.construct(record, value)?;
        scope.require_sdk_dependency()?;
        classes
            .used_verified_records
            .borrow_mut()
            .insert((index, record.name.clone()));
        Ok(code)
    })())
}

fn authored_list_element(layout: &RustLayout, item: &Type, scope: &Scope<'_>) -> Option<String> {
    match (layout, item) {
        (RustLayout::Scalar { scalar }, item) if scalar_type(*scalar).as_ref() == Some(item) => {
            if item == &Type::String {
                Some("::std::string::String".into())
            } else {
                emit::local_scalar(item).ok().map(str::to_owned)
            }
        }
        (RustLayout::Tuple { items }, Type::Tuple(types, _))
            if items.len() == types.len() && (2..=4).contains(&items.len()) =>
        {
            let fields = items
                .iter()
                .zip(types)
                .map(|(item, ty)| authored_list_element(&item.layout, ty, scope))
                .collect::<Option<Vec<_>>>()?;
            Some(format!("({})", fields.join(", ")))
        }
        (
            RustLayout::Record { name, .. }
            | RustLayout::UnitEnum { name, .. }
            | RustLayout::TaggedEnum { name, .. },
            Type::Own(source, args),
        ) if args.is_empty() => {
            let (_, carrier, binding) = owned_list_binding(source, scope)?;
            if binding.wire_identity() != name
                || !matches!(
                    (layout, binding),
                    (RustLayout::Record { .. }, OwnedItem::Record(_))
                        | (
                            RustLayout::UnitEnum { .. },
                            OwnedItem::Enum(EnumBinding { tag: None, .. })
                        )
                        | (
                            RustLayout::TaggedEnum { .. },
                            OwnedItem::Enum(EnumBinding { tag: Some(_), .. })
                        )
                )
            {
                return None;
            }
            binding.rust_type(carrier).ok()
        }
        _ => None,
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
    if let Some(name) = root_compound(item, scope) {
        return Some((|| {
            if mutable
                || !types
                    .method(value)
                    .is_some_and(|m| m.name == yog_script_ids::members::UNWRAP)
            {
                return Err(
                    "verified Rust compound local requires immutable Result.Unwrap()".into(),
                );
            }
            if let Some(declared) = declared {
                let TypeKind::Nullable(inner) = &declared.kind else {
                    return Err("verified Rust compound local requires exact nullable type".into());
                };
                if written_root_compound(inner, scope) != Some(name) {
                    return Err("verified Rust compound local type mismatch".into());
                }
            }
            super::rust_import::result::method(value, types, scope).ok_or_else(|| {
                "verified Rust compound local requires its checked Result".to_owned()
            })?
        })());
    }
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

/// Borrow a non-null root compound from a checked Result local. Only this
/// lexical view is emitted; generic native collection storage remains separate.
/// A fresh enum literal or a direct Result.Unwrap owns its payload. An
/// immutable Result already stored in a local instead lends its payload.
pub(super) fn owns_enum_expression(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    if !matches!(types.of(value), Some(Type::Own(name,args)) if args.is_empty()
        && enumeration(name,scope).is_some_and(|e| e.tag.is_some()))
    {
        return false;
    }
    if enum_literal(value, types, scope).is_some() {
        return true;
    }
    let ExprKind::Call { callee, .. } = &value.kind else {
        return false;
    };
    let ExprKind::Member {
        expr, safe: false, ..
    } = &callee.kind
    else {
        return false;
    };
    types
        .method(value)
        .is_some_and(|m| m.name == yog_script_ids::members::UNWRAP)
        && super::rust_import::result::direct(expr, types, scope)
}

pub(super) fn compound_local(
    declared: Option<&yog_script_analyze::ast::Type>,
    value: &Expr,
    mutable: bool,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let checked = types.of(value)?;
    if let Type::Own(name, args) = checked
        && args.is_empty()
        && enumeration(name, scope).is_some()
        && !types
            .method(value)
            .is_some_and(|m| m.name == yog_script_ids::members::UNWRAP)
    {
        return Some((|| {
            if mutable || declared.is_some_and(|declared| !matches!(&declared.kind,
                TypeKind::Path { path, args } if path.len()==1 && args.is_empty() && path[0].text==*name))
                || types.conversion(value).is_some() || types.recast(value).is_some()
            {
                return Err("verified enum local requires its exact immutable type".into());
            }
            emit::expression(value, types, scope)
        })());
    }
    let name = root_compound(checked, scope)?;
    if !types
        .method(value)
        .is_some_and(|m| m.name == yog_script_ids::members::UNWRAP)
    {
        return None;
    }
    Some((|| {
        if mutable || declared.is_some_and(|ty| written_root_compound(ty, scope) != Some(name)) {
            return Err("verified Rust compound local requires immutable exact type".into());
        }
        super::rust_import::result::method(value, types, scope)
            .ok_or_else(|| "verified Rust compound local requires its checked Result".to_owned())?
    })())
}

pub(super) use projection::{read, root_compound, written_root_compound};
mod projection;
