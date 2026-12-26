//! An owned local or private-field dictionary with a proven scalar or value-record key. Only
//! operations that do not observe insertion order are lowered to HashMap.
//! Views, enumerators, arbitrary aliases and escaping values are rejected.

use super::{Result, Scope, collection_scalar, expression, ident, ty};
use yog_script_analyze::{
    Type, Types,
    ast::{self, Arg, BinOp, Expr, ExprKind, Name},
};
use yog_script_ids::system::DICTIONARY;

pub(in crate::native) fn layout(key: &Type, value: &Type, scope: &Scope<'_>) -> Result<String> {
    let key = match key {
        Type::F32 => "u32".to_owned(),
        Type::F64 => "u64".to_owned(),
        Type::I32 | Type::I64 | Type::Bool => collection_scalar::scalar(key)?.to_owned(),
        _ if scope
            .record_name(key)
            .is_some_and(|name| scope.record_hash_keys.contains(name)) =>
        {
            scope.collection_item(key)?
        }
        _ => return Err("unsupported native dictionary key".into()),
    };
    Ok(format!(
        "::std::collections::HashMap<{key}, {}>",
        collection_scalar::scalar(value)?
    ))
}

pub(in crate::native) fn declared_layout(ty: &ast::Type, scope: &Scope<'_>) -> Result<String> {
    let (key, value) = scope
        .collections
        .written_dictionary(ty)
        .ok_or("native dictionary declaration requires the bundled type")?;
    let key = match &key.kind {
        ast::TypeKind::Path { path, args }
            if path.len() == 1
                && args.is_empty()
                && scope.record_hash_keys.contains(path[0].text.as_str()) =>
        {
            scope.decl_type(key)?
        }
        _ => super::decl_type(key)?,
    };
    let value = super::decl_type(value)?;
    let key = match key.as_str() {
        "f32" => "u32",
        "f64" => "u64",
        "i32" | "i64" | "bool" => key.as_str(),
        _ if key
            .strip_prefix("Ys")
            .is_some_and(|name| scope.record_hash_keys.contains(name)) =>
        {
            key.as_str()
        }
        _ => return Err("unsupported native dictionary key declaration".into()),
    };
    if !matches!(value.as_str(), "i32" | "i64" | "bool" | "f32" | "f64") {
        return Err("unsupported native dictionary scalar declaration".into());
    }
    Ok(format!("::std::collections::HashMap<{key}, {value}>"))
}

pub(super) fn local(
    name: &Name,
    declared: Option<&ast::Type>,
    value: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let (key, item) = scope
        .collections
        .dictionary(ty(types, value)?)
        .ok_or("expected native dictionary")?;
    let layout = layout(key, item, scope)?;
    if let Some(declared) = declared
        && declared_layout(declared, scope)? != layout
    {
        return Err("native dictionary local requires the exact key or scalar value type".into());
    }
    let body = construct(value, types, scope)?;
    Ok(format!(
        "let mut {}: {layout} = {body};\n",
        ident("v", &name.text)?
    ))
}

pub(super) fn construct(value: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if types.operator(value).is_some()
        || types.conversion(value).is_some()
        || types.recast(value).is_some()
    {
        return Err("native dictionary requires ownership without conversion".into());
    }
    let ExprKind::New {
        ty: Some(declared),
        args,
        init,
        items,
    } = &value.kind
    else {
        return Err("native dictionary requires fresh owned construction".into());
    };
    let (key, item) = scope
        .collections
        .dictionary(ty(types, value)?)
        .ok_or("expected native dictionary")?;
    let layout = layout(key, item, scope)?;
    if declared_layout(declared, scope)? != layout
        || !args.as_deref().unwrap_or_default().is_empty()
        || !init.is_empty()
        || !items.is_empty()
    {
        return Err("native dictionary supports an empty constructor only".into());
    }
    Ok(format!("<{layout}>::new()"))
}

