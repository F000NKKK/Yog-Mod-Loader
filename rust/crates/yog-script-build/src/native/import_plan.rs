//! Borrowed requests and owned replies for verified Rust import metadata. The packed request
//! and tagged Result retain the provider's actual Schema keys and types.
use std::{collections::BTreeSet, fmt::Write as _};
use yog_codegen_ys::interop::{
    CollectionLayout, EnumBinding, EnumPayloadBinding, FieldBinding, GeneratedImport,
    ImportMetadata, RecordBinding, RequestBinding, ResultBinding, RustLayout, RustScalar,
    RustVariantLayout,
};

use super::Result;
use yog_data::schema::ShapeNode;

/// One generated adapter; the checked declaration and native wire code share
/// the same metadata. A later source lowering step binds calls to this module.
pub struct NativeImportPlan {
    pub generated: GeneratedImport,
    pub rust: String,
    pub(super) success_shape: ShapeNode,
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
        // `from_metadata` already verifies that this exact contract is unique.
        let success_shape = metadata
            .result_contracts
            .iter()
            .find(|contract| contract.address == address)
            .ok_or("missing verified reply schema")?
            .success
            .root
            .clone();
        let rust = Renderer::value(&generated.binding, RecordPlacement::Standalone)
            .render(&generated.binding, &success_shape)?;
        Ok(Self {
            generated,
            rust,
            success_shape,
        })
    }
}

/// Emit the ordinary export acquisition using the same exact request schema
/// as value imports. The SDK owns the resulting object; no lease is exposed.
pub(super) fn object_factory(
    provider: &str,
    result: &yog_codegen_ys::interop::ObjectResultContract,
    request: &RequestBinding,
    views: &std::collections::BTreeMap<String, String>,
    project: bool,
) -> Result<String> {
    if request.address != result.address {
        return Err("unmatched live object request".into());
    }
    let facade = views
        .get(&result.identity)
        .ok_or("missing checked native object result facade")?;
    let renderer = Renderer::request(
        request,
        if project {
            RecordPlacement::Project
        } else {
            RecordPlacement::Standalone
        },
    );
    let mut source = String::new();
    if !project {
        let mut typed_records = BTreeSet::new();
        collect_enum_records(&request.enums, &mut typed_records);
        for enumeration in &request.enums {
            renderer.enumeration(&mut source, &shared_enum_name(enumeration), enumeration)?;
        }
        for record in &request.records {
            renderer.record(
                &mut source,
                &renderer.record_name(&record.wire_name)?,
                &record.fields,
                typed_records.contains(record.wire_name.as_str()),
            )?;
        }
    }
    let (parameters, args) = renderer.request_source(&mut source, &request.parameters)?;
    let (_, symbol) = yog_ids::split(&result.address);
    let receive = format!(
        "::yog_api::RemoteObject::receive_export({provider:?}, {symbol:?}, {:?}, &{args})",
        result.identity
    );
    let convert = format!("super::{facade}::from_owner");
    let (reply, body) = if result.nullable {
        let receive = format!(
            "::yog_api::RemoteObject::receive_optional_export({provider:?}, {symbol:?}, {:?}, &{args})",
            result.identity
        );
        (
            format!("Option<Option<super::{facade}>>"),
            format!(
                "match {receive}? {{ Some(owner) => Some(Some({convert}(owner)?)), None => Some(None) }}"
            ),
        )
    } else {
        (
            format!("Option<super::{facade}>"),
            format!("{receive}.and_then({convert})"),
        )
    };
    writeln!(
        source,
        "pub fn invoke({parameters}) -> {reply} {{\n    {body}\n}}"
    )
    .unwrap();
    Ok(source)
}

