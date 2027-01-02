//! Direct native storage for an owned List and borrowed sequence views.
//! No aliases or dynamically dispatched interface implementations are inferred.
use super::{Result, Scope, collection_scalar, expression, ty};
use yog_script_analyze::{
    CollectionKind, Type, Types,
    ast::{Arg, Expr, ExprKind, Pass},
};

/// Exact owned value storage for concrete Lists. Unlike scalar Copy storage,
/// text leaves own their contents; borrowing the list never copies those leaves.
pub(super) fn owned_value_layout(item: &Type) -> Option<String> {
    if item == &Type::String {
        return Some("::std::string::String".to_owned());
    }
    let Type::Tuple(items, _) = item else {
        return None;
    };
    if !(2..=4).contains(&items.len()) {
        return None;
    }
    let parts = items
        .iter()
        .map(|item| {
            if item == &Type::String {
                Some("::std::string::String".to_owned())
            } else if matches!(item, Type::Tuple(..)) {
                owned_value_layout(item)
            } else {
                super::local_scalar(item).ok().map(str::to_owned)
            }
        })
        .collect::<Option<Vec<_>>>()?;
    Some(format!("({})", parts.join(", ")))
}

pub(super) fn written_owned_value_layout(item: &yog_script_analyze::ast::Type) -> Option<String> {
    use yog_script_analyze::ast::TypeKind;
    if let TypeKind::Path { path, args } = &item.kind
        && path.len() == 1
        && args.is_empty()
        && yog_script_analyze::builtin_type(&path[0].text)
            .or_else(|| yog_script_analyze::system_type(&path[0].text))
            == Some(Type::String)
    {
        return Some("::std::string::String".to_owned());
    }
    let TypeKind::Tuple(items) = &item.kind else {
        return None;
    };
    if !(2..=4).contains(&items.len()) {
        return None;
    }
    let parts = items
        .iter()
        .map(|(item, _)| match &item.kind {
            TypeKind::Tuple(_) => written_owned_value_layout(item),
            TypeKind::Path { path, args } if path.len() == 1 && args.is_empty() => {
                let ty = yog_script_analyze::builtin_type(&path[0].text)
                    .or_else(|| yog_script_analyze::system_type(&path[0].text))?;
                if ty == Type::String {
                    Some("::std::string::String".to_owned())
                } else {
                    super::local_scalar(&ty).ok().map(str::to_owned)
                }
            }
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some(format!("({})", parts.join(", ")))
}

/// A tuple literal transfers newly created storage into the vector. Labels
/// do not affect its positional native layout. Other tuple ownership paths
/// stay unsupported rather than silently cloning or moving aliased values.
fn owned_value(value: &Expr, wanted: &Type, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if types.conversion(value).is_some() || types.recast(value).is_some() {
        return Err("native owned value list requires exact element types".into());
    }
    if let Type::Tuple(items, _) = wanted {
        let ExprKind::Tuple { items: values, .. } = &value.kind else {
            return Err("native tuple list insertion requires a fresh tuple expression".into());
        };
        if owned_value_layout(wanted).is_none()
            || items.len() != values.len()
            || !matches!(types.of(value), Some(Type::Tuple(actual, _)) if actual.len() == items.len())
        {
            return Err("native tuple list element layout mismatch".into());
        }
        let parts = values
            .iter()
            .zip(items)
            .map(|(value, item)| owned_value(value, item, types, scope))
            .collect::<Result<Vec<_>>>()?;
        return Ok(format!("({})", parts.join(", ")));
    }
    if types.of(value) != Some(wanted) {
        return Err("native owned value list requires exact scalar width".into());
    }
    let value = expression(value, types, scope)?;
    Ok(if wanted == &Type::String {
        format!("({value}).to_owned()")
    } else {
        value
    })
}

pub(super) fn construct(value: &Expr, types: &Types, scope: &Scope<'_>) -> Result<String> {
    let ExprKind::New {
        ty: Some(declared),
        args,
        init,
        items,
    } = &value.kind
    else {
        return Err("native list needs explicit construction".into());
    };
    let Some((CollectionKind::List, element)) = scope.collections.checked(ty(types, value)?) else {
        return Err("native collection view cannot be constructed".into());
    };
    if !matches!(
        scope.collections.written(declared),
        Some((CollectionKind::List, _))
    ) || !init.is_empty()
        || !items.is_empty()
    {
        return Err("unsupported native list initializer".into());
    }
    if let Some(class) = scope.class_name(element) {
        if !args.as_deref().unwrap_or_default().is_empty() {
            return Err("native owned class list requires fresh empty storage".into());
        }
        return Ok(format!("Vec::<Ys{class}>::new()"));
    }
    if let Some(record) = crate::native::verified_import::construct_owned_list(element, scope) {
        if !args.as_deref().unwrap_or_default().is_empty() {
            return Err("native imported record list requires fresh empty storage".into());
        }
        return record;
    }
    if let Some(tuple) = owned_value_layout(element) {
        if !args.as_deref().unwrap_or_default().is_empty() {
            return Err("native owned value list requires fresh empty storage".into());
        }
        return Ok(format!("Vec::<{tuple}>::new()"));
    }
    let scalar = scope.collection_item(element)?;
    match args.as_deref().unwrap_or_default() {
        [] => Ok(format!("Vec::<{scalar}>::new()")),
        [source] => Ok(format!(
            "({}).to_vec()",
            source_slice(source, element, types, scope)?
        )),
        _ => Err("native list requires the empty or contiguous-source constructor".into()),
    }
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
    let (kind, _) = scope.collections.checked(types.of(expr)?)?;
    Some((|| {
        if name.text == yog_script_ids::members::COUNT
            && let Some(place) = super::sdk_record::list_temporary(expr, types, scope)
        {
            return Ok(format!(
                "i32::try_from(({}).len()).expect(\"collection count exceeds i32\")",
                place?
            ));
        }
        if !sequence_place(expr, types, scope)
            && !scope.borrowed_indexed_place(expr, types)
            && !scope.readonly_collection_property(expr, types)
        {
            return Err(
                "native list property requires a local, owned field or borrowed row".into(),
            );
        }
        let place = expression(expr, types, scope)?;
        match (kind, name.text.as_str()) {
            (
                CollectionKind::List
                | CollectionKind::ReadOnlyList
                | CollectionKind::ReadOnlyCollection,
                yog_script_ids::members::COUNT,
            ) => Ok(format!(
                "i32::try_from(({place}).len()).expect(\"collection count exceeds i32\")"
            )),
            (CollectionKind::List, "IsReadOnly") => Ok("false".into()),
            _ => Err("unsupported native collection property".into()),
        }
    })())
}

pub(super) fn is_list_call(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    let ExprKind::Call { callee, .. } = &value.kind else {
        return false;
    };
    let ExprKind::Member {
        expr, safe: false, ..
    } = &callee.kind
    else {
        return false;
    };
    matches!(
        types.of(expr).and_then(|ty| scope.collections.checked(ty)),
        Some((CollectionKind::List, _))
    )
}

pub(super) fn detached_array(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    is_list_call(value, types, scope)
        && types.method(value).is_some_and(|method| {
            method.owner.as_deref() == Some(yog_script_ids::system::LIST)
                && method.name == "ToArray"
                && method.taken.is_empty()
        })
}

pub(super) fn call(
    value: &Expr,
    callee: &Expr,
    args: &[Arg],
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let ExprKind::Member {
        expr,
        name,
        safe: false,
    } = &callee.kind
    else {
        return None;
    };
    let (kind, element) = scope.collections.checked(types.of(expr)?)?;
    if kind != CollectionKind::List {
        return None;
    }
    let method = types.method(value)?;
    if method.extension {
        return None;
    }
    Some((|| {
        if method.owner.as_deref() != Some(yog_script_ids::system::LIST)
            || method.generics != 0
            || method.overload != 0
            || args.iter().any(|arg| arg.name.is_some())
        {
            return Err("unsupported native list call".into());
        }
        if !sequence_place(expr, types, scope) {
            return Err("native list operation requires a local or owned instance field".into());
        }
        ListCall {
            receiver: expr,
            name: &name.text,
            args,
            element,
            types,
            scope,
            place: expression(expr, types, scope)?,
        }
        .render()
    })())
}

/// Transfer concrete, checked storage; never turn a borrowed view or a
/// field projection into a second collection owner.
pub(in crate::native) fn move_list_argument(
    value: &Expr,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    if !matches!(value.kind, ExprKind::Ident(_))
        || !types.is_local(value)
        || scope.borrowed_parameter(value, types)
        || scope.mutable_borrowed_parameter(value, types)
        || types.conversion(value).is_some()
        || types.recast(value).is_some()
        || !matches!(
            scope.collections.checked(ty(types, value)?),
            Some((CollectionKind::List, _))
        )
    {
        return Err("native list move requires an exact owned local".into());
    }
    scope.checked_type(ty(types, value)?)?;
    expression(value, types, scope)
}

/// Only directly held storage participates; an arbitrary property or call
/// returning a collection could create an alias with unrelated lifetime.
fn sequence_place(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    matches!(value.kind, ExprKind::Ident(_)) && types.is_local(value)
        || scope.instance_field(value, types).is_some()
}

pub(super) fn mutable_list_place(value: &Expr, types: &Types, scope: &Scope<'_>) -> bool {
    if let Some(field) = scope.instance_field(value, types) {
        !scope.readonly_receiver && !scope.readonly_fields.contains(field)
    } else {
        sequence_place(value, types, scope) && !scope.borrowed_parameter(value, types)
    }
}

/// One resolved List operation over a local owned vector or borrowed slice.
struct ListCall<'a, 's> {
    receiver: &'a Expr,
    name: &'a str,
    args: &'a [Arg],
    element: &'a Type,
    types: &'a Types,
    scope: &'a Scope<'s>,
    place: String,
}

impl ListCall<'_, '_> {
    fn render(&self) -> Result<String> {
        if self.scope.class_name(self.element).is_some() {
            return self.render_owned();
        }
        if owned_value_layout(self.element).is_some()
            || crate::native::verified_import::owned_list_item(self.element, self.scope).is_some()
        {
            return self.render_owned_value();
        }
        let place = &self.place;
        match (self.name, self.args) {
            ("Add", [item]) => self.mutation(format!(
                "({place}).push({})",
                self.argument(item, self.element)?
            )),
            ("AddRange", [source]) => self.append_range(source),
            ("Clear", []) => self.mutation(format!("({place}).clear()")),
            ("Insert", [index, item]) => self.mutation(format!(
                "({place}).insert(({}) as usize, {})",
                self.argument(index, &Type::I32)?,
                self.argument(item, self.element)?
            )),
            ("RemoveAt", [index]) => self.mutation(format!(
                "{{ ({place}).remove(({}) as usize); }}",
                self.argument(index, &Type::I32)?
            )),
            ("Reverse", []) => self.mutation(format!("({place}).reverse()")),
            ("Sort", [])
                if matches!(self.element, Type::I32 | Type::I64 | Type::U8 | Type::Bool) =>
            {
                self.mutation(format!("({place}).sort_unstable()"))
            }
            ("Contains" | "IndexOf" | "Remove", [item]) => self.find(item),
            ("ToArray", []) => Ok(format!("({place}).to_vec()")),
            _ => Err("unsupported native list operation".into()),
        }
    }

    fn render_owned_value(&self) -> Result<String> {
        let place = &self.place;
        let item = |arg: &Arg| {
            if arg.pass.is_some() {
                return Err("native owned value list cannot store a borrowed argument".into());
            }
            if crate::native::verified_import::owned_list_item(self.element, self.scope).is_some() {
                crate::native::verified_import::owned_list_value(
                    &arg.value,
                    self.element,
                    self.types,
                    self.scope,
                )
            } else {
                owned_value(&arg.value, self.element, self.types, self.scope)
            }
        };
        let code = match (self.name, self.args) {
            ("Add", [value]) => format!("({place}).push({})", item(value)?),
            ("Insert", [index, value]) => format!(
                "({place}).insert(({}) as usize, {})",
                self.argument(index, &Type::I32)?,
                item(value)?
            ),
            ("Clear", []) => format!("({place}).clear()"),
            ("RemoveAt", [index]) => format!(
                "{{ ({place}).remove(({}) as usize); }}",
                self.argument(index, &Type::I32)?
            ),
            ("Reverse", []) => format!("({place}).reverse()"),
            _ => {
                return Err(
                    "native owned value list operation requires a checked element ownership policy"
                        .into(),
                );
            }
        };
        self.mutation(code)
    }

    fn render_owned(&self) -> Result<String> {
        let place = &self.place;
        let code =
            match (self.name, self.args) {
                ("Add", [item]) => format!("({place}).push({})", self.owned_item(item)?),
                ("Insert", [index, item]) => format!(
                    "({place}).insert(({}) as usize, {})",
                    self.argument(index, &Type::I32)?,
                    self.owned_item(item)?
                ),
                ("Clear", []) => format!("({place}).clear()"),
                ("RemoveAt", [index]) => format!(
                    "{{ ({place}).remove(({}) as usize); }}",
                    self.argument(index, &Type::I32)?
                ),
                ("Reverse", []) => format!("({place}).reverse()"),
                _ => return Err(
                    "native owned class list operation would require copying or aliasing elements"
                        .into(),
                ),
            };
        self.mutation(code)
    }

    fn owned_item(&self, arg: &Arg) -> Result<String> {
        if ty(self.types, &arg.value)? != self.element {
            return Err("native owned class insertion requires an exact element".into());
        }
        if arg.pass.is_none() && matches!(arg.value.kind, ExprKind::New { .. }) {
            return expression(&arg.value, self.types, self.scope);
        }
        if arg.pass == Some(Pass::In) {
            return Err("native owned class insertion cannot store a borrow".into());
        }
        self.scope.class_argument(arg, self.types)
    }

    fn mutation(&self, code: String) -> Result<String> {
        if !mutable_list_place(self.receiver, self.types, self.scope) {
            return Err("native list mutation requires an owned mutable place".into());
        }
        Ok(code)
    }

    fn argument(&self, arg: &Arg, expected: &Type) -> Result<String> {
        if arg.pass.is_some() || ty(self.types, &arg.value)? != expected {
            return Err("native list argument requires exact type".into());
        }
        expression(&arg.value, self.types, self.scope)
    }

    fn find(&self, item: &Arg) -> Result<String> {
        let needle = self.argument(item, self.element)?;
        let place = &self.place;
        let exact_equality = matches!(self.element, Type::I32 | Type::I64 | Type::U8 | Type::Bool)
            || self.scope.proven_record(self.element);
        if self.name == "Contains" && exact_equality {
            return Ok(format!("({place}).contains(&{needle})"));
        }
        let test = match self.element {
            _ if exact_equality => "*v == needle".to_owned(),
            Type::F32 | Type::F64 => collection_scalar::float_equality("v", "needle"),
            _ => return Err("unsupported native list equality type".into()),
        };
        let find = format!("({place}).iter().position(|v| {test})");
        match self.name {
            "Contains" => Ok(format!("{{ let needle = {needle}; {find}.is_some() }}")),
            "IndexOf" => Ok(format!("{{ let needle = {needle}; {find}.map(|i| i32::try_from(i).expect(\"list index exceeds i32\")).unwrap_or(-1) }}")),
            "Remove" => self.mutation(format!("{{ let needle = {needle}; let found = {find}; if let Some(i) = found {{ ({place}).remove(i); true }} else {{ false }} }}")),
            _ => Err("unsupported native list search".into()),
        }
    }

    fn append_range(&self, source: &Arg) -> Result<String> {
        let receiver_field = self.scope.instance_field(self.receiver, self.types);
        let source_field = self.scope.instance_field(&source.value, self.types);
        if (receiver_field.is_some() && receiver_field == source_field)
            || matches!((&source.value.kind, &self.receiver.kind), (ExprKind::Ident(a), ExprKind::Ident(b)) if a == b && receiver_field == source_field)
        {
            return Err("native self list append requires a separate snapshot".into());
        }
        let source = source_slice(source, self.element, self.types, self.scope)?;
        self.mutation(format!("({}).extend_from_slice({source})", self.place))
    }
}

/// Only borrowed, checked contiguous sources can be used without an iterator.
fn source_slice(arg: &Arg, element: &Type, types: &Types, scope: &Scope<'_>) -> Result<String> {
    if arg.pass != Some(Pass::In) {
        return Err("native list source must be a borrowed local array or list".into());
    }
    contiguous_slice(&arg.value, element, types, scope)
}

pub(in crate::native) fn contiguous_slice(
    value: &Expr,
    element: &Type,
    types: &Types,
    scope: &Scope<'_>,
) -> Result<String> {
    if (!sequence_place(value, types, scope) && !scope.readonly_collection_property(value, types))
        || types.operator(value).is_some()
        || types.recast(value).is_some()
    {
        return Err("native list source must be a borrowed local array or list".into());
    }
    let actual = ty(types, value)?;
    let item = match actual {
        Type::Array(item, 1) => item.as_ref(),
        _ => scope
            .collections
            .checked(actual)
            .map(|(_, item)| item)
            .ok_or("native list source is not contiguous")?,
    };
    if item != element {
        return Err("native list source element type differs".into());
    }
    if let Some(conversion) = types.conversion(value)
        && (conversion.owner != Type::own(yog_script_ids::system::ARRAY)
            || conversion.method != yog_script_ids::system::ARRAY_VIEW)
    {
        return Err("native list source conversion is unsupported".into());
    }
    if scope.readonly_collection_property(value, types) {
        return expression(value, types, scope);
    }
    let place = if let Some(field) = scope.instance_field(value, types) {
        format!("self.{}", super::ident("f", field)?)
    } else if let ExprKind::Ident(name) = &value.kind {
        super::ident("v", name)?
    } else {
        return Err("native sequence source must be a local or owned field".into());
    };
    Ok(format!("&({place})[..]"))
}

/// A checked in-argument that can borrow contiguous storage as a sequence
/// view. No interface object or copy is introduced.
pub(super) fn borrowed_view(
    arg: &Arg,
    wanted: &Type,
    types: &Types,
    scope: &Scope<'_>,
) -> Option<Result<String>> {
    let (kind, item) = scope.collections.checked(wanted)?;
    if arg.pass == Some(Pass::In)
        && scope.borrowed_indexed_place(&arg.value, types)
        && types.of(&arg.value) == Some(wanted)
        && types.conversion(&arg.value).is_none()
        && types.recast(&arg.value).is_none()
        && types.operator(&arg.value).is_none()
        && matches!(kind, CollectionKind::List | CollectionKind::ReadOnlyList)
    {
        return Some(expression(&arg.value, types, scope).map(|row| format!("&({row})[..]")));
    }
    if kind == CollectionKind::List
        && !matches!(
            types
                .of(&arg.value)
                .and_then(|ty| scope.collections.checked(ty)),
            Some((CollectionKind::List, _))
        )
    {
        return None;
    }
    Some(source_slice(arg, item, types, scope))
}