fn place(receiver: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if let Some(field) = scope.instance_field(receiver, types) {
        return Ok(format!("self.{}", ident("f", field)?));
    }
    let ExprKind::Ident(name) = &receiver.kind else {
        return Err("native dictionary requires an owned local or private field".into());
    };
    if !types.is_local(receiver) {
        return Err("native dictionary requires an owned local or private field".into());
    }
    ident("v", name)
}

fn mutable_place(receiver: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if let Some(field) = scope.instance_field(receiver, types)
        && (scope.readonly_receiver || scope.readonly_fields.contains(field))
    {
        return Err("native dictionary mutation requires a mutable owned field".into());
    }
    place(receiver, types, scope)
}

fn exact(value: &Expr, expected: &Type, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if ty(types, value)? != expected || types.recast(value).is_some() {
        return Err("native dictionary argument requires exact key or scalar value type".into());
    }
    expression(value, types, scope)
}

pub(super) fn property(value: &Expr, types: &Types, scope: &Scope<'_>) -> Option<Result<String>> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &value.kind
    else {
        return None;
    };
    scope.collections.dictionary(types.of(expr)?)?;
    Some((|| {
        let place = place(expr, types, scope)?;
        if name.text != yog_script_ids::members::COUNT {
            return Err("native dictionary cannot expose ordered keys or values".into());
        }
        Ok(format!(
            "i32::try_from({place}.len()).expect(\"Yog dictionary count\")"
        ))
    })())
}

pub(super) fn index(
    receiver: &Expr,
    key: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    let (key_type, _) = scope
        .collections
        .dictionary(ty(types, receiver)?)
        .ok_or("expected native dictionary")?;
    let place = place(receiver, types, scope)?;
    let key = collection_scalar::key_expression(key_type, &exact(key, key_type, types, scope)?);
    Ok(format!("{{ let key = {key}; {place}[&key] }}"))
}

pub(super) fn assign(
    target: &Expr,
    operator: Option<&BinOp>,
    value: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let ExprKind::Index {
        expr,
        args,
        safe: false,
    } = &target.kind
    else {
        return None;
    };
    let (key_type, value_type) = scope.collections.dictionary(types.of(expr)?)?;
    Some((|| {
        let [key] = args.as_slice() else {
            return Err("dictionary uses one key".into());
        };
        if operator.is_some() || types.assigned(target).is_some() {
            return Err("native dictionary compound assignment is not supported".into());
        }
        let receiver = mutable_place(expr, types, scope)?;
        let key = collection_scalar::key_expression(key_type, &exact(key, key_type, types, scope)?);
        let value = exact(value, value_type, types, scope)?;
        Ok(format!(
            "{{ let key = {key}; let value = {value}; let _ = {receiver}.insert(key, value); }}\n"
        ))
    })())
}

pub(super) fn is_call(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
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
        .of(expr)
        .and_then(|ty| scope.collections.dictionary(ty))
        .is_some()
}

/// A scalar lookup is lowered only inside a checked null test or coalescing
/// expression. Nullable values cannot escape as native service or local ABI.
pub(super) fn nullable_lookup(value: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    let ExprKind::Call { callee, args } = &value.kind else {
        return Err("native nullable expression must be a scalar dictionary lookup".into());
    };
    if !matches!(&callee.kind, ExprKind::Member { name, safe: false, .. } if name.text == "TryGetValue")
        || !matches!(ty(types, value)?, Type::Nullable(item) if collection_scalar::scalar(item).is_ok())
        || types.operator(value).is_some()
        || types.conversion(value).is_some()
        || types.recast(value).is_some()
    {
        return Err("native nullable expression must be an exact scalar dictionary lookup".into());
    }
    call(value, callee, args, types, scope, true).ok_or_else(|| {
        "native nullable lookup must resolve to the bundled dictionary".to_string()
    })?
}

