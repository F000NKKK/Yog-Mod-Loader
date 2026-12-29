//! Borrowed requests and owned replies for verified Rust import metadata. The packed request
//! and tagged Result retain the provider's actual Schema keys and types.
use std::fmt::Write as _;
use yog_codegen_ys::interop::{
    FieldBinding, GeneratedImport, ImportMetadata, ResultBinding, RustLayout, RustScalar,
};

use super::Result;

/// One generated adapter; the checked declaration and native wire code share
/// the same metadata. A later source lowering step binds calls to this module.
pub struct NativeImportPlan {
    pub generated: GeneratedImport,
    pub rust: String,
}

impl NativeImportPlan {
    pub fn from_metadata(
        metadata: &ImportMetadata,
        address: &str,
        class: &str,
        optional_transport: bool,
    ) -> Result<Self> {
        let generated =
            GeneratedImport::from_metadata(metadata, address, class, optional_transport)?;
        let rust = Renderer(&generated.binding).render()?;
        Ok(Self { generated, rust })
    }
}

struct Renderer<'a>(&'a ResultBinding);

#[derive(Clone, Copy)]
enum TextStorage {
    Generic,
    Borrowed,
    Owned,
}

fn contains_text(layout: &RustLayout) -> bool {
    match layout {
        RustLayout::Scalar { scalar } => *scalar == RustScalar::String,
        RustLayout::Optional { of } | RustLayout::List { of } => contains_text(of),
        RustLayout::Record { fields, .. } => {
            fields.iter().any(|field| contains_text(&field.layout))
        }
    }
}

impl TextStorage {
    fn name(self) -> &'static str {
        match self {
            Self::Generic => "Text",
            Self::Borrowed => "::std::borrow::Cow<'_, str>",
            Self::Owned => "::std::string::String",
        }
    }
}

impl Renderer<'_> {
    fn render(&self) -> Result<String> {
        let binding = self.0;
        // The current strict record Result decoder supports an owned named
        // record (optionally absent) or scalar success, and a scalar error.
        if !matches!(binding.error_layout, RustLayout::Scalar { .. }) {
            return Err("native compound Result error is not supported".into());
        }
        let payload = match &binding.success_layout {
            RustLayout::Optional { of } => of.as_ref(),
            value => value,
        };
        let call = match payload {
            RustLayout::Record { .. } => "call_export_record_result",
            RustLayout::Scalar { .. } => "call_export_result",
            _ => return Err("native compound Result root must be a named record".into()),
        };
        let success = self.ty(&binding.success_layout, TextStorage::Owned)?;
        let error = self.ty(&binding.error_layout, TextStorage::Owned)?;
        let mut source = String::new();
        for record in &binding.records {
            self.record(
                &mut source,
                &self.record_name(&record.wire_name)?,
                &record.fields,
            )?;
        }
        if binding.parameters.len() != 1 {
            self.record(&mut source, "YogImportRequest", &binding.parameters)?;
        }
        let parameters = binding
            .parameters
            .iter()
            .enumerate()
            .map(|(i, field)| {
                Ok(format!(
                    "part_{i}: {}",
                    self.ty(&field.layout, TextStorage::Borrowed)?
                ))
            })
            .collect::<Result<Vec<_>>>()?
            .join(", ");
        let request = if binding.parameters.len() == 1 {
            "part_0".into()
        } else {
            let fields = (0..binding.parameters.len())
                .map(|i| format!("part_{i}"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("YogImportRequest {{ {fields} }}")
        };
        let reply = format!("::std::result::Result<{success}, {error}>");
        let (reply, required) = if binding.optional_transport {
            (format!("::std::option::Option<{reply}>"), String::new())
        } else {
            (
                reply,
                format!(
                    ".expect({:?})",
                    format!("Native export {} unavailable or invalid", binding.address)
                ),
            )
        };
        let (mod_id, symbol) = yog_ids::split(&binding.address);
        writeln!(source, "pub fn invoke({parameters}) -> {reply} {{\n    ::yog_api::{call}::<_, {success}, {error}>({mod_id:?}, {symbol:?}, &{request}){required}\n}}").unwrap();
        Ok(source)
    }

    fn record(&self, source: &mut String, name: &str, fields: &[FieldBinding]) -> Result<()> {
        let generic = if fields.iter().any(|field| contains_text(&field.layout)) {
            "<Text: ::yog_api::yog_data::Schema>"
        } else {
            ""
        };
        writeln!(source, "#[derive(::yog_api::yog_data::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\npub struct {name}{generic} {{").unwrap();
        for (i, field) in fields.iter().enumerate() {
            // Do not guess provider defaults or numeric ranges not yet
            // represented by the native schema emitter.
            let optional = matches!(field.layout, RustLayout::Optional { .. });
            if field.range.is_some() || field.required == optional {
                return Err("native wire field has unsupported provider constraints".into());
            }
            let default = if field.required { "" } else { ", default" };
            let ty = self.ty(&field.layout, TextStorage::Generic)?;
            writeln!(
                source,
                "    #[data(rename = {:?}{default})]\n    pub part_{i}: {ty},",
                field.wire_name
            )
            .unwrap();
        }
        source.push_str("}\n");
        Ok(())
    }

    fn record_name(&self, wire_name: &str) -> Result<String> {
        let mut records = self
            .0
            .records
            .iter()
            .enumerate()
            .filter(|(_, record)| record.wire_name == wire_name);
        let (index, _) = records
            .next()
            .ok_or("missing verified native wire record")?;
        if records.next().is_some() {
            return Err("ambiguous verified native wire record".into());
        }
        Ok(format!("YogImportWire{index}"))
    }

    fn ty(&self, layout: &RustLayout, text: TextStorage) -> Result<String> {
        match layout {
            RustLayout::Optional { of } => {
                Ok(format!("::std::option::Option<{}>", self.ty(of, text)?))
            }
            RustLayout::List { of } => Ok(format!("::std::vec::Vec<{}>", self.ty(of, text)?)),
            RustLayout::Record { name, .. } => {
                let name = self.record_name(name)?;
                Ok(if contains_text(layout) {
                    format!("{name}<{}>", text.name())
                } else {
                    name
                })
            }
            RustLayout::Scalar { scalar } => Ok(match scalar {
                RustScalar::Unit => "()",
                RustScalar::Bool => "bool",
                RustScalar::I8 => "i8",
                RustScalar::I16 => "i16",
                RustScalar::I32 => "i32",
                RustScalar::I64 => "i64",
                RustScalar::U8 => "u8",
                RustScalar::U16 => "u16",
                RustScalar::U32 => "u32",
                RustScalar::U64 => "u64",
                RustScalar::F32 => "f32",
                RustScalar::F64 => "f64",
                RustScalar::String => text.name(),
                RustScalar::Usize | RustScalar::Isize => {
                    return Err("target-dependent native wire scalar".into());
                }
            }
            .into()),
        }
    }
}

#[cfg(test)]
mod tests;