/// Project declarations have already verified exact equality of every
/// occurrence of an authored record name. Keep one native carrier for that
/// contract while retaining each provider's distinct request envelope.
pub(super) fn project_adapters(
    plans: &[NativeImportPlan],
    used: &BTreeSet<usize>,
    local_records: &BTreeSet<(usize, String)>,
    carriers: &[Carriers<'_>],
    used_factories: &BTreeSet<usize>,
) -> Result<String> {
    let mut records = String::new();
    let mut seen = BTreeSet::new();
    let mut typed_records = BTreeSet::new();
    for &index in used {
        let layout = &plans[index].generated.binding.success_layout;
        if requires_typed_reply(layout) {
            collect_record_names(layout, &mut typed_records);
        }
    }
    let mut selected = used
        .iter()
        .copied()
        .chain(used_factories.iter().map(|index| plans.len() + index))
        .collect::<BTreeSet<_>>();
    for (index, _) in local_records {
        if carriers[*index].enums.iter().any(|e| e.tag.is_some()) {
            selected.insert(*index);
        }
    }
    for &index in &selected {
        collect_enum_records(carriers[index].enums, &mut typed_records);
    }
    for index in selected {
        let binding = carriers[index];
        let renderer = Renderer(binding, RecordPlacement::Project);
        for enumeration in binding.enums {
            if seen.insert(enumeration.name.clone()) {
                renderer.enumeration(&mut records, &shared_enum_name(enumeration), enumeration)?;
            }
        }
        for record in binding.records {
            if seen.insert(record.name.clone()) {
                renderer.record(
                    &mut records,
                    &shared_record_name(record),
                    &record.fields,
                    typed_records.contains(record.wire_name.as_str()),
                )?;
            }
        }
    }
    let mut adapters = String::new();
    for &index in used {
        let binding = &plans[index].generated.binding;
        let renderer = Renderer::value(binding, RecordPlacement::Project);
        let adapter = renderer.render(binding, &plans[index].success_shape)?;
        writeln!(
            adapters,
            "mod yog_verified_import_{index} {{\n{adapter}\n}}"
        )
        .unwrap();
    }
    for (index, name) in local_records {
        let binding = carriers[*index];
        let renderer = Renderer(binding, RecordPlacement::Project);
        if let Some(enumeration) = binding.enums.iter().find(|e| &e.name == name) {
            if seen.insert(name.clone()) {
                renderer.enumeration(&mut records, &shared_enum_name(enumeration), enumeration)?;
            }
            continue;
        }
        let record = binding
            .records
            .iter()
            .find(|r| &r.name == name)
            .ok_or("missing verified local record")?;
        renderer.record_tree(&mut records, &mut seen, record)?;
    }
    if records.is_empty() {
        Ok(adapters)
    } else {
        Ok(format!(
            "mod yog_verified_records {{\n{records}}}\n{adapters}"
        ))
    }
}

pub(super) fn shared_enum_name(enumeration: &EnumBinding) -> String {
    format!("YogImportWire{}", enumeration.name)
}

pub(super) fn shared_record_name(record: &RecordBinding) -> String {
    format!("YogImportWire{}", record.name)
}

/// Authored values, request arguments and replies all instantiate the same
/// recursive schema renderer. Ownership changes storage, not the wire type.
pub(super) fn owned_record_type(carrier: Carriers<'_>, record: &RecordBinding) -> Result<String> {
    Renderer(carrier, RecordPlacement::Authored).record_type(
        &format!("yog_verified_records::{}", shared_record_name(record)),
        &record.fields,
        TextStorage::Owned,
    )
}

pub(super) fn borrowed_record_type(
    carrier: Carriers<'_>,
    record: &RecordBinding,
) -> Result<String> {
    Renderer(carrier, RecordPlacement::Authored).record_type(
        &format!("yog_verified_records::{}", shared_record_name(record)),
        &record.fields,
        TextStorage::Borrowed,
    )
}

#[derive(Clone, Copy)]
enum RecordPlacement {
    Standalone,
    Project,
    Authored,
}

#[derive(Clone, Copy)]
enum RecordStorage {
    Carrier,
    Request,
}

/// Collection fields are parameterized by storage rather than creating a
/// second record type. The exact owned reply and borrowed request use the
/// same schema keys, including collections inside nested records.
fn contains_collection(layout: &RustLayout) -> bool {
    match layout {
        RustLayout::List { .. } | RustLayout::Map { .. } => true,
        RustLayout::Optional { of } => contains_collection(of),
        RustLayout::Tuple { items } => items.iter().any(|item| contains_collection(&item.layout)),
        RustLayout::Record { fields, .. } => fields
            .iter()
            .any(|field| contains_collection(&field.layout)),
        RustLayout::Scalar { .. } | RustLayout::UnitEnum { .. } | RustLayout::TaggedEnum { .. } => {
            false
        }
    }
}

fn field_slot(field: &FieldBinding, index: usize) -> Option<(String, bool)> {
    if let Some((collection, _, _, optional)) = field.collection_request() {
        let prefix = match collection {
            CollectionLayout::List => "List",
            CollectionLayout::Map => "Map",
        };
        Some((format!("{prefix}{index}"), optional))
    } else if contains_collection(&field.layout) {
        Some((format!("Field{index}"), false))
    } else {
        None
    }
}

fn generic_text(fields: &[FieldBinding]) -> bool {
    fields
        .iter()
        .enumerate()
        .any(|(i, field)| field_slot(field, i).is_none() && contains_text(&field.layout))
}

fn record_generics(fields: &[FieldBinding]) -> String {
    let mut generics = Vec::new();
    if generic_text(fields) {
        generics.push("Text: ::yog_api::yog_data::Schema".to_owned());
    }
    for (i, field) in fields.iter().enumerate() {
        if let Some((slot, optional_wrapper)) = field_slot(field, i) {
            // An optional nested record can be represented by one storage
            // generic containing the entire Option. Schema's default applies
            // to that generic, not to an explicit Option<Slot> wrapper.
            let default = if !field.required && !optional_wrapper {
                " + ::std::default::Default"
            } else {
                ""
            };
            generics.push(format!("{slot}: ::yog_api::yog_data::Schema{default}"));
        }
    }
    with_generics("", generics)
}

fn with_generics(name: &str, generics: Vec<String>) -> String {
    if generics.is_empty() {
        name.to_owned()
    } else {
        format!("{name}<{}>", generics.join(", "))
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Carriers<'a> {
    pub records: &'a [RecordBinding],
    pub enums: &'a [EnumBinding],
}

impl<'a> Carriers<'a> {
    pub(super) fn value(binding: &'a ResultBinding) -> Self {
        Self {
            records: &binding.records,
            enums: &binding.enums,
        }
    }

    pub(super) fn request(binding: &'a RequestBinding) -> Self {
        Self {
            records: &binding.records,
            enums: &binding.enums,
        }
    }
}

struct Renderer<'a>(Carriers<'a>, RecordPlacement);

impl<'a> Renderer<'a> {
    fn value(binding: &'a ResultBinding, placement: RecordPlacement) -> Self {
        Self(Carriers::value(binding), placement)
    }

    fn request(binding: &'a RequestBinding, placement: RecordPlacement) -> Self {
        Self(Carriers::request(binding), placement)
    }
}

#[derive(Clone, Copy)]
enum TextStorage {
    Generic,
    Borrowed,
    Owned,
}

fn contains_text(layout: &RustLayout) -> bool {
    match layout {
        RustLayout::Scalar { scalar } => *scalar == RustScalar::String,
        RustLayout::UnitEnum { .. } | RustLayout::TaggedEnum { .. } => false,
        RustLayout::Map { .. } => true,
        RustLayout::Optional { of } | RustLayout::List { of } => contains_text(of),
        RustLayout::Tuple { items } => items.iter().any(|item| contains_text(&item.layout)),
        RustLayout::Record { fields, .. } => {
            fields.iter().any(|field| contains_text(&field.layout))
        }
    }
}

fn requires_typed_reply(layout: &RustLayout) -> bool {
    match layout {
        RustLayout::Tuple { .. }
        | RustLayout::UnitEnum { .. }
        | RustLayout::Map { .. }
        | RustLayout::TaggedEnum { .. } => true,
        RustLayout::Optional { of } | RustLayout::List { of } => requires_typed_reply(of),
        RustLayout::Record { fields, .. } => fields
            .iter()
            .any(|field| requires_typed_reply(&field.layout)),
        RustLayout::Scalar { .. } => false,
    }
}

fn collect_record_names<'a>(layout: &'a RustLayout, names: &mut BTreeSet<&'a str>) {
    match layout {
        RustLayout::Record { name, fields } => {
            names.insert(name);
            for field in fields {
                collect_record_names(&field.layout, names);
            }
        }
        RustLayout::Optional { of } | RustLayout::List { of } | RustLayout::Map { of } => {
            collect_record_names(of, names)
        }
        RustLayout::Tuple { items } => {
            for item in items {
                collect_record_names(&item.layout, names);
            }
        }
        RustLayout::TaggedEnum { variants, .. } => {
            for case in variants {
                match &case.payload {
                    RustVariantLayout::Unit => {}
                    RustVariantLayout::Named { fields } => {
                        for field in fields {
                            collect_record_names(&field.layout, names);
                        }
                    }
                    RustVariantLayout::Wrapped { layout, .. } => {
                        collect_record_names(layout, names)
                    }
                }
            }
        }
        RustLayout::Scalar { .. } | RustLayout::UnitEnum { .. } => {}
    }
}

