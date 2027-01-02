mod array;
mod binary_plan;
mod body;
mod borrowed;
pub(in crate::native) mod callbacks;
mod collection_scalar;
pub(super) mod collections;
pub(super) mod dictionary;
mod exchange;
mod game_log;
mod linq;
pub(super) mod nullable;
mod owned;
mod registry;
mod sdk_data;
mod sdk_record;
mod sdk_service;
pub(super) mod sdk_value;
pub(in crate::native) mod slots;
pub(in crate::native) mod text;
pub(super) mod vector;
pub(super) use binary_plan::checked_binary;
pub(super) use body::Body;
pub(super) use collection_scalar::{float_equality, key_expression};
pub(super) use collections::contiguous_slice;
pub(super) use owned::new_value_with;

use std::collections::{BTreeMap, BTreeSet};

use yog_script_analyze::{
    Type, Types,
    ast::{self, BinOp, Expr, ExprKind, Pass, TypeKind, UnOp},
};
use yog_script_ids::members::{SATURATING_ADD, SATURATING_MULTIPLY, SATURATING_SUBTRACT};

use super::{PublicClassMembers, PublicConstants, Result, numeric_type};

pub(super) fn ident(prefix: &str, name: &str) -> Result<String> {
    if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return Err(format!("unsupported native identifier: {name}"));
    }
    Ok(format!("{prefix}_{name}"))
}

/// Local native scalar storage is independent of the existing provider wire ABI.
pub(super) fn local_only_type(ty: &ast::Type) -> Option<&'static str> {
    let TypeKind::Path { path, args } = &ty.kind else {
        return None;
    };
    if path.len() != 1 || !args.is_empty() {
        return None;
    }
    match path[0].text.as_str() {
        "i8" => Some("i8"),
        "i16" => Some("i16"),
        "u16" => Some("u16"),
        "u8" => Some("u8"),
        "u32" => Some("u32"),
        "u64" => Some("u64"),
        "f32" => Some("f32"),
        _ => None,
    }
}

/// A nullable scalar is an owned Rust Option at a checked method boundary.
pub(super) fn optional_scalar_type(ty: &ast::Type) -> Option<String> {
    let TypeKind::Nullable(item) = &ty.kind else {
        return None;
    };
    let inner = local_only_type(item).map(str::to_owned).or_else(|| {
        super::Scalar::parse(item)
            .ok()
            .map(|scalar| scalar.to_string())
    })?;
    Some(format!("Option<{inner}>"))
}

/// Bind an ordinary immutable nullable scalar parameter to its checked lexical
/// Option. Mutable lexical bindings and borrowed parameters remain outside this subset.
pub(super) fn optional_scalar_parameter(
    param: &ast::Param,
    scope: &mut Scope<'_>,
) -> Option<String> {
    let layout = optional_scalar_type(&param.ty)?;
    let TypeKind::Nullable(item) = &param.ty.kind else {
        return None;
    };
    let TypeKind::Path { path, args } = &item.kind else {
        return None;
    };
    if path.len() != 1 || !args.is_empty() || param.pass.is_some() {
        return None;
    }
    let item = yog_script_analyze::builtin_type(&path[0].text)?;
    scope.nullable_values.insert(
        param.name.text.clone(),
        (Types::binding_id(&param.name), item),
    );
    Some(layout)
}

pub(super) fn decl_type(ty: &ast::Type) -> Result<String> {
    if let Some(scalar) = local_only_type(ty) {
        return Ok(scalar.into());
    }
    if let TypeKind::Array { item, rank: 1 } = &ty.kind
        && let Some(scalar) = local_only_type(item)
    {
        return Ok(format!("Vec<{scalar}>"));
    }
    match super::WireType::parse(ty)? {
        super::WireType::OptionalScalar(_) => {
            Err("native nullable scalar storage requires a checked binding".into())
        }
        layout => Ok(layout.to_string()),
    }
}

pub(super) fn local_scalar(ty: &Type) -> Result<&'static str> {
    match ty {
        Type::I8 => Ok("i8"),
        Type::I16 => Ok("i16"),
        Type::U16 => Ok("u16"),
        Type::U8 => Ok("u8"),
        Type::U32 => Ok("u32"),
        Type::U64 => Ok("u64"),
        Type::F32 => Ok("f32"),
        _ => numeric_type(ty),
    }
}

/// A literal constant uses the same checked scalar or immutable text layout
/// in any native type. No runtime expressions or coercions are accepted.
pub(super) fn scalar_constant(
    field: &ast::Field,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<(&'static str, String)> {
    let value = field
        .value
        .as_ref()
        .ok_or("native constant requires a value")?;
    let ty = types
        .of(value)
        .ok_or("native constant requires a checked type")?;
    if ty == &Type::String
        && text::written_string(&field.ty)
        && matches!(value.kind, ExprKind::Str(_))
        && types.conversion(value).is_none()
        && types.recast(value).is_none()
    {
        return Ok((
            "&'static str",
            text::read(value, types, scope).ok_or("native text constant requires a literal")??,
        ));
    }
    let layout = local_scalar(ty)?;
    if decl_type(&field.ty)? != layout
        || !scalar_literal_shape(value)
        || types.operator(value).is_some()
        || types.conversion(value).is_some()
        || types.recast(value).is_some()
    {
        return Err("native constants require an exact scalar literal".into());
    }
    Ok((layout, expression(value, types, scope)?))
}

/// A declaration-only constant shares the literal emitter of authored code.
pub(super) fn declaration_literal(field: &ast::Field, types: &Types) -> Option<(Type, String)> {
    let value = field.value.as_ref()?;
    let ty = types.of(value)?.clone();
    let scope = Scope::default();
    let code = scalar_constant(field, types, &scope).ok()?.1;
    Some((ty, code))
}

fn scalar_literal_shape(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Unit { .. } => true,
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } => matches!(
            expr.kind,
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Unit { .. }
        ),
        _ => false,
    }
}

fn trait_layout(owner: &str, arguments: &[String], call: bool) -> String {
    if arguments.is_empty() {
        format!("Ys{owner}")
    } else {
        format!(
            "Ys{owner}{}<{}>",
            if call { "::" } else { "" },
            arguments.join(", ")
        )
    }
}

fn ty<'a>(types: &'a Types, expr: &Expr) -> Result<&'a Type> {
    types
        .of(expr)
        .ok_or_else(|| "native expression has no checked type".into())
}

pub(super) fn checked_type(ty: &Type) -> Result<String> {
    if let Some(layout) = sdk_value::layout(ty) {
        return Ok(layout.into());
    }
    match ty {
        Type::Array(item, 1) => Ok(format!("Vec<{}>", local_scalar(item)?)),
        _ => Ok(local_scalar(ty)?.into()),
    }
}

