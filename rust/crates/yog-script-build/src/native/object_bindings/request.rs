//! A generated named wire record composed from independent argument codecs.
//! Local calls use the structural tuple, never the serialized record.
use std::fmt::Write;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct RequestField {
    pub(super) name: String,
    pub(super) local: String,
    pub(super) wire: String,
    pub(super) codec: String,
}

impl RequestField {
    pub(super) fn value(name: String, ty: String) -> Self {
        Self {
            name,
            local: ty.clone(),
            codec: format!("::yog_api::ValueArguments<{ty}>"),
            wire: ty,
        }
    }

    fn implementation(&self) -> String {
        format!("<{} as ::yog_api::ObjectArguments>", self.codec)
    }
}

pub(super) fn tuple(parts: impl Iterator<Item = String>) -> String {
    let parts = parts.collect::<Vec<_>>();
    if parts.is_empty() {
        "()".into()
    } else {
        format!("({},)", parts.join(", "))
    }
}

pub(super) fn render(code: &mut String, request: &str, fields: &[RequestField]) {
    let _ = writeln!(
        code,
        "#[derive(::yog_api::yog_data::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\nstruct {request} {{"
    );
    for (index, field) in fields.iter().enumerate() {
        let _ = writeln!(
            code,
            "    #[data(rename = {:?})]\n    arg_{index}: {},",
            field.name, field.wire,
        );
    }
    code.push_str("}\n");
    let local = tuple(fields.iter().map(|field| field.local.clone()));
    let pins = tuple(
        fields
            .iter()
            .map(|field| format!("{}::Pin", field.implementation())),
    );
    let _ = writeln!(
        code,
        "impl ::yog_api::ObjectArguments for {request} {{\n    type Local = {local};\n    type Wire = Self;\n    type Pin = {pins};"
    );
    render_valid(code, fields);
    render_encode(code, fields);
    render_decode(code, fields);
    code.push_str("}\n");
}

fn render_valid(code: &mut String, fields: &[RequestField]) {
    let expression = fields
        .iter()
        .enumerate()
        .map(|(index, field)| format!("{}::valid(&value.{index})", field.implementation()))
        .collect::<Vec<_>>()
        .join(" && ");
    let (value, expression) = if fields.is_empty() {
        ("_value", "true")
    } else {
        ("value", expression.as_str())
    };
    let _ = writeln!(
        code,
        "    fn valid({value}: &Self::Local) -> bool {{ {expression} }}"
    );
}

fn render_encode(code: &mut String, fields: &[RequestField]) {
    let value = if fields.is_empty() { "_value" } else { "value" };
    let _ = writeln!(
        code,
        "    fn encode({value}: Self::Local) -> Option<(Self::Wire, Self::Pin)> {{"
    );
    let names = (0..fields.len()).map(|index| format!("arg_{index}"));
    if !fields.is_empty() {
        let _ = writeln!(code, "        let {} = value;", tuple(names.clone()));
    }
    for (index, field) in fields.iter().enumerate() {
        let _ = writeln!(
            code,
            "        let (arg_{index}, pin_{index}) = {}::encode(arg_{index})?;",
            field.implementation()
        );
    }
    let names = names.collect::<Vec<_>>().join(", ");
    let pins = tuple((0..fields.len()).map(|index| format!("pin_{index}")));
    let _ = writeln!(code, "        Some((Self {{ {names} }}, {pins}))\n    }}");
}

fn render_decode(code: &mut String, fields: &[RequestField]) {
    let value = if fields.is_empty() { "_value" } else { "value" };
    let _ = writeln!(
        code,
        "    fn decode({value}: Self::Wire) -> Option<Self::Local> {{"
    );
    for (index, field) in fields.iter().enumerate() {
        let _ = writeln!(
            code,
            "        let arg_{index} = {}::decode(value.arg_{index})?;",
            field.implementation()
        );
    }
    let local = tuple((0..fields.len()).map(|index| format!("arg_{index}")));
    let _ = writeln!(code, "        Some({local})\n    }}");
}

#[cfg(test)]
mod tests;
