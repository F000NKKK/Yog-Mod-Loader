//! A Rust export carries one argument directly, or a zero/multi-field record.
//! Scalar signatures preserve unsigned widths despite Java's erased boxing.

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
        if let Some(collection) = self.collection_value(t) {
            return Some(collection);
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
        use yog_script_ids::system::{DICTIONARY, LIST};
        if let TypeKind::Nullable(item) = &t.kind {
            return Some(format!(
                "{EXPORT_VALUE}.optional({})",
                self.collection_value(item)?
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
            self.recursive_value(item)?
        ))
    }

    fn recursive_value(&self, t: &Written) -> Option<String> {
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
                self.recursive_value(item)?
            ));
        }
        self.collection_value(t)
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