fn collect_enum_records<'a>(enums: &'a [EnumBinding], names: &mut BTreeSet<&'a str>) {
    for enumeration in enums {
        for case in &enumeration.variants {
            match &case.payload {
                None => {}
                Some(EnumPayloadBinding::Named { fields }) => {
                    for field in fields {
                        collect_record_names(&field.layout, names);
                    }
                }
                Some(EnumPayloadBinding::Wrapped { layout, .. }) => {
                    collect_record_names(layout, names)
                }
            }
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
    fn render(&self, binding: &ResultBinding, success_shape: &ShapeNode) -> Result<String> {
        // Compound replies retain their generated record/list Schema,
        // while errors still use the checked scalar decoder.
        if !matches!(binding.error_layout, RustLayout::Scalar { .. }) {
            return Err("native compound Result error is not supported".into());
        }
        let payload = match &binding.success_layout {
            RustLayout::Optional { of } => of.as_ref(),
            value => value,
        };
        let shape = match success_shape {
            ShapeNode::Optional { of } => of.as_ref(),
            value => value,
        };
        let call = if requires_typed_reply(&binding.success_layout) {
            "call_export_result"
        } else {
            match payload {
                RustLayout::Record { .. } => "call_export_record_result",
                RustLayout::Scalar { .. } | RustLayout::UnitEnum { .. } => "call_export_result",
                RustLayout::List { .. } if matches!(shape, ShapeNode::List { .. }) => {
                    "call_export_list_result"
                }
                _ => {
                    return Err("native compound Result root must be a named record or list".into());
                }
            }
        };
        let success = self.ty(&binding.success_layout, TextStorage::Owned)?;
        let error = self.ty(&binding.error_layout, TextStorage::Owned)?;
        let mut source = String::new();
        if matches!(self.1, RecordPlacement::Standalone) {
            let mut typed_records = BTreeSet::new();
            if requires_typed_reply(&binding.success_layout) {
                collect_record_names(&binding.success_layout, &mut typed_records);
            }
            collect_enum_records(&binding.enums, &mut typed_records);
            for enumeration in &binding.enums {
                self.enumeration(&mut source, &shared_enum_name(enumeration), enumeration)?;
            }
            for record in &binding.records {
                self.record(
                    &mut source,
                    &self.record_name(&record.wire_name)?,
                    &record.fields,
                    typed_records.contains(record.wire_name.as_str()),
                )?;
            }
        }
        let (parameters, request) = self.request_source(&mut source, &binding.parameters)?;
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

    fn request_source(
        &self,
        source: &mut String,
        fields: &[FieldBinding],
    ) -> Result<(String, String)> {
        if fields.len() != 1 {
            self.request_record(source, fields)?;
        }
        let parameters = fields
            .iter()
            .enumerate()
            .map(|(i, field)| Ok(format!("part_{i}: {}", self.request_type(field)?)))
            .collect::<Result<Vec<_>>>()?
            .join(", ");
        let request = if fields.len() == 1 {
            "part_0".into()
        } else {
            let fields = (0..fields.len())
                .map(|i| format!("part_{i}"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("YogImportRequest {{ {fields} }}")
        };
        Ok((parameters, request))
    }

    fn record_tree(
        &self,
        source: &mut String,
        seen: &mut BTreeSet<String>,
        record: &RecordBinding,
    ) -> Result<()> {
        if !seen.insert(record.name.clone()) {
            return Ok(());
        }
        self.record(source, &shared_record_name(record), &record.fields, false)?;
        for field in &record.fields {
            self.record_dependencies(source, seen, &field.layout)?;
        }
        Ok(())
    }

    fn record_dependencies(
        &self,
        source: &mut String,
        seen: &mut BTreeSet<String>,
        layout: &RustLayout,
    ) -> Result<()> {
        match layout {
            RustLayout::Record { name, .. } => {
                let record = self
                    .0
                    .records
                    .iter()
                    .find(|r| &r.wire_name == name)
                    .ok_or("missing verified nested record")?;
                self.record_tree(source, seen, record)
            }
            RustLayout::Optional { of } | RustLayout::List { of } | RustLayout::Map { of } => {
                self.record_dependencies(source, seen, of)
            }
            RustLayout::UnitEnum { name, .. } | RustLayout::TaggedEnum { name, .. } => {
                let enumeration = self
                    .0
                    .enums
                    .iter()
                    .find(|e| &e.wire_name == name)
                    .ok_or("missing verified nested enum")?;
                if seen.insert(enumeration.name.clone()) {
                    self.enumeration(source, &shared_enum_name(enumeration), enumeration)?;
                }
                Ok(())
            }
            RustLayout::Scalar { .. } => Ok(()),
            RustLayout::Tuple { items } => {
                for item in items {
                    self.record_dependencies(source, seen, &item.layout)?;
                }
                Ok(())
            }
        }
    }

    fn request_type(&self, field: &FieldBinding) -> Result<String> {
        if let Some((collection, element, _, optional)) = field.collection_request() {
            let loan = self.collection_type(collection, element, TextStorage::Borrowed)?;
            return Ok(if optional {
                format!("::std::option::Option<{loan}>")
            } else {
                loan
            });
        }
        self.ty(&field.layout, TextStorage::Borrowed)
    }

    fn request_record(&self, source: &mut String, fields: &[FieldBinding]) -> Result<()> {
        self.render_record(
            source,
            "YogImportRequest",
            fields,
            RecordStorage::Request,
            false,
        )
    }

    fn record(
        &self,
        source: &mut String,
        name: &str,
        fields: &[FieldBinding],
        typed_reply: bool,
    ) -> Result<()> {
        self.render_record(source, name, fields, RecordStorage::Carrier, typed_reply)
    }

    fn render_record(
        &self,
        source: &mut String,
        name: &str,
        fields: &[FieldBinding],
        storage: RecordStorage,
        typed_reply: bool,
    ) -> Result<()> {
        let generic = record_generics(fields);
        let clone = match storage {
            RecordStorage::Carrier => ", Clone",
            RecordStorage::Request => "",
        };
        writeln!(source, "#[derive(::yog_api::yog_data::Schema{clone})]\n#[data(crate = \"::yog_api::yog_data\")]\npub struct {name}{generic} {{").unwrap();
        for (i, field) in fields.iter().enumerate() {
            // Do not guess provider defaults or numeric ranges not yet
            // represented by the native schema emitter.
            let optional = matches!(field.layout, RustLayout::Optional { .. });
            if field.range.is_some() || field.required == optional {
                return Err("native wire field has unsupported provider constraints".into());
            }
            let default = if field.required { "" } else { ", default" };
            let ty = if let Some((slot, optional)) = field_slot(field, i) {
                if optional {
                    format!("::std::option::Option<{slot}>")
                } else {
                    slot
                }
            } else {
                self.ty(&field.layout, TextStorage::Generic)?
            };
            writeln!(
                source,
                "    #[data(rename = {:?}{default})]\n    pub part_{i}: {ty},",
                field.wire_name
            )
            .unwrap();
        }
        source.push_str("}\n");
        if typed_reply {
            let owned = self.record_type(name, fields, TextStorage::Owned)?;
            writeln!(source, "impl ::yog_api::ExportResultValue for {owned} {{\n    fn canonical(value: &::yog_api::yog_data::ValueRef<'_>) -> bool {{\n        ::yog_api::canonical_export_record::<Self>(value, &[").unwrap();
            for field in fields {
                let ty = self.ty(&field.layout, TextStorage::Owned)?;
                writeln!(
                    source,
                    "            <{ty} as ::yog_api::ExportResultValue>::canonical,"
                )
                .unwrap();
            }
            source.push_str("        ])\n    }\n}\n");
        }

        Ok(())
    }

    fn enumeration(
        &self,
        source: &mut String,
        name: &str,
        enumeration: &EnumBinding,
    ) -> Result<()> {
        if let Some(tag) = &enumeration.tag {
            return self.tagged_enumeration(source, name, tag, enumeration);
        }
        writeln!(source, "#[derive(Debug, Clone, Copy, PartialEq, Eq, ::yog_api::yog_data::Schema)]\n#[data(crate = \"::yog_api::yog_data\")]\npub enum {name} {{").unwrap();
        for (index, variant) in enumeration.variants.iter().enumerate() {
            writeln!(
                source,
                "    #[data(rename = {:?})]\n    Case{index},",
                variant.wire_name
            )
            .unwrap();
        }
        source.push_str("}\n");
        let keys = enumeration
            .variants
            .iter()
            .map(|variant| format!("{:?}", variant.wire_name))
            .collect::<Vec<_>>()
            .join(" | ");
        writeln!(source, "impl ::yog_api::ExportResultValue for {name} {{\n    fn canonical(value: &::yog_api::yog_data::ValueRef<'_>) -> bool {{\n        matches!(value, ::yog_api::yog_data::ValueRef::Str(text) if matches!(*text, {keys}))\n    }}\n}}").unwrap();
        Ok(())
    }

    fn tagged_enumeration(
        &self,
        source: &mut String,
        name: &str,
        tag: &str,
        enumeration: &EnumBinding,
    ) -> Result<()> {
        // Use the ordinary owned carrier for a finite sum type. Nested
        // records use their already checked shared types, not duplicate
        // layouts or a dynamic object envelope.
        writeln!(source, "#[derive(Clone, ::yog_api::yog_data::Schema)]\n#[data(crate = \"::yog_api::yog_data\", tag = {tag:?})]\npub enum {name} {{").unwrap();
        let mut validators = Vec::new();
        for (index, variant) in enumeration.variants.iter().enumerate() {
            writeln!(source, "    #[data(rename = {:?})]", variant.wire_name).unwrap();
            let mut types = Vec::new();
            match &variant.payload {
                None => writeln!(source, "    Case{index},").unwrap(),
                Some(EnumPayloadBinding::Named { fields }) => {
                    writeln!(source, "    Case{index} {{").unwrap();
                    for (i, field) in fields.iter().enumerate() {
                        let optional = matches!(field.layout, RustLayout::Optional { .. });
                        if field.range.is_some() || field.required == optional {
                            return Err(
                                "native tagged payload has unsupported provider constraints".into(),
                            );
                        }
                        let default = if field.required { "" } else { ", default" };
                        let ty = self.ty(&field.layout, TextStorage::Owned)?;
                        writeln!(
                            source,
                            "        #[data(rename = {:?}{default})]\n        part_{i}: {ty},",
                            field.wire_name
                        )
                        .unwrap();
                        types.push(ty);
                    }
                    writeln!(source, "    }},").unwrap();
                }
                Some(EnumPayloadBinding::Wrapped { layout, .. }) => {
                    let ty = self.ty(layout, TextStorage::Owned)?;
                    writeln!(source, "    Case{index}({ty}),").unwrap();
                    if let RustLayout::Record { fields, .. } = layout {
                        for field in fields {
                            types.push(self.ty(&field.layout, TextStorage::Owned)?);
                        }
                    } else {
                        types.push(ty);
                    }
                }
            }
            validators.push(
                types
                    .iter()
                    .map(|ty| format!("<{ty} as ::yog_api::ExportResultValue>::canonical"))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        source.push_str("}\n");
        writeln!(source, "impl ::yog_api::ExportResultValue for {name} {{\n    fn canonical(value: &::yog_api::yog_data::ValueRef<'_>) -> bool {{\n        ::yog_api::canonical_export_enum::<Self>(value, &[").unwrap();
        for case in validators {
            writeln!(source, "            &[{case}],").unwrap();
        }
        source.push_str("        ])\n    }\n}\n");
        Ok(())
    }

    fn enum_name(&self, wire_name: &str) -> Result<String> {
        let enumeration = self
            .0
            .enums
            .iter()
            .find(|e| e.wire_name == wire_name)
            .ok_or("missing verified native wire enum")?;
        let name = shared_enum_name(enumeration);
        Ok(match self.1 {
            RecordPlacement::Standalone => name,
            RecordPlacement::Project => format!("super::yog_verified_records::{name}"),
            RecordPlacement::Authored => format!("yog_verified_records::{name}"),
        })
    }

    fn record_name(&self, wire_name: &str) -> Result<String> {
        let mut records = self
            .0
            .records
            .iter()
            .enumerate()
            .filter(|(_, record)| record.wire_name == wire_name);
        let (index, record) = records
            .next()
            .ok_or("missing verified native wire record")?;
        if records.next().is_some() {
            return Err("ambiguous verified native wire record".into());
        }
        Ok(match self.1 {
            RecordPlacement::Standalone => format!("YogImportWire{index}"),
            RecordPlacement::Project => format!(
                "super::yog_verified_records::{}",
                shared_record_name(record)
            ),
            RecordPlacement::Authored => {
                format!("yog_verified_records::{}", shared_record_name(record))
            }
        })
    }

    fn record_type(
        &self,
        name: &str,
        fields: &[FieldBinding],
        text: TextStorage,
    ) -> Result<String> {
        let mut args = Vec::new();
        if generic_text(fields) {
            args.push(text.name().to_owned());
        }
        for (i, field) in fields.iter().enumerate() {
            if field_slot(field, i).is_none() {
                continue;
            }
            if let Some((collection, element, _, _)) = field.collection_request() {
                args.push(self.collection_type(collection, element, text)?);
            } else {
                args.push(self.ty(&field.layout, text)?);
            }
        }
        Ok(with_generics(name, args))
    }

    fn collection_type(
        &self,
        collection: CollectionLayout,
        element: &RustLayout,
        text: TextStorage,
    ) -> Result<String> {
        let element = self.ty(element, TextStorage::Owned)?;
        let map = format!("::std::collections::HashMap<::std::string::String, {element}>");
        match (collection, text) {
            (CollectionLayout::List, TextStorage::Borrowed) => {
                Ok(format!("::std::borrow::Cow<'_, [{element}]>"))
            }
            (CollectionLayout::List, TextStorage::Owned) => {
                Ok(format!("::std::vec::Vec<{element}>"))
            }
            (CollectionLayout::Map, TextStorage::Borrowed) => {
                Ok(format!("::std::borrow::Cow<'_, {map}>"))
            }
            (CollectionLayout::Map, TextStorage::Owned) => Ok(map),
            (_, TextStorage::Generic) => Err("unbound record collection storage".into()),
        }
    }

    fn ty(&self, layout: &RustLayout, text: TextStorage) -> Result<String> {
        match layout {
            RustLayout::Optional { of } => {
                Ok(format!("::std::option::Option<{}>", self.ty(of, text)?))
            }
            RustLayout::List { of } => Ok(format!("::std::vec::Vec<{}>", self.ty(of, text)?)),
            RustLayout::Map { of } => {
                self.collection_type(CollectionLayout::Map, of, TextStorage::Owned)
            }
            RustLayout::Record { name, .. } => {
                let record = self
                    .0
                    .records
                    .iter()
                    .find(|r| r.wire_name == *name)
                    .ok_or("missing verified native wire record")?;
                self.record_type(&self.record_name(name)?, &record.fields, text)
            }
            RustLayout::UnitEnum { name, .. } | RustLayout::TaggedEnum { name, .. } => {
                self.enum_name(name)
            }
            RustLayout::Tuple { items } => {
                let items = items
                    .iter()
                    .map(|item| self.ty(&item.layout, text))
                    .collect::<Result<Vec<_>>>()?;
                Ok(format!("({})", items.join(", ")))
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