pub(super) fn call(
    expression_node: &Expr,
    callee: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
    nullable: bool,
) -> Option<Result<String>> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return None;
    };
    let (key, item) = scope.collections.dictionary(types.of(expr)?)?;
    let method = types.method(expression_node)?;
    Some((|| {
        if method.owner.as_deref() != Some(DICTIONARY)
            || method.owner_arity != 2
            || method.extension
            || method.generics != 0
            || method.overload != 0
            || method.rest_from.is_some()
            || args
                .iter()
                .any(|arg| arg.name.is_some() || arg.pass.is_some())
        {
            return Err("native dictionary requires an exact bundled member".into());
        }
        DictionaryCall {
            receiver: expr,
            name: &name.text,
            args,
            key,
            item,
            types,
            scope,
            place: place(expr, types, scope)?,
        }
        .render(nullable)
    })())
}

struct DictionaryCall<'a, 's> {
    receiver: &'a Expr,
    name: &'a str,
    args: &'a [Arg],
    key: &'a Type,
    item: &'a Type,
    types: &'a Types,
    scope: &'a Scope<'s>,
    place: String,
}

impl DictionaryCall<'_, '_> {
    fn argument(&self, arg: &Arg, ty: &Type) -> Result<String> {
        exact(&arg.value, ty, self.types, self.scope)
    }

    fn key_argument(&self, arg: &Arg) -> Result<String> {
        Ok(collection_scalar::key_expression(
            self.key,
            &self.argument(arg, self.key)?,
        ))
    }

    fn render(&self, nullable: bool) -> Result<String> {
        let place = &self.place;
        match (self.name, self.args) {
            ("Add" | "TryAdd", [key, item]) => self.add(key, item),
            ("TryGetValue", [key]) if nullable => Ok(format!(
                "{{ let key = {}; {place}.get(&key).copied() }}",
                self.key_argument(key)?
            )),
            ("ContainsKey", [key]) => Ok(format!(
                "{{ let key = {}; {place}.contains_key(&key) }}",
                self.key_argument(key)?
            )),
            ("Remove", [key]) => self.mutation(format!(
                "{{ let key = {}; {place}.remove(&key).is_some() }}",
                self.key_argument(key)?
            )),
            ("GetValueOrDefault", [key, fallback]) => Ok(format!(
                "{{ let key = {}; let fallback = {}; {place}.get(&key).copied().unwrap_or(fallback) }}",
                self.key_argument(key)?,
                self.argument(fallback, self.item)?
            )),
            ("ContainsValue", [value]) => self.contains_value(value),
            ("Clear", []) => self.mutation(format!("{place}.clear()")),
            _ => Err(
                "native dictionary member observes ordering or needs a wider value model".into(),
            ),
        }
    }

    fn add(&self, key: &Arg, item: &Arg) -> Result<String> {
        let key = self.key_argument(key)?;
        let item = self.argument(item, self.item)?;
        let place = &self.place;
        let vacant = "::std::collections::hash_map::Entry::Vacant";
        let insert = format!(
            "if let {vacant}(entry) = {place}.entry(key) {{ entry.insert(item); true }} else {{ false }}"
        );
        let body = if self.name == "Add" {
            format!("assert!(({insert}), \"duplicate dictionary key\")")
        } else {
            insert
        };
        self.mutation(format!("{{ let key = {key}; let item = {item}; {body} }}"))
    }

    fn mutation(&self, code: String) -> Result<String> {
        mutable_place(self.receiver, self.types, self.scope)?;
        Ok(code)
    }

    fn contains_value(&self, value: &Arg) -> Result<String> {
        let value = self.argument(value, self.item)?;
        let compare = match self.item {
            // Boxed JVM equality treats signed zeros distinctly and NaNs equally.
            Type::F32 | Type::F64 => collection_scalar::float_equality("item", "needle"),
            Type::I32 | Type::I64 | Type::Bool => "*item == needle".to_owned(),
            _ => return Err("unsupported native dictionary value equality".into()),
        };
        Ok(format!(
            "{{ let needle = {value}; {}.values().any(|item| {compare}) }}",
            self.place
        ))
    }
}
