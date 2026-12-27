//! A Rust export carries one argument directly, or a zero/multi-field record.
//! Scalar signatures preserve unsigned widths despite Java's erased boxing.

use yog_script_analyze::{
    Type,
    ast::{Method, Type as Written, TypeKind},
    builtin_type, system_type,
};
use yog_script_ids::{
    java::{CLASS_LITERAL, NEW, RETURN},
    jvm::{EXPORT_CALL, EXPORT_SCALAR, OBJECT},
};

use crate::Gen;

impl Gen<'_> {
    /// An extern [Import] call, emitted with the original scalar wire types.
    pub(crate) fn native_import(&mut self, method: &Method, head: &str, address: &str) {
        let Some(parameters) = method
            .params
            .iter()
            .map(|p| scalar(&p.ty))
            .collect::<Option<Vec<_>>>()
        else {
            return self.not_yet("a non-scalar Rust export import", method.name.span);
        };
        let reply = method.ret.as_ref().map_or(Some("UNIT"), scalar);
        let Some(reply) = reply else {
            return self.not_yet("a non-scalar Rust export reply", method.name.span);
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
        let parameters = parameters
            .iter()
            .map(|kind| format!("{EXPORT_SCALAR}.{kind}"))
            .collect::<Vec<_>>()
            .join(", ");
        let address = self.code.str(address);

        self.code.open(head);
        let call = format!(
            "{EXPORT_CALL}({address}, {NEW} {EXPORT_SCALAR}[] {{ {parameters} }}, {NEW} {OBJECT}[] {{ {arguments} }}, {EXPORT_SCALAR}.{reply}, {class}{CLASS_LITERAL})"
        );
        if reply == "UNIT" {
            self.code.line(format!("{call};"));
        } else {
            self.code.line(format!("{RETURN} {call};"));
        }
        self.code.close("");
    }
}

/// Keep this initial bridge exact: generic/record/array/option/result
/// signatures require their own typed descriptor lowering, not erased casts.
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