#[derive(Clone, Default)]
pub(super) struct Scope<'a> {
    pub(super) host_services: Option<&'a std::cell::Cell<bool>>,
    pub(super) sdk_dependency: Option<&'a std::cell::Cell<bool>>,
    pub(super) borrowed_text: BTreeSet<usize>,
    pub(super) owned_text: BTreeSet<usize>,
    pub(super) vector_locals: BTreeSet<usize>,
    pub(super) mutable_vector_locals: BTreeSet<usize>,
    /// Whole SDK Copy values can be replaced only in explicitly mutable locals.
    pub(super) mutable_sdk_value_locals: BTreeSet<usize>,
    pub(super) numerical_types: Option<&'a Types>,
    pub(super) import_result_locals: BTreeSet<usize>,
    /// Owned object references keep one SDK instance across lexical aliases.
    // The local binding identifies the owner; the flag records mutable access.
    pub(super) owned_object_locals: BTreeMap<usize, bool>,
    /// Authored concrete bindings promoted to the shared instance cell.
    pub(super) promoted_classes: BTreeMap<usize, bool>,
    /// Immutable constructed imported records, keyed by checked local binding.
    pub(super) verified_record_locals: BTreeSet<usize>,
    pub(super) verified_compound_locals: BTreeSet<usize>,
    /// SDK entity, player and world subjects retain their own immutable text.
    pub(super) sdk_data_locals: BTreeSet<usize>,
    pub(super) sdk_handle_locals: BTreeSet<usize>,
    /// Decoded SDK collections retain exactly one lexical vector owner.
    pub(super) sdk_list_locals: BTreeSet<usize>,
    /// Borrowed record elements are views into that SDK vector.
    pub(super) sdk_record_loans: BTreeSet<usize>,
    /// A tagged enum constructed locally or unwrapped from a fresh owned reply.
    pub(super) owned_verified_enum_locals: BTreeSet<usize>,
    /// Exact immutable locals that own decoded nullable SDK text, not aliases.
    pub(super) owned_nullable_text: BTreeSet<usize>,
    pub(super) native_event_parameter: Option<(usize, &'a yog_script_analyze::yog::NativeEvent)>,
    pub(super) callbacks: BTreeMap<usize, callbacks::Callback>,
    pub collections: yog_script_analyze::CollectionKinds,
    pub owner: Option<&'a str>,
    pub(super) stateless_mod: Option<&'a str>,
    /// A class instance receiver is in scope (not a static method).
    pub instance_receiver: bool,
    pub readonly_receiver: bool,
    pub own_indexer: bool,
    pub host_di_scope: Option<&'a str>,
    pub host_scope_binding: Option<usize>,
    pub host_registry: Option<(usize, &'a str)>,
    pub host_di_shared_parameters: BTreeSet<&'a str>,
    pub host_di_shared_fields: BTreeSet<&'a str>,
    pub host_di_owned_parameters: BTreeSet<&'a str>,
    pub host_di_factory_inputs: BTreeMap<usize, Type>,
    pub host_di_owned_locals: BTreeSet<&'a str>,
    pub host_di_optional_locals: BTreeSet<String>,
    pub(super) nullable_values: BTreeMap<String, (usize, Type)>,
    pub constants: BTreeSet<&'a str>,
    pub fields: BTreeSet<&'a str>,
    pub readonly_fields: BTreeSet<&'a str>,
    pub(super) optional_scalar_fields: BTreeMap<&'a str, String>,
    pub static_methods: BTreeSet<&'a str>,
    pub async_static_methods: BTreeSet<&'a str>,
    pub instance_methods: BTreeSet<&'a str>,
    pub type_parameters: BTreeSet<&'a str>,
    pub readonly_instance_methods: BTreeSet<&'a str>,
    pub properties: BTreeSet<&'a str>,
    pub borrowed_parameters: BTreeSet<usize>,
    pub(super) borrowed_values: BTreeSet<usize>,
    /// Exclusive loans of inline Copy value storage, including nested fields.
    pub(super) mutable_value_borrows: BTreeSet<usize>,
    pub mutable_borrowed_parameters: BTreeSet<usize>,
    // Checker binding IDs are unique in a method, even after a nested
    // scope ends; stale names cannot grant a borrow to a shadowing local.
    pub(super) borrowed_rows: BTreeSet<usize>,
    pub public_constants: Option<&'a PublicConstants<'a>>,
    pub classes: Option<&'a PublicClassMembers<'a>>,
    pub record_parameters: Option<BTreeSet<&'a str>>,
    pub record_types: BTreeSet<&'a str>,
    pub(super) struct_fields: BTreeMap<&'a str, BTreeSet<&'a str>>,
    pub(super) struct_readonly_fields: BTreeMap<&'a str, BTreeSet<&'a str>>,
    pub(super) readonly_structs: BTreeSet<&'a str>,
    pub(super) mutable_struct_locals: BTreeSet<usize>,
    pub record_hashable: BTreeSet<&'a str>,
    pub record_equatable: BTreeSet<&'a str>,
    pub value_constructor_layouts: BTreeMap<&'a str, Vec<String>>,
    pub(super) wire_record_shapes: BTreeMap<&'a str, &'a [ast::Param]>,
    pub value_constructor_shapes: BTreeMap<&'a str, &'a [ast::Param]>,
    pub record_getters: BTreeMap<&'a str, BTreeSet<&'a str>>,
    pub value_methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
    pub mutating_value_methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
    pub value_static_methods: BTreeMap<&'a str, BTreeSet<&'a str>>,
}

impl Scope<'_> {
    /// Pure SDK values link the facade but do not grant host service access.
    pub(super) fn require_sdk_dependency(&self) -> Result<()> {
        self.sdk_dependency
            .ok_or("native SDK value requires a project dependency context")?
            .set(true);
        Ok(())
    }

    /// A positional value record emitted in this native project, not a class.
    pub(super) fn record_name<'t>(&self, ty: &'t Type) -> Option<&'t str> {
        let Type::Own(name, args) = ty else {
            return None;
        };
        (args.is_empty() && self.record_types.contains(name.as_str())).then_some(name.as_str())
    }

    pub(super) fn decl_type(&self, ty: &ast::Type) -> Result<String> {
        if let TypeKind::Path { path, args } = &ty.kind
            && let [name] = path.as_slice()
            && args.is_empty()
            && self.type_parameters.contains(name.text.as_str())
        {
            return Ok(format!("Yg{}", name.text));
        }
        if let Some((kind, item)) = self.collections.written(ty) {
            if let Some(class) = self.sealed_class_decl(item) {
                if kind != yog_script_analyze::CollectionKind::List {
                    return Err(
                        "native owned class collections require concrete List storage".into(),
                    );
                }
                return Ok(format!("Vec<Ys{class}>"));
            }
            if let Some(record) = super::verified_import::written_owned_list_item(item, self) {
                if kind != yog_script_analyze::CollectionKind::List {
                    return Err(
                        "native imported record collections require concrete List storage".into(),
                    );
                }
                return Ok(format!("Vec<{record}>"));
            }
            if let Some(tuple) = collections::written_owned_value_layout(item) {
                if kind != yog_script_analyze::CollectionKind::List {
                    return Err(
                        "native owned value collections require concrete List storage".into(),
                    );
                }
                return Ok(format!("Vec<{tuple}>"));
            }
            let item = self.collection_declaration(item)?;
            if (item == "u8" && kind != yog_script_analyze::CollectionKind::List)
                || item.starts_with("Vec<")
            {
                return Err(
                    "native collection views require scalar or generated value-record elements"
                        .into(),
                );
            }
            return Ok(format!("Vec<{item}>"));
        }
        match &ty.kind {
            TypeKind::Path { path, args }
                if path.len() == 1
                    && args.is_empty()
                    && (self.record_types.contains(path[0].text.as_str())
                        || self.struct_fields.contains_key(path[0].text.as_str())) =>
            {
                Ok(format!("Ys{}", path[0].text))
            }
            TypeKind::Array { item, rank: 1 } => {
                let item = self.collection_declaration(item)?;
                if item.starts_with("Vec<") {
                    return Err("nested native arrays are not supported".into());
                }
                Ok(format!("Vec<{item}>"))
            }
            _ => decl_type(ty),
        }
    }

    /// Authored optional values are local Copy storage, not a wire ABI.
    pub(super) fn optional_copy_type(&self, ty: &ast::Type) -> Option<String> {
        let TypeKind::Nullable(item) = &ty.kind else {
            return None;
        };
        self.copy_value_declaration(item)
            .ok()
            .map(|layout| format!("Option<{layout}>"))
    }

    pub(super) fn optional_value_parameter(&mut self, param: &ast::Param) -> Option<String> {
        if text::written_optional_string(&param.ty)
            && param.pass.is_none()
            && !param.extension
            && !param.params
            && param.lifetime.is_none()
            && param.default.is_none()
        {
            self.nullable_values.insert(
                param.name.text.clone(),
                (Types::binding_id(&param.name), Type::String),
            );
            return Some("Option<&str>".into());
        }
        if let Some(layout) = optional_scalar_parameter(param, self) {
            return Some(layout);
        }
        let TypeKind::Nullable(item) = &param.ty.kind else {
            return None;
        };
        if param.pass.is_some() {
            return None;
        }
        let layout = self.optional_copy_type(&param.ty)?;
        let name = if let Some(types) = self.numerical_types
            && vector::declared(item, types).is_some()
        {
            types.written_native(item)?.to_owned()
        } else {
            let TypeKind::Path { path, args } = &item.kind else {
                return None;
            };
            let [name] = path.as_slice() else { return None };
            if !args.is_empty() {
                return None;
            }
            name.text.clone()
        };
        self.nullable_values.insert(
            param.name.text.clone(),
            (Types::binding_id(&param.name), Type::Own(name, vec![])),
        );
        Some(layout)
    }

    /// Nested indexed containers enter native code through an immutable host
    /// borrow only. The caller owns every non-null Vec layer; reads neither
    /// move rows nor observe their identity. Dynamic nested interfaces and
    /// the owned/nullable/service-wire ABI retain their existing restrictions.
    pub(super) fn borrowed_type(&self, ty: &ast::Type) -> Result<String> {
        self.borrowed_indexed_type(ty, true)
    }

    fn borrowed_indexed_type(&self, ty: &ast::Type, outer: bool) -> Result<String> {
        let Some((item, list)) = self.indexed_layer(ty) else {
            return self.decl_type(ty);
        };
        let item = if self.indexed_layer(item).is_some() {
            self.borrowed_indexed_type(item, false)?
        } else if outer && let Some(class) = self.sealed_class_decl(item) {
            // The caller owns every element; an immutable slice only lends
            // the original instance. It cannot create a new class owner.
            format!("Ys{class}")
        } else {
            let item = self.decl_type(item)?;
            // Only a concrete top-level List<u8> has the same flat byte
            // layout as an existing immutable array borrow. Recursion does
            // not widen nested list or readonly-interface contracts.
            let flat_byte_list = outer
                && matches!(
                    self.collections.written(ty),
                    Some((yog_script_analyze::CollectionKind::List, _))
                );
            if item.starts_with("Vec<") || list && item == "u8" && !flat_byte_list {
                return Err(
                    "native nested indexed storage requires scalar or generated value-record leaves"
                        .into(),
                );
            }
            item
        };
        Ok(format!("Vec<{item}>"))
    }

    /// The common readonly slice ABI for authored method parameters.
    pub(super) fn readonly_sequence_parameter(&self, param: &ast::Param) -> Option<Result<String>> {
        if param.pass != Some(Pass::In)
            || (self.indexed_layer(&param.ty).is_none()
                && self.collections.written(&param.ty).is_none())
        {
            return None;
        }
        Some((|| {
            if param.extension
                || param.params
                || param.lifetime.is_some()
                || param.default.is_some()
            {
                return Err("unsupported native borrowed parameter".into());
            }
            let array = self.borrowed_type(&param.ty)?;
            let element = array
                .strip_prefix("Vec<")
                .and_then(|v| v.strip_suffix('>'))
                .ok_or("native in parameters require an array or checked collection")?;
            Ok(format!("{}: &[{element}]", ident("v", &param.name.text)?))
        })())
    }

    fn indexed_layer<'t>(&self, ty: &'t ast::Type) -> Option<(&'t ast::Type, bool)> {
        if let TypeKind::Array { item, rank: 1 } = &ty.kind {
            return Some((item, false));
        }
        let (kind, item) = self.collections.written(ty)?;
        matches!(
            kind,
            yog_script_analyze::CollectionKind::List
                | yog_script_analyze::CollectionKind::ReadOnlyList
        )
        .then_some((item, true))
    }

    /// Owned lists and borrowed slices can hold proven inline Copy storage.
    /// A collection's equality policy is checked separately from its layout.
    /// Checked SDK values use the same by-value storage in arrays and collections.
    fn collection_declaration(&self, item: &ast::Type) -> Result<String> {
        if let Some(layout) = self
            .numerical_types
            .and_then(|types| vector::declared(item, types))
        {
            self.require_sdk_dependency()?;
            return Ok(layout.into());
        }
        self.decl_type(item)
    }

    pub(super) fn collection_item(&self, item: &Type) -> Result<String> {
        if let Some(layout) = self
            .numerical_types
            .and_then(|types| vector::layout(item, types))
        {
            self.require_sdk_dependency()?;
            return Ok(layout.into());
        }
        if let Some(value) = self.record_name(item).or_else(|| self.struct_name(item)) {
            Ok(format!("Ys{value}"))
        } else {
            Ok(local_scalar(item)?.into())
        }
    }

    /// Closed record equality and hashing are both generated from immutable
    /// members, not overridden by an authored hook (including nested members).
    fn proven_record(&self, item: &Type) -> bool {
        self.record_name(item)
            .is_some_and(|name| self.record_hashable.contains(name))
    }

    /// Dictionary keys require a stable equality/hash contract in addition
    /// to Copy storage. Values and nullable projections only need Copy.
    fn hash_key_layout(&self, item: &Type) -> Result<String> {
        if self.proven_record(item) {
            self.collection_item(item)
        } else {
            Ok(local_scalar(item)?.into())
        }
    }

    fn scalar_storage_declaration(&self, item: &ast::Type) -> Option<String> {
        if let Some(scalar) = local_only_type(item) {
            return Some(scalar.into());
        }
        if let ast::TypeKind::Path { path, args } = &item.kind
            && path.len() == 1
            && args.is_empty()
            && matches!(
                path[0].text.as_str(),
                "i32" | "i64" | "bool" | "f32" | "f64"
            )
        {
            return self.decl_type(item).ok();
        }
        None
    }

    fn hash_key_declaration(&self, item: &ast::Type) -> Result<String> {
        if let Some(scalar) = self.scalar_storage_declaration(item) {
            return Ok(scalar);
        }
        if let ast::TypeKind::Path { path, args } = &item.kind
            && path.len() == 1
            && args.is_empty()
            && self.record_hashable.contains(path[0].text.as_str())
        {
            return self.decl_type(item);
        }
        Err("native dictionary key requires an exact scalar or proven record declaration".into())
    }

    fn copy_value_declaration(&self, item: &ast::Type) -> Result<String> {
        if let Some(layout) = self
            .numerical_types
            .and_then(|types| vector::declared(item, types))
        {
            self.require_sdk_dependency()?;
            return Ok(layout.into());
        }
        if let Some(scalar) = self.scalar_storage_declaration(item) {
            return Ok(scalar);
        }
        if let ast::TypeKind::Path { path, args } = &item.kind
            && path.len() == 1
            && args.is_empty()
            && (self.record_types.contains(path[0].text.as_str())
                || self.struct_fields.contains_key(path[0].text.as_str()))
        {
            return self.decl_type(item);
        }
        Err("native copy value requires an exact scalar or proven value declaration".into())
    }

    pub(super) fn checked_type(&self, ty: &Type) -> Result<String> {
        if let Some(layout) = self
            .numerical_types
            .and_then(|types| vector::layout(ty, types))
        {
            return Ok(layout.into());
        }
        if let Some((kind, item)) = self.collections.checked(ty) {
            if let Some(class) = self.class_name(item) {
                if kind != yog_script_analyze::CollectionKind::List {
                    return Err(
                        "native owned class collections require concrete List storage".into(),
                    );
                }
                return Ok(format!("Vec<Ys{class}>"));
            }
            if let Some(record) = super::verified_import::owned_list_item(item, self) {
                if kind != yog_script_analyze::CollectionKind::List {
                    return Err(
                        "native imported record collections require concrete List storage".into(),
                    );
                }
                return Ok(format!("Vec<{record}>"));
            }
            if let Some(tuple) = collections::owned_value_layout(item) {
                if kind != yog_script_analyze::CollectionKind::List {
                    return Err(
                        "native owned value collections require concrete List storage".into(),
                    );
                }
                return Ok(format!("Vec<{tuple}>"));
            }
            if item == &Type::U8 && kind != yog_script_analyze::CollectionKind::List {
                return Err("native byte collection requires concrete List storage".into());
            }
            return Ok(format!("Vec<{}>", self.collection_item(item)?));
        }
        match ty {
            Type::Own(name, args)
                if args.is_empty()
                    && (self.record_types.contains(name.as_str())
                        || self.struct_fields.contains_key(name.as_str())) =>
            {
                Ok(format!("Ys{name}"))
            }
            Type::Array(item, 1)
                if self.record_name(item).is_some()
                    || self.struct_name(item).is_some()
                    || self
                        .numerical_types
                        .is_some_and(|types| vector::layout(item, types).is_some()) =>
            {
                Ok(format!("Vec<{}>", self.collection_item(item)?))
            }
            _ => checked_type(ty),
        }
    }
    /// One checked interface-loan signature shared by classes and stateless modules.
    pub(super) fn interface_parameter(
        &self,
        param: &ast::Param,
        types: &Types,
    ) -> Option<Result<String>> {
        let (qualified, args) = types.written_interface(&param.ty)?;
        let name = qualified.rsplit('.').next()?;
        let interface = if let Some(contract) = super::sdk_loan::contract(types, name) {
            if contract.identity() != qualified || !args.is_empty() {
                return Some(Err(
                    "native SDK loan does not match the canonical declaration".into(),
                ));
            }
            self.require_sdk_dependency()
                .map(|()| contract.carrier.to_owned())
        } else {
            let (checked, declaration) = self.classes?.interfaces.get(name)?;
            if super::interface_declaration_name(checked, declaration).as_deref() != Some(qualified)
            {
                return Some(Err(
                    "native interface parameter does not match the canonical authored declaration"
                        .into(),
                ));
            }
            self.interface_layout(name, args, false)
        };
        Some((|| {
            let interface = interface?;
            if param.extension
                || param.params
                || param.lifetime.is_some()
                || param.default.is_some()
            {
                return Err("unsupported native interface parameter".into());
            }
            let borrow = match param.pass {
                Some(Pass::In) => "&",
                Some(Pass::Ref) => "&mut ",
                _ => {
                    return Err(
                        "native interface parameter requires an explicit in or ref loan".into(),
                    );
                }
            };
            Ok(format!(
                "{}: {borrow}dyn {interface}",
                ident("v", &param.name.text)?
            ))
        })())
    }

    pub(super) fn owned_object(&self, expr: &Expr, types: &Types) -> bool {
        types
            .local_binding(expr)
            .is_some_and(|binding| self.owned_object_locals.contains_key(&binding))
    }

    /// Only a checked owned facade can lend an inherited readonly view.
    /// Both argument lowering and final call validation use this same rule.
    fn object_loan_matches(&self, arg: &ast::Arg, wanted: &Type, types: &Types) -> bool {
        self.promoted_loan_view(arg, types).is_some()
            || self.owned_object(&arg.value, types)
                && types.of(&arg.value).is_some_and(|actual| {
                    actual == wanted
                        || arg.pass == Some(Pass::In)
                            && self
                                .classes
                                .and_then(|classes| classes.object_proxies)
                                .is_some_and(|proxies| {
                                    proxies.permits_readonly_loan(actual, wanted)
                                })
                })
    }

    fn mutable_object(&self, expr: &Expr, types: &Types) -> bool {
        types
            .local_binding(expr)
            .is_some_and(|binding| self.owned_object_locals.get(&binding) == Some(&true))
    }

    /// One loan path for method receivers and explicit arguments. A
    /// checked non-null local lends its existing facade, never its Option
    /// or a cloned owner. The access mode remains part of the proof.
    fn object_loan(&self, expr: &Expr, types: &Types, mutable: bool) -> Result<String> {
        if !self.owned_object(expr, types)
            || mutable && !self.mutable_object(expr, types)
            || !matches!(types.of(expr), Some(Type::Own(..)))
            || types.conversion(expr).is_some()
            || types.recast(expr).is_some()
        {
            return Err(
                "native object loan requires a checked non-null owner and access mode".into(),
            );
        }
        if let Some((name, item)) = nullable::binding(expr, types, self) {
            if types.of(expr) != Some(item) {
                return Err("native object loan requires checked non-null narrowing".into());
            }
            let access = if mutable { "as_mut" } else { "as_ref" };
            return Ok(format!(
                r#"({}).{access}().expect("checked non-null object")"#,
                ident("v", name)?
            ));
        }
        let place = expression(expr, types, self)?;
        Ok(format!("{}{place}", if mutable { "&mut " } else { "&" }))
    }

    fn borrowed_interface<'a>(
        &self,
        expr: &Expr,
        types: &'a Types,
    ) -> Option<(&'a str, &'a [Type])> {
        if !self.borrowed_parameter(expr, types) {
            return None;
        }
        let Type::Own(name, args) = types.of(expr)? else {
            return None;
        };
        (self
            .classes
            .is_some_and(|classes| classes.interfaces.contains_key(name.as_str()))
            || super::sdk_loan::contract(types, name).is_some())
        .then_some((name.as_str(), args.as_slice()))
    }

    pub(super) fn interface_layout(
        &self,
        owner: &str,
        args: &[Type],
        call: bool,
    ) -> Result<String> {
        let declared = args
            .iter()
            .map(|arg| match arg {
                Type::Param(name) if self.type_parameters.contains(name.as_str()) => {
                    Ok(format!("Yg{name}"))
                }
                _ => self.checked_type(arg),
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(trait_layout(owner, &declared, call))
    }

    pub(super) fn sealed_class_decl<'a>(&self, ty: &'a ast::Type) -> Option<&'a str> {
        let TypeKind::Path { path, args } = &ty.kind else {
            return None;
        };
        let [name] = path.as_slice() else {
            return None;
        };
        (args.is_empty()
            && self
                .classes
                .is_some_and(|classes| classes.sealed.contains(name.text.as_str())))
        .then_some(name.text.as_str())
    }

    fn borrowed_class<'a>(&self, expr: &Expr, types: &'a Types) -> Option<&'a str> {
        if let Some(owner) = super::di::borrowed_class(expr, types, self) {
            return Some(owner);
        }
        if self.borrowed_class_element(expr, types).is_some() {
            return self.class_name(types.of(expr)?);
        }
        if !self.borrowed_parameter(expr, types) {
            return None;
        }
        let Type::Own(name, args) = types.of(expr)? else {
            return None;
        };
        (args.is_empty()
            && self
                .classes
                .is_some_and(|classes| classes.sealed.contains(name.as_str())))
        .then_some(name.as_str())
    }

    pub(in crate::native) fn borrowed_parameter(&self, expr: &Expr, types: &Types) -> bool {
        types.local_binding(expr).is_some_and(|binding| {
            self.borrowed_parameters.contains(&binding) || self.borrowed_rows.contains(&binding)
        })
    }

    /// Only a checked readonly list property on an existing sealed instance
    /// can lend storage. The class emitter proves the backing field and layout.
    pub(super) fn readonly_collection_property(&self, expr: &Expr, types: &Types) -> bool {
        if !matches!(
            types.of(expr).and_then(|ty| self.collections.checked(ty)),
            Some((yog_script_analyze::CollectionKind::ReadOnlyList, _))
        ) || types.conversion(expr).is_some()
            || types.recast(expr).is_some()
            || types.operator(expr).is_some()
        {
            return false;
        }
        match &expr.kind {
            ExprKind::Ident(name) if self.instance_receiver && !types.is_local(expr) => {
                self.properties.contains(name.as_str())
            }
            ExprKind::Member {
                expr: receiver,
                name,
                safe: false,
            } => {
                if matches!(receiver.kind, ExprKind::This) {
                    return self.instance_receiver && self.properties.contains(name.text.as_str());
                }
                self.borrowed_class(receiver, types)
                    .or_else(|| self.owned_class_place(receiver, types))
                    .is_some_and(|owner| {
                        self.classes.is_some_and(|classes| {
                            classes
                                .properties
                                .get(owner)
                                .is_some_and(|members| members.contains(name.text.as_str()))
                        })
                    })
            }
            _ => false,
        }
    }

    fn borrowed_place(&self, expr: &Expr, types: &Types) -> bool {
        self.borrowed_parameter(expr, types)
            || self.readonly_collection_property(expr, types)
            || matches!(&expr.kind, ExprKind::Index { expr, .. } if self.borrowed_place(expr, types))
    }

    /// An indexed row of an exact borrowed container can be read in place,
    /// but is never an owned sequence place or an escaping alias.
    fn borrowed_indexed_place(&self, expr: &Expr, types: &Types) -> bool {
        matches!(expr.kind, ExprKind::Index { safe: false, .. }) && self.borrowed_place(expr, types)
    }

    pub(super) fn mutable_borrowed_parameter(&self, expr: &Expr, types: &Types) -> bool {
        types
            .local_binding(expr)
            .is_some_and(|binding| self.mutable_borrowed_parameters.contains(&binding))
    }

    /// A fixed-length ref slice permits only element writes, not replacement,
    /// escape or mutation of a readonly borrow.
    fn borrowed_write_forbidden(&self, place: &Expr, types: &Types) -> bool {
        if let ExprKind::Index {
            expr,
            args,
            safe: false,
        } = &place.kind
            && args.len() == 1
            && self.mutable_borrowed_parameter(expr, types)
        {
            return false;
        }
        self.borrowed_place(place, types)
            || types
                .local_binding(place)
                .is_some_and(|id| self.borrowed_values.contains(&id))
    }

    /// Resolve exactly the same declared field for explicit and implicit
    /// receiver syntax. A checked local/parameter always shadows the field.
    pub(super) fn instance_field<'e>(&self, e: &'e Expr, types: &Types) -> Option<&'e str> {
        let name = match &e.kind {
            ExprKind::Ident(name) if self.instance_receiver && !types.is_local(e) => name.as_str(),
            ExprKind::Member {
                expr,
                name,
                safe: false,
            } if matches!(expr.kind, ExprKind::This) => name.text.as_str(),
            _ => return None,
        };
        self.fields.contains(name).then_some(name)
    }

    fn instance_place(&self, e: &Expr, types: &Types) -> bool {
        self.instance_field(e, types).is_some()
            || matches!(&e.kind, ExprKind::Index { expr, .. } if self.instance_place(expr, types))
    }

    /// The exact native constant selected by a checked, non-local name.
    /// Field-initializer proofs use the same lookup as expression emission.
    pub(super) fn constant_reference<'e>(
        &self,
        value: &'e Expr,
        types: &Types,
    ) -> Option<(&'e str, Option<&'e str>)> {
        match &value.kind {
            ExprKind::Ident(name)
                if !types.is_local(value)
                    && self.instance_field(value, types).is_none()
                    && self.constants.contains(name.as_str()) =>
            {
                Some((name.as_str(), None))
            }
            ExprKind::Member {
                expr,
                name,
                safe: false,
            } if !types.is_local(expr) => {
                let ExprKind::Ident(owner) = &expr.kind else {
                    return None;
                };
                if self.owner == Some(owner.as_str()) && self.constants.contains(name.text.as_str())
                {
                    return Some((name.text.as_str(), None));
                }
                (types
                    .of(value)
                    .is_some_and(|ty| ty == &Type::String || local_scalar(ty).is_ok())
                    && self.public_constants.is_some_and(|constants| {
                        constants
                            .get(owner.as_str())
                            .is_some_and(|fields| fields.contains(name.text.as_str()))
                    }))
                .then_some((name.text.as_str(), Some(owner.as_str())))
            }
            _ => None,
        }
    }

    /// Reconstruct the entire checked static owner chain. No local or
    /// instance member can match a declaration-only constant by spelling.
    pub(super) fn declaration_constant(&self, value: &Expr, types: &Types) -> Option<&str> {
        fn owner(expr: &Expr, types: &Types, path: &mut Vec<String>) -> Option<()> {
            let Type::Static(identity, args) = types.of(expr)? else {
                return None;
            };
            if !args.is_empty() || types.is_local(expr) {
                return None;
            }
            match &expr.kind {
                ExprKind::Ident(name) if identity == name => path.push(identity.clone()),
                ExprKind::Member {
                    expr,
                    name,
                    safe: false,
                } if identity == &name.text => {
                    owner(expr, types, path)?;
                    path.push(identity.clone());
                }
                _ => return None,
            }
            Some(())
        }
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &value.kind
        else {
            return None;
        };
        let mut path = Vec::new();
        owner(expr, types, &mut path)?;
        path.push(name.text.clone());
        let (ty, code) = self.classes?.declaration_constants.get(&path)?;
        (types.of(value)? == ty
            && types.conversion(value).is_none()
            && types.recast(value).is_none())
        .then_some(code.as_str())
    }

    fn constant(&self, name: &str) -> Result<String> {
        let symbol = if let (Some(owner), Some(classes)) = (self.stateless_mod, self.classes) {
            classes.flat_symbol("k", owner, name)?
        } else {
            ident("k", name)?
        };
        Ok(if self.owner.is_some() {
            format!("Self::{symbol}")
        } else {
            symbol
        })
    }
}

