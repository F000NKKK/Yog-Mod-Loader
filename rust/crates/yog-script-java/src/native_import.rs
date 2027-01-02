//! A Rust export carries one argument directly, or a zero/multi-field record.
//! Scalar signatures preserve unsigned widths despite Java's erased boxing.

use yog_codegen_ys::interop::{EnumPayloadBinding, RustLayout, RustScalar};
use yog_script_analyze::{
    Type,
    ast::{Method, Type as Written, TypeKind},
    builtin_type, system_type,
};
use yog_script_ids::{
    java::{CLASS_LITERAL, NEW, RETURN},
    jvm::{
        EXPORT_ARRAY, EXPORT_CALL, EXPORT_CALL_VALUE, EXPORT_OPTIONAL, EXPORT_RECORD,
        EXPORT_RESULT, EXPORT_SCALAR, EXPORT_TRY_CALL, EXPORT_TYPE, EXPORT_VALUE, OBJECT,
        RESULT_CLASS,
    },
};

use crate::Gen;

/// The JVM backend consumes the same verified value plans as native. Do not
/// advertise tuple/live-object or byte-vector layouts before their typed
/// JVM codec is implemented; unrelated dependency methods stay usable.
pub fn supports_verified_import(binding: &yog_codegen_ys::interop::ResultBinding) -> bool {
    fn supported(layout: &RustLayout) -> bool {
        match layout {
            RustLayout::Scalar { scalar } => {
                !matches!(scalar, RustScalar::Isize | RustScalar::Usize)
            }
            RustLayout::Optional { of } | RustLayout::Map { of } => supported(of),
            RustLayout::List { of } => {
                !matches!(
                    of.as_ref(),
                    RustLayout::Scalar {
                        scalar: RustScalar::U8
                    }
                ) && supported(of)
            }
            RustLayout::Record { fields, .. } => {
                fields.iter().all(|field| supported(&field.layout))
            }
            RustLayout::UnitEnum { .. } | RustLayout::TaggedEnum { .. } => true,
            RustLayout::Tuple { .. } => false,
        }
    }
    fn field_supported(field: &yog_codegen_ys::interop::FieldBinding) -> bool {
        field.range.is_none()
            && (field.required || matches!(field.layout, RustLayout::Optional { .. }))
            && supported(&field.layout)
    }
    supported(&binding.success_layout)
        && supported(&binding.error_layout)
        && binding.parameters.iter().all(field_supported)
        && binding
            .records
            .iter()
            .all(|record| record.fields.iter().all(field_supported))
        && binding.enums.iter().all(|item| {
            item.variants.iter().all(|case| match &case.payload {
                None => true,
                Some(EnumPayloadBinding::Named { fields }) => fields.iter().all(field_supported),
                Some(EnumPayloadBinding::Wrapped { layout, .. }) => supported(layout),
            })
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transport {
    Required,
    Optional,
}

impl Gen<'_> {
    /// An extern [Import] call, emitted with explicit native wire types.
    pub(crate) fn native_import(
        &mut self,
        method: &Method,
        head: &str,
        address: &str,
        transport: Transport,
    ) {
        let scalar_only = method.params.iter().all(|p| scalar(&p.ty).is_some())
            && method.ret.as_ref().is_none_or(|t| scalar(t).is_some());
        let Some(parameters) = method
            .params
            .iter()
            .map(|p| self.export_type(&p.ty, &mut Vec::new()))
            .collect::<Option<Vec<_>>>()
        else {
            return self.not_yet("an unsupported Rust export import type", method.name.span);
        };
        let nullable_result = method.ret.as_ref().and_then(|t| match &t.kind {
            TypeKind::Nullable(item) => self.export_result(item),
            _ => None,
        });
        if transport == Transport::Required && nullable_result.is_some() {
            return self.not_yet(
                "an unsupported Rust export nullable Result reply type",
                method.name.span,
            );
        }
        let reply = if transport == Transport::Optional {
            nullable_result
        } else {
            method.ret.as_ref().map_or_else(
                || Some(format!("{EXPORT_SCALAR}.UNIT")),
                |t| self.export_type(t, &mut Vec::new()),
            )
        };
        let Some(reply) = reply else {
            return self.not_yet("an unsupported Rust export reply type", method.name.span);
        };
        let class = method
            .ret
            .as_ref()
            .map_or_else(|| "Void".into(), |t| self.written(t, true));
        let arguments = method
            .params
            .iter()
            .map(|p| Self::ident(&p.name.text))
            .collect::<Vec<_>>()
            .join(", ");
        let parameters = parameters.join(", ");
        let address = self.code.str(address);
        let wire_type = if scalar_only {
            EXPORT_SCALAR
        } else {
            EXPORT_TYPE
        };

        self.code.open(head);
        let direct_result = transport == Transport::Optional
            || method
                .ret
                .as_ref()
                .is_some_and(|t| self.export_result(t).is_some());
        // Result<T,E> carries its own component classes, preserving the
        // typed return without an unchecked conversion from an erased Class.
        let direct_collection = !direct_result
            && method
                .ret
                .as_ref()
                .is_some_and(|t| self.collection_value(t).is_some());
        let result_class = if direct_result || direct_collection {
            String::new()
        } else {
            format!(", {class}{CLASS_LITERAL}")
        };
        let entry = if transport == Transport::Optional {
            EXPORT_TRY_CALL
        } else if direct_collection {
            EXPORT_CALL_VALUE
        } else {
            EXPORT_CALL
        };
        let call = format!(
            "{entry}({address}, {NEW} {wire_type}[] {{ {parameters} }}, {NEW} {OBJECT}[] {{ {arguments} }}, {reply}{result_class})"
        );
        if reply == format!("{EXPORT_SCALAR}.UNIT") {
            self.code.line(format!("{call};"));
        } else {
            self.code.line(format!("{RETURN} {call};"));
        }
        self.code.close("");
    }

    /// Build a wire description from the declared positional record fields,
    /// not from erased Java types. Recursive records need separate native layouts,
    /// so reject them rather than inventing bytes.
    pub(crate) fn export_type(&self, t: &Written, visiting: &mut Vec<String>) -> Option<String> {
        if let Some(kind) = scalar(t) {
            return Some(format!("{EXPORT_SCALAR}.{kind}"));
        }
        if let Some(result) = self.export_result(t) {
            return Some(result);
        }
        if let Some(collection) = self.collection_value_in(t, visiting, true) {
            return Some(collection);
        }
        if self.verified_record(t).is_some() {
            return self.verified_record_value(t, visiting);
        }
        if self.verified_enum(t).is_some() {
            return self.verified_enum_value(t, visiting);
        }
        match &t.kind {
            TypeKind::Nullable(item)
                if !matches!(item.kind, TypeKind::Nullable(_)) && scalar(item) != Some("UNIT") =>
            {
                let item = self.export_type(item, visiting)?;
                Some(format!("{NEW} {EXPORT_OPTIONAL}({item})"))
            }
            TypeKind::Array { item, rank: 1 } => {
                let layout = self.export_type(item, visiting)?;
                let record = matches!(&item.kind, TypeKind::Path { path, args }
                    if path.len() == 1 && args.is_empty()
                        && self.index.kind(&(path[0].text.clone(), 0)) == Some(crate::index::Kind::Record));
                if scalar(item).is_none_or(|kind| kind == "UNIT") && !record {
                    return None;
                }
                let class = self.written(item, false);
                Some(format!(
                    "{NEW} {EXPORT_ARRAY}({class}{CLASS_LITERAL}, {layout})"
                ))
            }
            TypeKind::Path { path, args } if path.len() == 1 && args.is_empty() => {
                let name = &path[0].text;
                let key = (name.clone(), 0);
                if visiting.contains(name)
                    || self.index.kind(&key) != Some(crate::index::Kind::Record)
                    || self.index.record_components(&key).len()
                        != self.index.record_params(&key).len()
                {
                    return None;
                }
                visiting.push(name.clone());
                let fields = self
                    .index
                    .record_types(name)
                    .iter()
                    .map(|field| self.export_type(field, visiting))
                    .collect::<Option<Vec<_>>>();
                visiting.pop();
                let fields = fields?;
                let class = self.written(t, true);
                let mut arguments = vec![format!("{class}{CLASS_LITERAL}")];
                arguments.extend(fields);
                Some(format!("{NEW} {EXPORT_RECORD}({})", arguments.join(", ")))
            }
            _ => None,
        }
    }
    /// One recursive typed description for all supported concrete collection values.
    /// No erased class literals for generic lists or dictionaries.
    fn collection_value(&self, t: &Written) -> Option<String> {
        self.collection_value_in(t, &mut Vec::new(), true)
    }

    fn collection_value_in(
        &self,
        t: &Written,
        visiting: &mut Vec<String>,
        positional: bool,
    ) -> Option<String> {
        use yog_script_ids::system::{DICTIONARY, LIST};
        if let TypeKind::Nullable(item) = &t.kind {
            return Some(format!(
                "{EXPORT_VALUE}.optional({})",
                self.collection_value_in(item, visiting, positional)?
            ));
        }
        let TypeKind::Path { path, args } = &t.kind else {
            return None;
        };
        let name = &path.last()?.text;
        if path.len() != 1
            && !matches!(path.as_slice(), [system, collections, generic, _]
                if system.text == "System" && collections.text == "Collections" && generic.text == "Generic")
        {
            return None;
        }
        let entry = self.index.place(name, args.len());
        let (factory, item) = match (name.as_str(), args.as_slice()) {
            (LIST, [item]) if entry == "dev.yog.script.collections.generic.List" => ("list", item),
            (DICTIONARY, [key, item])
                if entry == "dev.yog.script.collections.generic.Dictionary"
                    && scalar(key) == Some("STRING") =>
            {
                ("map", item)
            }
            _ => return None,
        };
        Some(format!(
            "{EXPORT_VALUE}.{factory}({})",
            self.recursive_value_in(item, visiting, positional && factory == "list")?
        ))
    }

    fn recursive_value(&self, t: &Written) -> Option<String> {
        self.recursive_value_in(t, &mut Vec::new(), false)
    }

    fn recursive_value_in(
        &self,
        t: &Written,
        visiting: &mut Vec<String>,
        positional: bool,
    ) -> Option<String> {
        if let Some(kind) = scalar(t) {
            let class = self.written(t, true);
            return Some(format!(
                "{EXPORT_VALUE}.scalar({EXPORT_SCALAR}.{kind}, {class}{CLASS_LITERAL})"
            ));
        }
        if let TypeKind::Nullable(item) = &t.kind {
            if matches!(item.kind, TypeKind::Nullable(_)) || scalar(item) == Some("UNIT") {
                return None;
            }
            return Some(format!(
                "{EXPORT_VALUE}.optional({})",
                self.recursive_value_in(item, visiting, positional)?
            ));
        }
        if self.verified_record(t).is_some() {
            return self.verified_record_value(t, visiting);
        }
        if self.verified_enum(t).is_some() {
            return self.verified_enum_value(t, visiting);
        }
        if positional
            && matches!(&t.kind, TypeKind::Path { path, args }
                if path.len() == 1 && args.is_empty()
                    && self.index.kind(&(path[0].text.clone(), 0)) == Some(crate::index::Kind::Record))
        {
            let layout = self.export_type(t, visiting)?;
            return Some(format!(
                "{EXPORT_VALUE}.positional({}{CLASS_LITERAL}, {layout})",
                self.written(t, true)
            ));
        }
        self.collection_value_in(t, visiting, positional)
    }

    fn verified_record(&self, t: &Written) -> Option<&yog_codegen_ys::interop::RecordBinding> {
        let TypeKind::Path { path, args } = &t.kind else {
            return None;
        };
        let [name] = path.as_slice() else { return None };
        if !args.is_empty() {
            return None;
        }
        self.verified_records.iter().find(|r| r.name == name.text)
    }

    fn verified_enum(&self, t: &Written) -> Option<&yog_codegen_ys::interop::EnumBinding> {
        let TypeKind::Path { path, args } = &t.kind else {
            return None;
        };
        let [name] = path.as_slice() else { return None };
        if !args.is_empty() {
            return None;
        }
        self.verified_enums.iter().find(|r| r.name == name.text)
    }

    /// The same checked declaration carries both the packed case index and
    /// the provider's original tag and payload keys. Constructor/accessor
    /// lambdas are generated from the actual checked case fields.
    fn verified_enum_value(&self, t: &Written, visiting: &mut Vec<String>) -> Option<String> {
        let binding = self.verified_enum(t)?;
        if visiting.contains(&binding.name)
            || self.index.kind(&(binding.name.clone(), 0)) != Some(crate::index::Kind::Enum)
        {
            return None;
        }
        visiting.push(binding.name.clone());
        let class = self.written(t, true);
        let cases = binding.variants.iter().map(|case| {
            let name = yog_codegen::pascal(&case.rust_name);
            let (names, types) = self.index.enum_case(&binding.name, &name)?;
            let name = Self::ident(&name);
            let key = self.code.str(&case.wire_name);
            if case.payload.is_none() {
                return names.is_empty().then(|| format!("{EXPORT_VALUE}.unitCase({key}, {class}.{name})"));
            }
            let (keys, required, flattened) = match case.payload.as_ref()? {
                EnumPayloadBinding::Named { fields } => {
                    if fields.len() != names.len() || fields.len() != types.len()
                        || !fields.iter().zip(names).zip(types).all(|((field, name), ty)| {
                            field.name == *name && field.range.is_none()
                                && (field.required || matches!(field.layout, RustLayout::Optional { .. }))
                                && self.matches_layout(ty, &field.layout)
                        }) { return None; }
                    (fields.iter().map(|f| self.code.str(&f.wire_name)).collect::<Vec<_>>(),
                     fields.iter().map(|f| f.required.to_string()).collect::<Vec<_>>(), false)
                }
                EnumPayloadBinding::Wrapped { layout, .. } => {
                    if names != ["Value"] || types.len() != 1 || !self.matches_layout(&types[0], layout) {
                        return None;
                    }
                    (vec![self.code.str("value")], vec!["true".into()], matches!(layout, RustLayout::Record { .. }))
                }
            };
            if names.is_empty() {
                return Some(format!("{EXPORT_VALUE}.unitCase({key}, {class}.{name})"));
            }
            let descriptors = types.iter().map(|ty| self.recursive_value_in(ty, visiting, false)).collect::<Option<Vec<_>>>()?;
            let variant = format!("{class}.{name}");
            let access = names.iter().map(|field| format!("(({variant})v).{}()", Self::ident(field))).collect::<Vec<_>>().join(", ");
            let args = names.iter().enumerate().map(|(i, _)| format!("{EXPORT_VALUE}.argument(a, {i})")).collect::<Vec<_>>().join(", ");
            let head = format!("{key}, v -> v instanceof {variant}, v -> new Object[] {{ {access} }}, a -> new {variant}({args})");
            if flattened {
                Some(format!("{EXPORT_VALUE}.<{class}>recordCase({head}, {})", descriptors.first()?))
            } else {
                Some(format!("{EXPORT_VALUE}.<{class}>namedCase({head}, new String[] {{ {} }}, new boolean[] {{ {} }}, {})", keys.join(", "), required.join(", "), descriptors.join(", ")))
            }
        }).collect::<Option<Vec<_>>>();
        visiting.pop();
        let tag = binding
            .tag
            .as_ref()
            .map_or_else(|| "null".into(), |tag| self.code.str(tag));
        Some(format!(
            "{EXPORT_VALUE}.enumeration({class}{CLASS_LITERAL}, {tag}, {})",
            cases?.join(", ")
        ))
    }

    /// Tagged records use the original provider's field keys, never Java
    /// reflection names or a guessed casing transformation. The same recursive
    /// descriptors also encode the positional form when a value is packed.
    fn verified_record_value(&self, t: &Written, visiting: &mut Vec<String>) -> Option<String> {
        let record = self.verified_record(t)?;
        let key = (record.name.clone(), 0);
        let params = self.index.record_params(&key);
        let types = self.index.record_types(&record.name);
        if visiting.contains(&record.name)
            || self.index.kind(&key) != Some(crate::index::Kind::Record)
            || params.len() != record.fields.len()
            || self.index.record_components(&key).len() != params.len()
            || types.len() != params.len()
            || !record
                .fields
                .iter()
                .zip(params)
                .zip(types)
                .all(|((field, name), ty)| {
                    field.name == *name
                        && field.range.is_none()
                        && (field.required || matches!(field.layout, RustLayout::Optional { .. }))
                        && self.matches_layout(ty, &field.layout)
                })
        {
            return None;
        }
        visiting.push(record.name.clone());
        let descriptors = types
            .iter()
            .map(|field| self.recursive_value_in(field, visiting, false))
            .collect::<Option<Vec<_>>>();
        visiting.pop();
        let descriptors = descriptors?;
        let keys = record
            .fields
            .iter()
            .map(|f| self.code.str(&f.wire_name))
            .collect::<Vec<_>>()
            .join(", ");
        let required = record
            .fields
            .iter()
            .map(|f| f.required.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let mut args = vec![
            format!("{}{CLASS_LITERAL}", self.written(t, true)),
            format!("new String[] {{ {keys} }}"),
            format!("new boolean[] {{ {required} }}"),
        ];
        args.extend(descriptors);
        Some(format!("{EXPORT_VALUE}.record({})", args.join(", ")))
    }

    fn matches_layout(&self, t: &Written, layout: &RustLayout) -> bool {
        use yog_script_ids::system::{DICTIONARY, LIST};
        match (layout, &t.kind) {
            (RustLayout::Scalar { scalar: kind }, _) => scalar(t).is_some_and(|name| {
                name == match kind {
                    RustScalar::Unit => "UNIT",
                    RustScalar::Bool => "BOOL",
                    RustScalar::I8 => "I8",
                    RustScalar::I16 => "I16",
                    RustScalar::I32 => "I32",
                    RustScalar::I64 => "I64",
                    RustScalar::U8 => "U8",
                    RustScalar::U16 => "U16",
                    RustScalar::U32 => "U32",
                    RustScalar::U64 => "U64",
                    RustScalar::F32 => "F32",
                    RustScalar::F64 => "F64",
                    RustScalar::String => "STRING",
                    RustScalar::Isize | RustScalar::Usize => "",
                }
            }),
            (RustLayout::Optional { of }, TypeKind::Nullable(item)) => {
                self.matches_layout(item, of)
            }
            (RustLayout::List { of }, TypeKind::Path { path, args }) => {
                matches!(args.as_slice(), [item] if path.last().is_some_and(|name| name.text == LIST) && self.index.place(LIST, 1) == "dev.yog.script.collections.generic.List" && self.matches_layout(item, of))
            }
            (RustLayout::Map { of }, TypeKind::Path { path, args }) => {
                matches!(args.as_slice(), [key, item] if path.last().is_some_and(|name| name.text == DICTIONARY) && self.index.place(DICTIONARY, 2) == "dev.yog.script.collections.generic.Dictionary" && scalar(key) == Some("STRING") && self.matches_layout(item, of))
            }
            (RustLayout::Record { name, .. }, _) => self
                .verified_record(t)
                .is_some_and(|r| r.wire_name == *name),
            (RustLayout::UnitEnum { name, .. }, _) => self
                .verified_enum(t)
                .is_some_and(|r| r.wire_name == *name && r.tag.is_none()),
            (RustLayout::TaggedEnum { name, tag, .. }, _) => self
                .verified_enum(t)
                .is_some_and(|r| r.wire_name == *name && r.tag.as_ref() == Some(tag)),
            _ => false,
        }
    }

    /// A decoder carries the generic Java return type without erasure.
    pub(crate) fn typed_reply(&self, t: &Written) -> bool {
        self.export_result(t).is_some() || self.collection_value(t).is_some()
    }

    /// The intrinsic Result maps to Substrate Data's tagged singleton map.
    /// Use the resolved library type, not a user-defined enum with this name.
    fn export_result(&self, t: &Written) -> Option<String> {
        let TypeKind::Path { path, args } = &t.kind else {
            return None;
        };
        let [ok, error] = args.as_slice() else {
            return None;
        };
        if !matches!(path.as_slice(), [name] if name.text == yog_script_ids::system::RESULT)
            && !matches!(path.as_slice(), [root, name] if root.text == yog_script_ids::system::ROOT && name.text == yog_script_ids::system::RESULT)
        {
            return None;
        }
        if self.index.place(yog_script_ids::system::RESULT, 2) != RESULT_CLASS {
            return None;
        }
        let (Some((ok_kind, nullable_ok)), Some((error_kind, nullable_error))) =
            (result_scalar(ok), result_scalar(error))
        else {
            return Some(format!(
                "{EXPORT_RESULT}.of({}, {})",
                self.recursive_value(ok)?,
                self.recursive_value(error)?
            ));
        };
        let ok_class = self.written(ok, true);
        let error_class = self.written(error, true);
        let nullable = if nullable_ok || nullable_error {
            format!(", {nullable_ok}, {nullable_error}")
        } else {
            String::new()
        };
        Some(format!(
            "{NEW} {EXPORT_RESULT}<>({EXPORT_SCALAR}.{ok_kind}, {ok_class}{CLASS_LITERAL}, {EXPORT_SCALAR}.{error_kind}, {error_class}{CLASS_LITERAL}{nullable})"
        ))
    }
}

/// Tagged result components can distinguish a nullable scalar from a
/// nullable transport Result; unit and nested nulls remain ambiguous.
fn result_scalar(written: &Written) -> Option<(&'static str, bool)> {
    match &written.kind {
        TypeKind::Nullable(item) => {
            let kind = scalar(item)?;
            (kind != "UNIT").then_some((kind, true))
        }
        _ => scalar(written).map(|kind| (kind, false)),
    }
}

/// Scalars use the original source widths, not erased Java classes.
pub(crate) fn scalar(written: &Written) -> Option<&'static str> {
    let TypeKind::Path { path, args } = &written.kind else {
        return None;
    };
    if !args.is_empty()
        || (path.len() > 1 && (path.len() != 2 || path[0].text != yog_script_ids::system::ROOT))
    {
        return None;
    }
    let name = &path.last()?.text;
    Some(match builtin_type(name).or_else(|| system_type(name))? {
        Type::I8 => "I8",
        Type::I16 => "I16",
        Type::I32 => "I32",
        Type::I64 => "I64",
        Type::U8 => "U8",
        Type::U16 => "U16",
        Type::U32 => "U32",
        Type::U64 => "U64",
        Type::F32 => "F32",
        Type::F64 => "F64",
        Type::Bool => "BOOL",
        Type::String => "STRING",
        Type::Void => "UNIT",
        _ => return None,
    })
}
