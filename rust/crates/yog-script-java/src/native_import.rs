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
        EXPORT_ARRAY, EXPORT_CALL, EXPORT_OPTIONAL, EXPORT_RECORD, EXPORT_SCALAR, EXPORT_TYPE,
        OBJECT,
    },
};

use crate::Gen;

impl Gen<'_> {
    /// An extern [Import] call, emitted with explicit native wire types.
    pub(crate) fn native_import(&mut self, method: &Method, head: &str, address: &str) {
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
        let reply = method.ret.as_ref().map_or_else(
            || Some(format!("{EXPORT_SCALAR}.UNIT")),
            |t| self.export_type(t, &mut Vec::new()),
        );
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
        let call = format!(
            "{EXPORT_CALL}({address}, {NEW} {wire_type}[] {{ {parameters} }}, {NEW} {OBJECT}[] {{ {arguments} }}, {reply}, {class}{CLASS_LITERAL})"
        );
        if reply == format!("{EXPORT_SCALAR}.UNIT") {
            self.code.line(format!("{call};"));
        } else {
            self.code.line(format!("{RETURN} {call};"));
        }
        self.code.close("");
    }

    /// Build a wire description from the declared positional record fields,
    /// not from erased Java types. Recursive records and numeric arrays need
    /// separate native layouts, so reject them rather than inventing bytes.
    fn export_type(&self, t: &Written, visiting: &mut Vec<String>) -> Option<String> {
        if let Some(kind) = scalar(t) {
            return Some(format!("{EXPORT_SCALAR}.{kind}"));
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
                if scalar(item) != Some("STRING") && !record {
                    return None;
                }
                let class = self.written(item, true);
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
}

/// Scalars use the original source widths, not erased Java classes.
fn scalar(written: &Written) -> Option<&'static str> {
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