pub(super) fn expression(e: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if types.of(e).is_some_and(|ty| {
        super::rust_import::result::is_result(ty, types)
            || super::rust_import::result::is_optional(ty, types)
    }) {
        return Err(
            "native Rust Result cannot escape an import receiver or immutable local".into(),
        );
    }
    if types
        .local_binding(e)
        .is_some_and(|binding| scope.callbacks.contains_key(&binding))
    {
        return Err("native callback parameters cannot escape or be stored".into());
    }
    if scope
        .host_registry
        .is_some_and(|(binding, _)| types.local_binding(e) == Some(binding))
    {
        return Err("native Registry cannot escape or be stored".into());
    }
    if sdk_service::handle_binding(e, types, scope) {
        return Err("native SDK handle cannot escape its service receiver".into());
    }
    if let Some(result) = vector::expression(e, types, scope) {
        return result;
    }
    if let Some(result) = sdk_value::read(e, types, scope) {
        return result;
    }
    if types.operator(e).is_some() || types.conversion(e).is_some() {
        return Err(
            "overloaded operators and conversions are not supported in native lowering".into(),
        );
    }
    if let Some((binding, event)) = scope.native_event_parameter {
        if types.local_binding(e) == Some(binding) {
            return Err("native event payload cannot escape or be stored".into());
        }
        if let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &e.kind
            && types.local_binding(expr) == Some(binding)
        {
            let field = event
                .fields
                .iter()
                .find(|f| f.name == name.text)
                .ok_or("unknown native event payload field")?;
            if types.of(e) != Some(&field.ty) || super::event::projection_type(field).is_err() {
                return Err("native event supports only checked scalars and borrowed text".into());
            }
            return super::event::field_symbol(field);
        }
    }
    if let Some(code) = super::verified_import::enum_literal(e, types, scope) {
        return code;
    }
    if let Some(code) = super::verified_import::read(e, types, scope) {
        return code;
    }
    if let Some(code) = sdk_record::read(e, types, scope) {
        return code;
    }
    if let Some(code) = nullable::read(e, types, scope) {
        return code;
    }
    if let Some(code) = scope.declaration_constant(e, types) {
        return Ok(code.to_owned());
    }
    if let Some(result) = text::concatenate(e, types, scope) {
        return result.map(|owned| format!("(&*{owned})"));
    }
    if let Some(result) = text::read(e, types, scope) {
        return result;
    }
    if let Some(result) = text::property(e, types, scope) {
        return result;
    }
    if let Some(code) = super::di::expression(e, types, scope) {
        return code;
    }
    if let Some(field) = scope.instance_field(e, types) {
        return Ok(format!("self.{}", ident("f", field)?));
    }
    if let Some(result) = dictionary::property(e, types, scope) {
        return result;
    }
    if let Some(result) = collections::property(e, types, scope) {
        return result;
    }
    if let Some(result) = typed_numeric_literal(e, types) {
        return result;
    }
    let emit = |e| expression(e, types, scope);
    match &e.kind {
        ExprKind::This
            if scope.instance_receiver
                && scope
                    .struct_name(ty(types, e)?)
                    .is_some_and(|owner| scope.owner == Some(owner)) =>
        {
            Ok("(*self)".into())
        }
        ExprKind::Int(n) if ty(types, e)? == &Type::I32 && i32::try_from(*n).is_ok() => {
            Ok(format!("{n}i32"))
        }
        ExprKind::Int(n) if ty(types, e)? == &Type::I64 => Ok(format!("{n}i64")),
        ExprKind::Int(n) if ty(types, e)? == &Type::I8 && i8::try_from(*n).is_ok() => {
            Ok(format!("{n}i8"))
        }
        ExprKind::Int(n) if ty(types, e)? == &Type::I16 && i16::try_from(*n).is_ok() => {
            Ok(format!("{n}i16"))
        }
        ExprKind::Int(n) if ty(types, e)? == &Type::U16 && u16::try_from(*n).is_ok() => {
            Ok(format!("{n}u16"))
        }
        ExprKind::Int(n) if ty(types, e)? == &Type::U8 && u8::try_from(*n).is_ok() => {
            Ok(format!("{n}u8"))
        }
        ExprKind::Int(n) if ty(types, e)? == &Type::U32 && u32::try_from(*n).is_ok() => {
            Ok(format!("{n}u32"))
        }
        ExprKind::Int(n) if ty(types, e)? == &Type::U64 && u64::try_from(*n).is_ok() => {
            Ok(format!("{n}u64"))
        }
        ExprKind::Float(n) if ty(types, e)? == &Type::F32 => {
            // Match the JVM emitter's decimal spelling, not a second cast
            // of the parsed f64, which can double-round at a midpoint.
            float32_literal(&format!("{n:?}"))
        }
        ExprKind::Float(n) if ty(types, e)? == &Type::F64 && n.is_finite() => {
            Ok(format!("{n:?}f64"))
        }
        ExprKind::Bool(v) => Ok(v.to_string()),
        ExprKind::Ident(name)
            if scope.record_parameters.as_ref().is_some_and(|params| {
                !params.contains(name.as_str()) && scope.fields.contains(name.as_str())
            }) =>
        {
            Ok(format!("self.{}", ident("f", name)?))
        }
        ExprKind::Ident(name)
            if types.local_binding(e).is_some_and(|id| {
                scope.borrowed_values.contains(&id) || scope.mutable_value_borrows.contains(&id)
            }) =>
        {
            Ok(format!("(*{})", ident("v", name)?))
        }
        ExprKind::Ident(_) if scope.promoted_class(e, types).is_some() => {
            Err("native promoted class needs a checked instance access".into())
        }
        ExprKind::Ident(name) if types.is_local(e) => ident("v", name),
        ExprKind::Ident(_) | ExprKind::Member { .. }
            if scope.constant_reference(e, types).is_some() =>
        {
            let (name, owner) = scope
                .constant_reference(e, types)
                .expect("checked constant");
            match owner {
                Some(owner) => Ok(format!("Ys{}::{}", owner, ident("k", name)?)),
                None => scope.constant(name),
            }
        }
        ExprKind::Ident(name)
            if scope.instance_receiver && scope.properties.contains(name.as_str()) =>
        {
            Ok(format!("self.{}()", ident("ys", name)?))
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if matches!(expr.kind, ExprKind::This)
            && scope.properties.contains(name.text.as_str()) =>
        {
            Ok(format!("self.{}()", ident("ys", &name.text)?))
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if scope
            .borrowed_class(expr, types)
            .or_else(|| scope.owned_class_place(expr, types))
            .is_some_and(|owner| {
                scope.classes.is_some_and(|classes| {
                    classes
                        .properties
                        .get(owner)
                        .is_some_and(|members| members.contains(name.text.as_str()))
                })
            }) =>
        {
            // The checked class property may lend immutable field text
            // through its receiver; the class emitter validates that loan.
            if ty(types, e)? != &Type::String && !scope.readonly_collection_property(e, types) {
                scope.checked_type(ty(types, e)?)?;
            }
            Ok(format!("{}.{}()", emit(expr)?, ident("ys", &name.text)?))
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if scope.struct_name(ty(types, expr)?).is_some_and(|owner| {
            scope
                .struct_fields
                .get(owner)
                .is_some_and(|fields| fields.contains(name.text.as_str()))
        }) =>
        {
            scope.checked_type(ty(types, e)?)?;
            Ok(format!("({}).{}", emit(expr)?, ident("f", &name.text)?))
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if scope.record_name(ty(types, expr)?).is_some_and(|owner| {
            scope
                .record_getters
                .get(owner)
                .is_some_and(|fields| fields.contains(name.text.as_str()))
                || (scope.owner == Some(owner) && scope.properties.contains(name.text.as_str()))
        }) =>
        {
            scope.checked_type(ty(types, e)?)?;
            Ok(format!("{}.{}()", emit(expr)?, ident("ys", &name.text)?))
        }
        ExprKind::Conditional {
            cond,
            then,
            otherwise,
        } => {
            if ty(types, cond)? != &Type::Bool
                || ty(types, then)? != ty(types, otherwise)?
                || ty(types, e)? != ty(types, then)?
            {
                return Err("native conditional requires exact branch types".into());
            }
            // Imported unit enums use one exact Copy carrier, so choosing
            // between two cases cannot move or alias an owned object.
            if !matches!(ty(types, e)?, Type::Own(name, args) if args.is_empty()
                && super::verified_import::enumeration(name, scope).is_some_and(|e| e.tag.is_none()))
            {
                checked_type(ty(types, e)?)?;
            }
            Ok(format!(
                "(if {} {{ {} }} else {{ {} }})",
                emit(cond)?,
                emit(then)?,
                emit(otherwise)?
            ))
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } => match ty(types, expr)? {
            Type::I8 | Type::I16 | Type::I32 | Type::I64 => {
                // The magnitude of a signed minimum is only legal under
                // unary minus, not as a standalone positive literal.
                if let ExprKind::Unit { value, unit } = &expr.kind {
                    match (ty(types, expr)?, unit.as_str(), value.parse::<u64>()) {
                        (Type::I8, "i8", Ok(128)) => return Ok("i8::MIN".into()),
                        (Type::I16, "i16", Ok(32768)) => return Ok("i16::MIN".into()),
                        (Type::I32, "i32", Ok(2147483648)) => return Ok("i32::MIN".into()),
                        (Type::I64, "i64", Ok(9223372036854775808)) => return Ok("i64::MIN".into()),
                        _ => {}
                    }
                }
                Ok(format!("({}).wrapping_neg()", emit(expr)?))
            }
            Type::F32 | Type::F64 => Ok(format!("(-({}))", emit(expr)?)),
            _ => Err("unsupported native negation".into()),
        },
        ExprKind::Cast { expr, .. }
            if matches!(
                (ty(types, expr)?, ty(types, e)?),
                (Type::I32, Type::I64)
                    | (Type::I64, Type::I32)
                    | (Type::U8 | Type::U32 | Type::U64, Type::I32 | Type::I64)
                    | (
                        Type::U8 | Type::U16 | Type::U32 | Type::I32 | Type::I64,
                        Type::U64
                    )
                    | (Type::U8, Type::U16 | Type::U32)
                    | (Type::U16, Type::U32)
                    | (Type::I32 | Type::I64, Type::U8)
                    | (Type::I8 | Type::I16 | Type::U16, Type::I32 | Type::I64)
                    | (Type::I32 | Type::I64, Type::I8 | Type::I16 | Type::U16)
                    | (
                        Type::I8 | Type::I16 | Type::U16,
                        Type::I8 | Type::I16 | Type::U16
                    )
                    | (Type::I32 | Type::I64 | Type::F64, Type::F32)
                    | (Type::I32 | Type::I64, Type::F64)
                    | (Type::F32, Type::I32 | Type::I64 | Type::F64)
                    | (
                        Type::U8 | Type::U16 | Type::U32 | Type::U64,
                        Type::F32 | Type::F64
                    )
                    | (
                        Type::F32 | Type::F64,
                        Type::U8 | Type::U16 | Type::U32 | Type::U64
                    )
            ) =>
        {
            // Signed widening sign-extends; u8/u32 widening zero-extends.
            // Unchecked narrowing retains the low bits, and u64 to i64
            // preserves the whole wire word, including its high bit.
            // Widen unsigned inputs to u64 without sign extension; signed
            // inputs retain their two's-complement bits when cast to u64.
            // Floating conversions share Java's rounding/saturation
            // rules. Checked contexts and user conversion operators are
            // refused elsewhere, rather than silently changing semantics.
            if ty(types, e)? == &Type::F32
                && let Some(narrowed) = narrow_float_math(expr, types, scope)
            {
                return narrowed;
            }
            Ok(format!(
                "(({}) as {})",
                emit(expr)?,
                local_scalar(ty(types, e)?)?
            ))
        }
        ExprKind::Unary {
            op: UnOp::Not,
            expr,
        } if ty(types, expr)? == &Type::Bool => Ok(format!("(!({}))", emit(expr)?)),
        ExprKind::Unary {
            op: UnOp::BitNot,
            expr,
        } if matches!(
            ty(types, expr)?,
            Type::I32 | Type::I64 | Type::U32 | Type::U64
        ) =>
        {
            Ok(format!("(!({}))", emit(expr)?))
        }
        ExprKind::Binary { op, left, right } => {
            if let Some(result) = text::equality(*op, e, left, right, types, scope) {
                return result;
            }
            if let Some(result) = nullable_binary(*op, left, right, types, scope) {
                return result;
            }
            let left_type = ty(types, left)?;
            if matches!(op, BinOp::Eq | BinOp::NotEq)
                && left_type == ty(types, right)?
                && ty(types, e)? == &Type::Bool
                && (scope
                    .record_name(left_type)
                    .is_some_and(|name| scope.record_equatable.contains(name))
                    || sdk_value::equatable(left_type)
                    || matches!(left_type, Type::Own(name,args) if args.is_empty() && super::verified_import::enumeration(name, scope).is_some_and(|e| e.tag.is_none())))
                && types.conversion(left).is_none()
                && types.conversion(right).is_none()
                && types.recast(left).is_none()
                && types.recast(right).is_none()
            {
                let operator = if *op == BinOp::Eq { "==" } else { "!=" };
                return Ok(format!("({} {operator} {})", emit(left)?, emit(right)?));
            }
            checked_binary(
                *op,
                (ty(types, left)?, ty(types, right)?),
                ty(types, e)?,
                (&emit(left)?, &emit(right)?),
            )
        }
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } if name.text == yog_script_ids::members::LENGTH
            && matches!(ty(types, expr)?, Type::Array(_, 1)) =>
        {
            Ok(format!(
                "i32::try_from({}.len()).expect(\"Yog array length\")",
                emit(expr)?
            ))
        }
        ExprKind::Index {
            expr,
            args,
            safe: false,
        } => {
            let [index] = args.as_slice() else {
                return Err("native indexing requires exactly one index".into());
            };
            if scope.collections.dictionary(ty(types, expr)?).is_some() {
                return dictionary::index(expr, index, types, scope);
            }
            if scope.class_name(ty(types, expr)?).is_some() {
                return class_index(e, expr, index, types, scope);
            }
            if scope
                .collections
                .checked(ty(types, expr)?)
                .is_some_and(|(_, item)| {
                    collections::owned_value_layout(item).is_some()
                        || super::verified_import::owned_list_item(item, scope).is_some()
                })
            {
                return Err(
                    "native owned value list element cannot escape its owned storage".into(),
                );
            }
            if !(matches!(ty(types, expr)?, Type::Array(_, 1))
                || scope.collections.checked(ty(types, expr)?).is_some())
                || ty(types, index)? != &Type::I32
            {
                return Err("native indexing requires a flat numeric array and i32 index".into());
            }
            let place = format!("{}[({}) as usize]", emit(expr)?, emit(index)?);
            if scope.borrowed_class_element(e, types).is_some() {
                Ok(format!("(&{place})"))
            } else {
                Ok(place)
            }
        }
        ExprKind::New { .. } if scope.collections.dictionary(ty(types, e)?).is_some() => {
            dictionary::construct(e, types, scope)
        }
        ExprKind::New { .. } if scope.collections.checked(ty(types, e)?).is_some() => {
            collections::construct(e, types, scope)
        }
        ExprKind::New { .. }
            if scope.record_name(ty(types, e)?).is_some()
                || scope.struct_name(ty(types, e)?).is_some() =>
        {
            owned::new_value(e, types, scope)
        }
        ExprKind::New { .. } => owned::new_class(e, types, scope),
        ExprKind::NewArray {
            elem: Some(elem),
            rank: 1,
            sizes,
            init: None,
        } => {
            let [len] = sizes.as_slice() else {
                return Err("native allocation needs one array length".into());
            };
            if ty(types, len)? != &Type::I32 {
                return Err("native array length must be i32".into());
            }
            let kind = scope.collection_declaration(elem)?;
            if kind.starts_with("Ys") {
                if matches!(len.kind, ExprKind::Int(0)) {
                    return Ok(format!("Vec::<{kind}>::new()"));
                }
                return Err(
                    "native value-record arrays cannot yet contain uninitialized elements".into(),
                );
            }
            let zero = match kind.as_str() {
                _ if vector::declared(elem, types).is_some() => format!("{kind}::default()"),
                "bool" => "false".to_owned(),
                "f32" | "f64" => format!("0.0{kind}"),
                "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" => format!("0{kind}"),
                _ => return Err(format!("unsupported native array element: {kind}")),
            };
            Ok(format!(
                "vec![{zero}; usize::try_from({}).expect(\"negative Yog array length\")]",
                emit(len)?
            ))
        }
        ExprKind::Call { callee, args } => call(e, callee, args, types, scope),
        _ => Err(format!(
            "unsupported native expression at byte {}",
            e.span.start
        )),
    }
}

/// A getter on an exact selected sealed instance. It cannot return aliases
/// or rely on overload resolution being repeated by the Rust backend.
fn class_index(
    e: &Expr,
    receiver: &Expr,
    index: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let owner = scope
        .class_name(ty(types, receiver)?)
        .ok_or("native indexer receiver must be a selected class")?;
    let getter = types
        .indexer(e)
        .ok_or("native indexer must resolve to a checked getter")?;
    if getter.owner.as_deref() != Some(owner)
        || getter.owner_arity != 0
        || getter.name != yog_script_analyze::ast::accessor_name("get")
        || getter.overload != 0
        || getter.extension
        || getter.generics != 0
        || getter.rest_from.is_some()
        || getter.params != [Type::I32]
        || getter.taken != [Type::I32]
        || ty(types, index)? != &Type::I32
        || types.conversion(index).is_some()
        || types.recast(index).is_some()
        || ty(types, e)? != &getter.ret
    {
        return Err("unsupported native resolved indexer".into());
    }
    // A selected positional record is emitted as a Copy value, including
    // nested value records. Do not treat arbitrary object or array returns
    // as owned simply because the indexer itself has a read-only receiver.
    if scope.record_name(&getter.ret).is_none() {
        local_scalar(&getter.ret)?;
    }
    let target = if matches!(receiver.kind, ExprKind::This)
        && scope.instance_receiver
        && scope.owner == Some(owner)
        && scope.own_indexer
    {
        "self".into()
    } else if scope
        .borrowed_class(receiver, types)
        .or_else(|| scope.owned_class_place(receiver, types))
        == Some(owner)
        && scope
            .classes
            .is_some_and(|classes| classes.public_indexers.contains(owner))
    {
        expression(receiver, types, scope)?
    } else {
        return Err("unsupported native indexer receiver or visibility".into());
    };
    Ok(format!(
        "{target}.{}({})",
        ident("ys", &getter.name)?,
        expression(index, types, scope)?
    ))
}

/// Recognize only exact checked numeric suffixes, never arbitrary units or
/// conversions. Constructor proofs use the same literal rules as emission.
pub(super) fn typed_numeric_literal(e: &Expr, types: &Types) -> Option<Result<String>> {
    let ExprKind::Unit { value, unit } = &e.kind else {
        return None;
    };
    if types.operator(e).is_some() || types.conversion(e).is_some() {
        return None;
    }
    Some(match (unit.as_str(), types.of(e)?) {
        ("i8", Type::I8) => value
            .parse::<i8>()
            .map(|n| format!("{n}i8"))
            .map_err(|_| "native i8 literal requires exact width".into()),
        ("i16", Type::I16) => value
            .parse::<i16>()
            .map(|n| format!("{n}i16"))
            .map_err(|_| "native i16 literal requires exact width".into()),
        ("u16", Type::U16) => value
            .parse::<u16>()
            .map(|n| format!("{n}u16"))
            .map_err(|_| "native u16 literal requires exact width".into()),
        ("u32", Type::U32) => value
            .parse::<u32>()
            .map(|n| format!("{n}u32"))
            .map_err(|_| "native u32 literal requires an exact decimal u32".into()),
        ("u64", Type::U64) => value
            .parse::<u64>()
            .map(|n| format!("{n}u64"))
            .map_err(|_| "native u64 literal requires an exact decimal u64".into()),
        ("i32", Type::I32) => value
            .parse::<i32>()
            .map(|n| format!("{n}i32"))
            .map_err(|_| "native i32 literal requires an exact decimal i32".into()),
        ("i64", Type::I64) => value
            .parse::<i64>()
            .map(|n| format!("{n}i64"))
            .map_err(|_| "native i64 literal requires an exact decimal i64".into()),
        ("u8", Type::U8) => value
            .parse::<u8>()
            .map(|n| format!("{n}u8"))
            .map_err(|_| "native byte literal requires an exact decimal u8".into()),
        ("f32", Type::F32) => float32_literal(value),
        _ => return None,
    })
}

/// Parse explicit binary32 decimal literals directly to their exact bits.
fn float32_literal(value: &str) -> Result<String> {
    let rounded = value
        .parse::<f32>()
        .map_err(|_| "native f32 literal requires a decimal number")?;
    let nonzero_mantissa = value
        .split(['e', 'E'])
        .next()
        .is_some_and(|mantissa| mantissa.bytes().any(|byte| matches!(byte, b'1'..=b'9')));
    if !rounded.is_finite() || (rounded == 0.0 && nonzero_mantissa) {
        return Err("native f32 literal is outside the finite representable range".into());
    }
    Ok(format!("f32::from_bits(0x{:08x}u32)", rounded.to_bits()))
}

/// A nullable scalar fallback uses the same checked lexical lookup as a
/// null test. It is still evaluated eagerly by Result.UnwrapOr.
pub(super) fn nullable_import_value(
    value: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    nullable::lookup(value, types, scope)
}

/// Fuse checked scalar/value-record lookups with nullable operations; the owned
/// Option is evaluated exactly once, and the fallback only on a miss.
fn nullable_binary(
    op: BinOp,
    left: &Expr,
    right: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let (a, b) = (types.of(left)?, types.of(right)?);
    if op == BinOp::Coalesce
        && let Type::Nullable(item) = a
    {
        return Some((|| {
            if item.as_ref() != b || nullable::value_layout(item, scope).is_err() {
                return Err("native coalescing requires an exact value fallback".into());
            }
            let mut lookup = nullable::lookup(left, types, scope)?;
            if item.as_ref() == &Type::String {
                if nullable::binding(left, types, scope).is_none() {
                    return Err(
                        "native nullable text coalescing requires a lexical local owner".into(),
                    );
                }
                lookup = format!("({lookup}).as_deref()");
            }
            let fallback = expression(right, types, scope)?;
            Ok(format!(
                "(match {lookup} {{ Some(value) => value, None => {fallback} }})"
            ))
        })());
    }
    if matches!(op, BinOp::Eq | BinOp::NotEq) {
        let nullable = match (a, b) {
            (Type::Nullable(_), Type::Null) => left,
            (Type::Null, Type::Nullable(_)) => right,
            _ => return None,
        };
        let test = if op == BinOp::Eq {
            "is_none"
        } else {
            "is_some"
        };
        return Some(
            nullable::lookup(nullable, types, scope).map(|lookup| format!("({lookup}).{test}()")),
        );
    }
    None
}

/// A ref argument is a unique array place. Do not retain, copy or rebind the
/// caller's allocation; other arguments must not touch the same local.
fn ref_argument(
    index: usize,
    args: &[ast::Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let value = &args[index].value;
    let ExprKind::Ident(name) = &value.kind else {
        return Err("native ref arguments require an owned or mutably borrowed array local".into());
    };
    if !types.is_local(value)
        || !matches!(ty(types, value)?, Type::Array(item, 1) if local_scalar(item).is_ok())
        || types.conversion(value).is_some()
        || types.recast(value).is_some()
        || args
            .iter()
            .enumerate()
            .any(|(other, arg)| other != index && mentions_local(&arg.value, name, types))
    {
        return Err("native ref array argument must be exact and exclusive".into());
    }
    let place = expression(value, types, scope)?;
    if scope.mutable_borrowed_parameter(value, types) {
        Ok(format!("&mut *{place}"))
    } else if scope.borrowed_parameter(value, types) {
        Err("native readonly array cannot be passed by ref".into())
    } else {
        Ok(format!("&mut {place}"))
    }
}

/// Root of an inline value place: checked local or the actual receiver.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ValueRoot {
    Local(usize),
    Receiver,
}

fn value_root(value: &Expr, types: &Types, scope: &Scope<'_>) -> Option<ValueRoot> {
    if scope.instance_receiver
        && (matches!(value.kind, ExprKind::This) || scope.instance_field(value, types).is_some())
    {
        return Some(ValueRoot::Receiver);
    }
    match &value.kind {
        ExprKind::Member {
            expr, safe: false, ..
        } => value_root(expr, types, scope),
        _ => types.local_binding(value).map(ValueRoot::Local),
    }
}

fn mentions_value_root(expr: &Expr, root: ValueRoot, types: &Types, scope: &Scope<'_>) -> bool {
    let mut found = value_root(expr, types, scope) == Some(root);
    expr.each_child(|child| found |= mentions_value_root(child, root, types, scope));
    found
}

/// A struct loan is to an existing mutable place, possibly a nested field.
/// Reject overlapping arguments by the checked root binding; Rust then
/// verifies the exclusive lifetime without allocation or copy-in/copy-out.
fn ref_struct_argument(
    index: usize,
    args: &[ast::Arg],
    receiver: Option<ValueRoot>,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let value = &args[index].value;
    if scope.struct_place(value, types) != Some(true)
        || types.conversion(value).is_some()
        || types.recast(value).is_some()
    {
        return Err("native ref value needs an exact mutable place".into());
    }
    let root = value_root(value, types, scope).ok_or("missing checked value place")?;
    if receiver == Some(root)
        || args
            .iter()
            .enumerate()
            .any(|(i, arg)| i != index && mentions_value_root(&arg.value, root, types, scope))
    {
        return Err("native ref value argument must be exclusive".into());
    }
    Ok(format!("&mut ({})", expression(value, types, scope)?))
}

fn mentions_local(expr: &Expr, name: &str, types: &Types) -> bool {
    let mut found =
        matches!(&expr.kind, ExprKind::Ident(other) if other == name && types.is_local(expr));
    expr.each_child(|child| found |= mentions_local(child, name, types));
    found
}

/// Only resolved exact calls, including public static members of selected native classes.
/// The only value-producing path for a native import Result; ordinary
/// expression emission never exposes its owned layout as a generic value.
pub(super) fn call_result_import(e: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    let ExprKind::Call { callee, args } = &e.kind else {
        return Err("expected native Rust import call".into());
    };
    if !super::rust_import::result::direct(e, types, scope)
        && !super::rust_import::result::direct_optional(e, types, scope)
    {
        return Err("expected native Rust Result import".into());
    }
    call(e, callee, args, types, scope)
}

/// Admit a discarded void call only to a resolved selected stateless module.
/// The ordinary call emitter still validates receiver, arguments and scope.
pub(super) fn stateless_mod_call(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    if scope.stateless_mod.is_none() || !matches!(value.kind, ExprKind::Call { .. }) {
        return false;
    }
    types.method(value).is_some_and(|method| {
        method.ret == Type::Void
            && method.owner_arity == 0
            && method.owner.as_deref().is_some_and(|owner| {
                (scope.stateless_mod == Some(owner)
                    && scope.static_methods.contains(method.name.as_str()))
                    || scope.classes.is_some_and(|classes| {
                        classes
                            .stateless_mod_methods
                            .get(owner)
                            .is_some_and(|members| members.contains(method.name.as_str()))
                    })
            })
    })
}

fn call(
    expression_node: &Expr,
    callee: &Expr,
    args: &[ast::Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    if let Some(result) = array::fill(expression_node, args, types, scope) {
        return result;
    }
    if let Some(result) = array::search(expression_node, args, types, scope) {
        return result;
    }
    if types.ownership_exchange(expression_node) {
        return exchange::replace(args, types, scope);
    }
    if let Some(result) = super::verified_import::call(expression_node, callee, args, types, scope)
    {
        return result;
    }
    if let Some(result) =
        super::verified_import::factory_call(expression_node, callee, args, types, scope)
    {
        return result;
    }
    if let Some(result) = super::rust_import::result::method(expression_node, types, scope) {
        return result;
    }
    if let Some(result) = registry::call(expression_node, callee, args, types, scope) {
        return result;
    }
    if let Some(result) = game_log::call(expression_node, callee, args, types, scope) {
        return result;
    }
    if let Some(result) = sdk_data::call(expression_node, callee, args, types, scope) {
        return result;
    }
    if let Some(result) = sdk_service::call(expression_node, callee, args, types, scope) {
        return result;
    }
    if let Some(result) = text::call(expression_node, callee, args, types, scope) {
        return result;
    }
    if let Some(result) = callbacks::call(expression_node, callee, args, types, scope) {
        return result;
    }
    if let Some(result) = slots::call(expression_node, callee, args, types, scope) {
        return result;
    }
    if let Some(result) = dictionary::call(expression_node, callee, args, types, scope, false) {
        return result;
    }
    if let Some(result) = collections::call(expression_node, callee, args, types, scope) {
        return result;
    }
    if let Some(plan) = types.value_sequence_equal(expression_node)
        && scope.record_name(&plan.element).is_some()
    {
        return linq::emit_value_sequence_equal(plan, types, scope);
    }
    if let Some(plan) = types.value_window(expression_node)
        && scope.record_name(&plan.element).is_some()
    {
        return linq::emit_value_window(plan, types, scope);
    }
    if let Some(plan) = types.primitive_pipeline(expression_node) {
        return linq::emit_pipeline(plan, types, scope);
    }
    if let Some(plan) = types.primitive_linq(expression_node, callee, args) {
        return linq::emit(plan);
    }
    let (receiver, name) = match &callee.kind {
        ExprKind::Member {
            expr,
            name,
            safe: false,
        } => (Some(expr.as_ref()), name.text.as_str()),
        ExprKind::Ident(name) if !types.is_local(callee) => (None, name.as_str()),
        _ => return Err("unsupported native call receiver".into()),
    };
    if args.iter().any(|arg| {
        arg.name.is_some() || !matches!(arg.pass, None | Some(Pass::In | Pass::Ref | Pass::Move))
    }) {
        return Err("unsupported native call arguments".into());
    }
    let resolved = types.method(expression_node);
    let value_receiver = resolved.and_then(|method| {
        let owner = method.owner.as_deref()?;
        let is_mutating = scope
            .mutating_value_methods
            .get(owner)
            .is_some_and(|methods| methods.contains(name));
        let is_readonly = scope
            .value_methods
            .get(owner)
            .is_some_and(|methods| methods.contains(name));
        if !scope.struct_fields.contains_key(owner) || !(is_mutating || is_readonly) {
            return None;
        }
        let root = match receiver {
            Some(expr) => value_root(expr, types, scope),
            None if scope.instance_receiver && scope.owner == Some(owner) => {
                Some(ValueRoot::Receiver)
            }
            None => None,
        }?;
        Some((root, is_mutating))
    });
    let forwards_callback = callbacks::check_forwarded_arguments(args, types, scope)?;
    let arguments = args
        .iter()
        .enumerate()
        .map(|(index, arg)| {
            if let Some(argument) = callbacks::inline(arg, index, resolved, types, scope) {
                return argument;
            }
            if let Some(argument) = callbacks::forward(arg, index, resolved, types, scope) {
                return argument;
            }
            if let Some(method) = resolved
                && super::rust_import::is_call(method, scope)
                && let Some(value) = super::rust_import::record_argument(arg, types, scope)
            {
                return value;
            }
            if let Some(argument) = registry::forward(arg, types, scope) {
                return argument;
            }
            if let Some(argument) = super::di::argument(arg, types, scope) {
                return argument;
            }
            if let Some(method) = resolved
                && let Some(argument) = nullable::authored_argument(arg, index, method, types, scope)
            {
                return argument;
            }
            if scope.promoted_class(&arg.value, types).is_some() {
                let view = scope.promoted_loan_view(arg, types)
                    .ok_or("native authored instance requires an exact readonly interface loan")?;
                let place = scope.promoted_place(&arg.value)?;
                return Ok(format!(r#"&{view}::from_instance({place}.clone()).expect("checked authored interface view")"#));
            }
            if scope.owned_object(&arg.value, types) {
                let wanted = resolved
                    .and_then(|m| m.taken.get(index))
                    .ok_or("missing checked object loan contract")?;
                if !scope.object_loan_matches(arg, wanted, types) {
                    return Err(
                        "native object loan requires an exact or inherited readonly contract"
                            .into(),
                    );
                }
                return match arg.pass {
                    Some(Pass::Ref) => scope.object_loan(&arg.value, types, true),
                    Some(Pass::In) => scope.object_loan(&arg.value, types, false),
                    _ => Err("native object loan requires explicit access mode".into()),
                };
            }
            if scope.borrowed_interface(&arg.value, types).is_some() {
                if resolved.and_then(|m| m.taken.get(index)) != types.of(&arg.value) {
                    return Err("native interface loan requires an exact checked contract".into());
                }
                let place = expression(&arg.value, types, scope)?;
                return match arg.pass {
                    Some(Pass::Ref) if scope.mutable_borrowed_parameter(&arg.value, types) => {
                        Ok(format!("&mut *{place}"))
                    }
                    Some(Pass::In) => Ok(format!("&*{place}")),
                    _ => Err("native interface loan cannot escape or change access mode".into()),
                };
            }
            if arg.pass == Some(Pass::Ref) {
                if scope.struct_name(ty(types, &arg.value)?).is_some() {
                    let method = resolved.ok_or("missing checked value loan contract")?;
                    let owner = method.owner.as_deref().ok_or("missing checked value loan owner")?;
                    if method.owner_arity != 0 || method.overload != 0
                        || method.parameter_passes.get(index) != Some(&Some(Pass::Ref))
                        || method.taken.get(index) != types.of(&arg.value)
                        || !scope.classes.is_some_and(|classes| classes.value_borrows
                            .get(&(owner, method.name.as_str()))
                            .is_some_and(|slots| slots.get(&index) == Some(&Pass::Ref)))
                    {
                        return Err("native ref value requires an exact checked loan contract".into());
                    }
                    return ref_struct_argument(index, args, value_receiver.map(|(root, _)| root), types, scope);
                }
                return ref_argument(index, args, types, scope);
            }
            // The checked call resolver allows implicit or explicit in.
            // Consult the selected native declaration rather than guessing
            // from the call syntax or an identically named class.
            if let Some(method) = resolved
                && method.owner_arity == 0
                && method.parameter_passes.get(index) == Some(&Some(Pass::In))
                && let Some(owner) = method.owner.as_deref()
                && scope.classes.is_some_and(|classes| {
                    classes
                        .value_borrows
                        .get(&(owner, method.name.as_str()))
                        .is_some_and(|indices| indices.get(&index) == Some(&Pass::In))
                })
            {
                if let Some(wanted) = method.taken.get(index)
                    && let Some(loan) =
                        super::verified_import::loan_argument(arg, wanted, types, scope)
                {
                    return loan;
                }
                if let Some(wanted) = method.taken.get(index) {
                    if let Some(view) = collections::borrowed_view(arg, wanted, types, scope) {
                        return view;
                    }
                    if let Type::Array(item, 1) = wanted
                        && arg.pass == Some(Pass::In)
                        && types.of(&arg.value) == Some(wanted)
                    {
                        return collections::contiguous_slice(&arg.value, item, types, scope);
                    }
                }
                if value_receiver.is_some_and(|(root, mutable)| {
                    mutable && mentions_value_root(&arg.value, root, types, scope)
                }) {
                    return Err("native readonly value loan overlaps a mutable receiver".into());
                }
                let actual = ty(types, &arg.value)?;
                if !matches!(arg.pass, None | Some(Pass::In))
                    || method.taken.get(index) != Some(actual)
                    || (scope.record_name(actual).is_none() && scope.struct_name(actual).is_none() && sdk_value::layout(actual).is_none())
                    || types.conversion(&arg.value).is_some()
                    || types.recast(&arg.value).is_some()
                {
                    return Err(
                        "native readonly value loan requires an exact checked argument".into(),
                    );
                }
                if let ExprKind::Ident(name) = &arg.value.kind
                    && types
                        .local_binding(&arg.value)
                        .is_some_and(|id| scope.borrowed_values.contains(&id))
                {
                    return ident("v", name);
                }
                return Ok(format!("&({})", expression(&arg.value, types, scope)?));
            }
            if arg.pass == Some(Pass::Move)
                && let Some(wanted) = resolved.and_then(|m| m.taken.get(index))
                && matches!(scope.collections.checked(wanted), Some((yog_script_analyze::CollectionKind::List, _)))
                && types.of(&arg.value) == Some(wanted)
                && resolved.is_some_and(|m| m.parameter_passes.get(index) == Some(&Some(Pass::Move)))
            {
                return collections::move_list_argument(&arg.value, types, scope);
            }
            if let Some(wanted) = resolved.and_then(|m| m.taken.get(index))
                && let Some(view) = collections::borrowed_view(arg, wanted, types, scope)
            {
                return view;
            }
            if scope.class_name(ty(types, &arg.value)?).is_some() {
                return scope.class_argument(arg, types);
            }
            if arg.pass == Some(Pass::Move) {
                if resolved.and_then(|m| m.taken.get(index)) == Some(&Type::String) {
                    return text::move_argument(&arg.value, types, scope);
                }
                return Err("native move arguments require checked owned storage".into());
            }
            let value = expression(&arg.value, types, scope)?;
            if arg.pass == Some(Pass::In) {
                if scope.borrowed_class(&arg.value, types).is_some() {
                    return Ok(value);
                }
                if !matches!(ty(types, &arg.value)?, Type::Array(_, 1)) {
                    return Err("native in arguments require a flat array".into());
                }
                Ok(format!("&{value}"))
            } else if scope.borrowed_parameter(&arg.value, types)
                || scope.borrowed_place(&arg.value, types)
                    && (matches!(ty(types, &arg.value)?, Type::Array(_, 1))
                        || scope.collections.checked(ty(types, &arg.value)?).is_some())
            {
                Err("native borrowed sequences cannot be passed by value".into())
            } else {
                Ok(value)
            }
        })
        .collect::<Result<Vec<_>>>()?;
    let result_type = ty(types, expression_node)?;
    if let Some(result) = array::copy(expression_node, args, &arguments, types) {
        return result;
    }
    if receiver
        .is_some_and(|expr| types.native_static_receiver(expr, yog_script_ids::system::RGB332))
        && args.iter().all(|arg| arg.pass.is_none())
    {
        use yog_script_ids::members::{BLUE, GREEN, RED};
        return match (name, args, arguments.as_slice(), result_type) {
            (RED | GREEN | BLUE, [arg], [value], Type::F32)
                if ty(types, &arg.value)? == &Type::U8 =>
            {
                scope.require_sdk_dependency()?;
                let accessor = match name {
                    RED => "red",
                    GREEN => "green",
                    BLUE => "blue",
                    _ => unreachable!(),
                };
                Ok(format!("::yog_api::graphics::Rgb332({value}).{accessor}()"))
            }
            _ => Err("unsupported native RGB332 intrinsic".into()),
        };
    }
    if receiver.is_some_and(|expr| is_math_receiver(expr, types))
        && args.iter().all(|arg| arg.pass.is_none())
    {
        return match (name, args, arguments.as_slice(), result_type) {
            ("Ceiling" | "Floor" | "Sqrt" | "Truncate", [arg], [value], Type::F64)
                if ty(types, &arg.value)? == &Type::F64 =>
            {
                let operation = float_math_operation(name).ok_or("unsupported math operation")?;
                Ok(format!("({value}).{operation}()"))
            }
            ("Abs", [arg], [value], Type::F32) if ty(types, &arg.value)? == &Type::F32 => {
                Ok(format!("({value}).abs()"))
            }
            ("Min" | "Max", [a, b], [x, y], Type::F32)
                if ty(types, &a.value)? == &Type::F32 && ty(types, &b.value)? == &Type::F32 =>
            {
                Ok(float32_extreme(name, x, y))
            }
            (
                SATURATING_ADD | SATURATING_SUBTRACT | SATURATING_MULTIPLY,
                [a, b],
                [x, y],
                kind @ (Type::I32 | Type::I64 | Type::U32 | Type::U64),
            ) if ty(types, &a.value)? == kind && ty(types, &b.value)? == kind => {
                let operation = match name {
                    SATURATING_ADD => "saturating_add",
                    SATURATING_SUBTRACT => "saturating_sub",
                    SATURATING_MULTIPLY => "saturating_mul",
                    _ => unreachable!(),
                };
                Ok(format!("({x}).{operation}({y})"))
            }
            (
                "Min" | "Max",
                [a, b],
                [x, y],
                kind @ (Type::I32 | Type::I64 | Type::U8 | Type::U32 | Type::U64),
            ) if ty(types, &a.value)? == kind && ty(types, &b.value)? == kind => {
                let operation = if name == "Min" { "min" } else { "max" };
                Ok(format!("std::cmp::{operation}({x}, {y})"))
            }
            ("Abs", [arg], [value], kind @ (Type::I32 | Type::I64))
                if ty(types, &arg.value)? == kind =>
            {
                // The JVM API wraps the signed minimum, even in debug builds.
                Ok(format!("({value}).wrapping_abs()"))
            }
            ("Sign", [arg], [value], Type::I32)
                if matches!(ty(types, &arg.value)?, Type::I32 | Type::I64) =>
            {
                Ok(format!("(({value}).signum() as i32)"))
            }
            (
                "Clamp",
                [a, b, c],
                [value, min, max],
                kind @ (Type::I32 | Type::I64 | Type::U8 | Type::U32 | Type::U64),
            ) if [a, b, c]
                .iter()
                .all(|arg| types.of(&arg.value) == Some(kind)) =>
            {
                if kind == &Type::I32
                    && let Some(narrowed) = narrow_saturating_clamp(a, b, c, types, scope)
                {
                    return narrowed;
                }
                Ok(format!("({value}).clamp({min}, {max})"))
            }
            _ => Err("unsupported native numeric intrinsic".into()),
        };
    }
    let Some(method) = types.method(expression_node) else {
        return Err("native call is not a resolved method".into());
    };
    if super::rust_import::is_call(method, scope) && scope.host_services.is_none() {
        return Err(
            "native Rust imports require a stateless mod scope (no instance lock held)".into(),
        );
    }
    if let Some(expr) = receiver
        && let Some(class) = scope.promoted_class(expr, types)
    {
        return scope.promoted_call(
            expr,
            class,
            name,
            method,
            args,
            &arguments,
            result_type,
            types,
        );
    }
    if let Some(expr) = receiver
        && (scope.borrowed_interface(expr, types).is_some() || scope.owned_object(expr, types))
    {
        // The resolver chose the declaring contract, which may be an
        // inherited interface rather than the receiver's outer view.
        let owner = method
            .owner
            .as_deref()
            .ok_or("missing checked native method owner")?;
        let interface_args = &method.owner_arguments;
        if method.owner_arity != interface_args.len()
            || method.generics != 0
            || method.extension
            || method.rest_from.is_some()
            || method.taken.len() != args.len()
            || args.iter().zip(&method.taken).any(|(arg, want)| {
                types.of(&arg.value) != Some(want) && !scope.object_loan_matches(arg, want, types)
            })
        {
            return Err("unsupported native interface call contract".into());
        }
        if result_type != &method.taken_result {
            return Err("native interface call does not match the resolved result".into());
        }
        let (interface, symbol, readonly) = if let Some(contract) =
            super::sdk_loan::contract(types, owner)
        {
            if !interface_args.is_empty() || scope.owned_object(expr, types) {
                return Err("native SDK loan requires a scoped borrowed receiver".into());
            }
            scope.require_sdk_dependency()?;
            let (symbol, readonly) = contract.method(types, &method.name, method.overload)?;
            (contract.carrier.to_owned(), symbol, readonly)
        } else {
            let (checked, declaration) = scope
                .classes
                .and_then(|c| c.interfaces.get(owner))
                .ok_or("missing native interface contract")?;
            let ordinal = super::class::interfaces::declaration_ordinal(
                declaration,
                &method.name,
                method.overload,
            )?;
            let slot = types
                .interface_method(owner, interface_args.len(), ordinal)
                .ok_or("missing checked native call slot")?;
            if checked
                .types
                .interface_method(owner, interface_args.len(), slot.declaration_index)
                != Some(slot)
            {
                return Err("native call slot does not match declaring interface".into());
            }
            let (symbol, readonly) = super::class::interfaces::call_slot(declaration, slot)?;
            (
                scope.interface_layout(owner, interface_args, true)?,
                symbol,
                readonly,
            )
        };
        let owned = scope.owned_object(expr, types);
        if !readonly
            && !scope.mutable_object(expr, types)
            && !scope.mutable_borrowed_parameter(expr, types)
        {
            return Err("native readonly interface loan cannot call a mutating method".into());
        }
        let value = if owned {
            scope.object_loan(expr, types, !readonly)?
        } else {
            expression(expr, types, scope)?
        };
        return Ok(format!(
            "{interface}::{symbol}({value}{})",
            if arguments.is_empty() {
                String::new()
            } else {
                format!(", {}", arguments.join(", "))
            }
        ));
    }
    let receiver = match receiver {
        None if scope.stateless_mod.is_some()
            && method.owner_arity == 0
            && method.owner.as_deref() == scope.stateless_mod
            && scope.static_methods.contains(name) =>
        {
            String::new()
        }
        None if method.owner.as_deref() == scope.owner && scope.owner.is_some() => {
            if scope.instance_receiver && scope.instance_methods.contains(name) {
                "self.".to_owned()
            } else if scope.static_methods.contains(name) {
                "Self::".to_owned()
            } else {
                return Err("unsupported native call receiver".into());
            }
        }
        None => return Err("unsupported native call receiver".into()),
        Some(expr) => match &expr.kind {
            ExprKind::This
                if scope.instance_methods.contains(name)
                    && method.owner.as_deref() == scope.owner =>
            {
                "self.".to_owned()
            }
            ExprKind::Ident(owner)
                if !types.is_local(expr)
                    && scope.owner == Some(owner.as_str())
                    && scope.static_methods.contains(name)
                    && method.owner.as_deref() == Some(owner.as_str()) =>
            {
                "Self::".to_owned()
            }
            ExprKind::Ident(owner)
                if (scope.stateless_mod.is_some()
                    || scope.owner.is_some_and(|class| {
                        scope.classes.is_some_and(|classes| {
                            classes.sealed.contains(class)
                                && !classes.local_owners.is_some_and(|owners| {
                                    owners.bindings.values().any(|owner| owner == class)
                                })
                        })
                    }))
                    && !types.is_local(expr)
                    && method.owner_arity == 0
                    && method.owner.as_deref() == Some(owner.as_str())
                    && (scope.stateless_mod == Some(owner.as_str())
                        && scope.static_methods.contains(name)
                        || scope.classes.is_some_and(|classes| {
                            classes
                                .stateless_mod_methods
                                .get(owner.as_str())
                                .is_some_and(|members| members.contains(name))
                        })) =>
            {
                String::new()
            }
            ExprKind::Ident(owner)
                if !types.is_local(expr)
                    && method.owner.as_deref() == Some(owner.as_str())
                    && scope.classes.is_some_and(|classes| {
                        classes
                            .static_methods
                            .get(owner.as_str())
                            .is_some_and(|members| members.contains(name))
                    }) =>
            {
                format!("Ys{owner}::")
            }
            ExprKind::Ident(owner)
                if !types.is_local(expr)
                    && method.owner_arity == 0
                    && method.owner.as_deref() == Some(owner.as_str())
                    && matches!(types.of(expr), Some(Type::Static(name, args)) if name == owner && args.is_empty())
                    && scope
                        .value_static_methods
                        .get(owner.as_str())
                        .is_some_and(|members| members.contains(name)) =>
            {
                format!("Ys{owner}::")
            }
            _ if scope.owned_class_place(expr, types).is_some_and(|owner| {
                method.owner.as_deref() == Some(owner)
                    && scope.classes.is_some_and(|classes| {
                        classes
                            .readonly_methods
                            .get(owner)
                            .is_some_and(|members| members.contains(name))
                            || classes
                                .mutating_methods
                                .get(owner)
                                .is_some_and(|members| members.contains(name))
                    })
            }) =>
            {
                let owner = scope.owned_class_place(expr, types).unwrap();
                let readonly = scope.classes.is_some_and(|classes| {
                    classes
                        .readonly_methods
                        .get(owner)
                        .is_some_and(|members| members.contains(name))
                });
                if !readonly
                    && (scope.instance_field(expr, types).is_some_and(|field| {
                        scope.readonly_receiver || scope.readonly_fields.contains(field)
                    }) || scope
                        .owned_list_element(expr, types)
                        .is_some_and(|list| !collections::mutable_list_place(list, types, scope)))
                {
                    return Err("native readonly owned field cannot be mutated".into());
                }
                format!("{}.", expression(expr, types, scope)?)
            }
            _ if scope.struct_name(ty(types, expr)?).is_some_and(|owner| {
                method.owner.as_deref() == Some(owner)
                    && scope
                        .mutating_value_methods
                        .get(owner)
                        .is_some_and(|methods| methods.contains(name))
            }) =>
            {
                if scope.struct_place(expr, types) != Some(true) {
                    return Err(
                        "native mutating value method requires a checked mutable place".into(),
                    );
                }
                format!("{}.", expression(expr, types, scope)?)
            }
            _ if scope
                .record_name(ty(types, expr)?)
                .or_else(|| scope.struct_name(types.of(expr)?))
                .is_some_and(|owner| {
                    method.owner.as_deref() == Some(owner)
                        && scope
                            .value_methods
                            .get(owner)
                            .is_some_and(|methods| methods.contains(name))
                }) =>
            {
                format!("{}.", expression(expr, types, scope)?)
            }
            _ if scope.borrowed_class(expr, types).is_some_and(|owner| {
                method.owner.as_deref() == Some(owner)
                    && scope.classes.is_some_and(|classes| {
                        classes
                            .readonly_methods
                            .get(owner)
                            .is_some_and(|members| members.contains(name))
                    })
            }) =>
            {
                format!("{}.", expression(expr, types, scope)?)
            }
            _ => return Err("unsupported native call receiver".into()),
        },
    };
    if receiver == "self."
        && scope.readonly_receiver
        && !scope.readonly_instance_methods.contains(name)
    {
        return Err("native readonly receiver cannot call a mutating method".into());
    }
    if method.overload != 0
        || method.rest_from.is_some()
        || method.generics != 0
        || method.extension
        || method.taken.len() != args.len()
        || args
            .iter()
            .zip(&method.taken)
            .enumerate()
            .any(|(index, (arg, expected))| {
                types.of(&arg.value) != Some(expected)
                    && !callbacks::inline_matches(arg, expected, types)
                    && collections::borrowed_view(arg, expected, types, scope).is_none()
                    && !scope.object_loan_matches(arg, expected, types)
                    && !nullable::authored_argument_matches(arg, index, method, types, scope)
            })
        || result_type != &method.ret
    {
        return Err("unsupported native resolved call".into());
    }
    let prefix = if forwards_callback {
        "__yog_callback"
    } else {
        "ys"
    };
    let symbol = if receiver.is_empty() {
        match (scope.classes, method.owner.as_deref()) {
            (Some(classes), Some(owner)) => classes.flat_symbol(prefix, owner, name)?,
            _ => ident(prefix, name)?,
        }
    } else {
        ident(prefix, name)?
    };
    Ok(format!("{receiver}{symbol}({})", arguments.join(", ")))
}

fn is_math_receiver(expr: &Expr, types: &Types) -> bool {
    types.library_math()
        && matches!(&expr.kind, ExprKind::Ident(owner) if owner == yog_script_ids::system::MATH)
        && !types.is_local(expr)
}

fn float_math_operation(name: &str) -> Option<&'static str> {
    match name {
        "Ceiling" => Some("ceil"),
        "Floor" => Some("floor"),
        "Sqrt" => Some("sqrt"),
        "Truncate" => Some("trunc"),
        _ => None,
    }
}

/// Remove an explicit f32 -> f64 -> operation -> f32 round trip only for
/// operations with the same binary32 result. Floor/ceil/truncate are exact;
/// for sqrt of a binary32 input, the binary64 rounding cannot cross a
/// binary32 midpoint (whose square has at most 50 significant bits).
fn narrow_float_math(e: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    let ExprKind::Call { callee, args } = &e.kind else {
        return None;
    };
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return None;
    };
    if !is_math_receiver(expr, types) || types.of(e)? != &Type::F64 {
        return None;
    }
    let operation = float_math_operation(&name.text)?;
    let method = types.method(e)?;
    if method.owner.as_deref() != Some(yog_script_ids::system::MATH)
        || method.taken != [Type::F64]
        || method.ret != Type::F64
    {
        return None;
    }
    let [arg] = args.as_slice() else { return None };
    if arg.name.is_some()
        || arg.pass.is_some()
        || types.of(&arg.value)? != &Type::F64
        || types.conversion(&arg.value).is_some()
    {
        return None;
    }
    let ExprKind::Cast { expr: value, .. } = &arg.value.kind else {
        return None;
    };
    if types.of(value)? != &Type::F32 {
        return None;
    }
    Some(expression(value, types, scope).map(|value| format!("({value}).{operation}()")))
}

/// A checked float-to-i32 cast followed by a literal unsigned clamp is
/// exactly a saturating conversion to that unsigned width and back to i32.
/// NaN maps to zero, infinities saturate; the input is evaluated once.
fn narrow_saturating_clamp(
    value: &ast::Arg,
    min: &ast::Arg,
    max: &ast::Arg,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    if !matches!(min.value.kind, ExprKind::Int(0))
        || types.conversion(&value.value).is_some()
        || types.recast(&value.value).is_some()
    {
        return None;
    }
    let target = match max.value.kind {
        ExprKind::Int(255) => "u8",
        ExprKind::Int(65535) => "u16",
        _ => return None,
    };
    let ExprKind::Cast { expr, .. } = &value.value.kind else {
        return None;
    };
    if types.of(expr)? != &Type::F32 {
        return None;
    }
    Some(expression(expr, types, scope).map(|value| format!("((({value}) as {target}) as i32)")))
}

/// Java Math propagates either NaN, and orders -0 below +0. Rust's
/// ordinary max/min ignore one NaN, so they are not interchangeable.
fn float32_extreme(name: &str, x: &str, y: &str) -> String {
    let (comparison, zero_bits) = if name == "Max" {
        (">", "&")
    } else {
        ("<", "|")
    };
    format!(
        "({{ let a = {x}; let b = {y}; if a.is_nan() {{ a }} else if b.is_nan() {{ b }} else if a == b {{ f32::from_bits(a.to_bits() {zero_bits} b.to_bits()) }} else if a {comparison} b {{ a }} else {{ b }} }})"
    )
}

pub(super) fn binary(op: BinOp, ty: &Type, l: &str, r: &str) -> Result<String> {
    local_scalar(ty)?;
    let plain = match op {
        BinOp::Eq => "==",
        BinOp::NotEq => "!=",
        BinOp::Lt if *ty != Type::Bool => "<",
        BinOp::LtEq if *ty != Type::Bool => "<=",
        BinOp::Gt if *ty != Type::Bool => ">",
        BinOp::GtEq if *ty != Type::Bool => ">=",
        BinOp::And if *ty == Type::Bool => "&&",
        BinOp::Or if *ty == Type::Bool => "||",
        BinOp::BitAnd if matches!(ty, Type::I32 | Type::I64 | Type::Bool) => "&",
        BinOp::BitOr if matches!(ty, Type::I32 | Type::I64 | Type::Bool) => "|",
        BinOp::BitXor if matches!(ty, Type::I32 | Type::I64 | Type::Bool) => "^",
        BinOp::Shl | BinOp::Shr if matches!(ty, Type::I32 | Type::I64) => {
            let method = if op == BinOp::Shl {
                "wrapping_shl"
            } else {
                "wrapping_shr"
            };
            // Yog/C# and JVM mask the signed shift count by the operand width.
            return Ok(format!("({l}).{method}(({r}) as u32)"));
        }
        _ if matches!(ty, Type::I32 | Type::I64)
            || (*ty == Type::U64 && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul)) =>
        {
            let method = match op {
                BinOp::Add => "wrapping_add",
                BinOp::Sub => "wrapping_sub",
                BinOp::Mul => "wrapping_mul",
                BinOp::Div => "wrapping_div",
                BinOp::Rem => "wrapping_rem",
                _ => return Err("unsupported native integer operator".into()),
            };
            return Ok(format!("({l}).{method}({r})"));
        }
        BinOp::Add if matches!(ty, Type::F32 | Type::F64) => "+",
        BinOp::Sub if matches!(ty, Type::F32 | Type::F64) => "-",
        BinOp::Mul if matches!(ty, Type::F32 | Type::F64) => "*",
        BinOp::Div if matches!(ty, Type::F32 | Type::F64) => "/",
        BinOp::Rem if matches!(ty, Type::F32 | Type::F64) => "%",
        _ => return Err("unsupported native operator".into()),
    };
    Ok(format!("({l} {plain} {r})"))
}
