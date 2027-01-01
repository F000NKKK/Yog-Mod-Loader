//! A generated named wire record composed from independent argument codecs.
//! Local calls use the structural tuple, never the serialized record.
use std::fmt::Write;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct RequestField {
    pub(super) name: String,
    pub(super) codec: String,
    pub(super) live: Option<LiveField>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct LiveField {
    pub(super) identity: String,
    pub(super) trait_name: String,
    pub(super) accessor: String,
}

impl LiveField {
    fn marker(&self) -> String {
        super::encoded_name("__YogArgumentContract", &self.identity)
    }

    pub(super) fn render_marker(&self, code: &mut String) {
        let marker = self.marker();
        let identity = &self.identity;
        let _ = writeln!(
            code,
            "struct {marker};\nimpl ::yog_api::ObjectContract for {marker} {{ const ID: &'static str = {identity:?}; }}"
        );
    }
}

impl RequestField {
    pub(super) fn value(name: String, ty: String) -> Self {
        Self {
            name,
            codec: format!("::yog_api::ValueArguments<{ty}>"),
            live: None,
        }
    }

    pub(super) fn live(
        name: String,
        identity: String,
        trait_name: String,
        accessor: String,
    ) -> Self {
        let live = LiveField {
            identity,
            trait_name,
            accessor,
        };
        Self {
            name,
            codec: format!("::yog_api::LiveArgument<{}>", live.marker()),
            live: Some(live),
        }
    }

    pub(super) fn parameter_type(&self) -> String {
        match &self.live {
            Some(live) => format!("&dyn {}", live.trait_name),
            None => self.local_type(),
        }
    }

    pub(super) fn caller_argument(&self, index: usize) -> String {
        match &self.live {
            Some(live) => format!(
                "<dyn {}>::{}(arg_{index}).expect(\"object argument has no shared owner\").clone()",
                live.trait_name, live.accessor
            ),
            None => format!("arg_{index}"),
        }
    }

    /// Both representations are projections of the same codec, so a change
    /// to a recursively composed codec cannot leave a stale wire layout.
    pub(super) fn local_type(&self) -> String {
        format!("{}::Local", self.implementation())
    }

    fn wire_type(&self) -> String {
        format!("{}::Wire", self.implementation())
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
            field.name,
            field.wire_type(),
        );
    }
    code.push_str("}\n");
    let local = tuple(fields.iter().map(RequestField::local_type));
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
