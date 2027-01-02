//! Shared declaration generator for verified Rust import contracts.
//!
//! The Rust layout determines authored types; the independently compiled
//! Schema determines wire names, requiredness and representation. Both
//! contracts must agree throughout before any declaration is returned.

use std::collections::{BTreeMap, BTreeSet};

use yog_codegen::{Identifiers, Literals, camel, pascal};
use yog_data::{
    Schema, ShapeDoc,
    schema::{DefinitionDoc, FieldDoc, ShapeNode},
};
use yog_event::bus::{
    AddressKind, ImportContract, ImportRequestLayout, ResultImportContract, ResultImportLayout,
};
pub use yog_event::bus::{
    ImportMetadata, ObjectResultContract, RustEnumVariant, RustFieldLayout, RustLayout, RustScalar,
    RustTaggedVariant, RustTupleElement, RustVariantLayout,
};
use yog_script_analyze::words;
use yog_script_ids::{clr, system};

use super::Ys;

type Result<T> = std::result::Result<T, String>;

/// Decode exactly the same binary or text import snapshot in all consumers.
pub fn decode_import_metadata(bytes: &[u8]) -> Result<ImportMetadata> {
    if yog_data::source::is_binary(bytes) {
        yog_data::read_bytes(bytes).map_err(|error| format!("{error:?}"))
    } else {
        let text = std::str::from_utf8(bytes).map_err(|error| error.to_string())?;
        yog_data::from_text(text)
            .map(|decoded| decoded.value)
            .map_err(|error| format!("{error:?}"))
    }
}

/// One checked source field and the exact wire key used by the decoder.
#[derive(Debug, Clone, PartialEq, Schema)]
#[data(crate = "yog_data")]
pub struct FieldBinding {
    pub name: String,
    pub wire_name: String,
    pub ty: String,
    pub layout: RustLayout,
    pub required: bool,
    pub shape: ShapeNode,
    pub range: Option<[f64; 2]>,
}

/// The supported collection forms share the same exact element contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionLayout {
    List,
    Map,
}

impl FieldBinding {
    /// The exact collection, element and nullable request envelope. Packed
    /// bytes remain distinct from an ordinary list.
    pub fn collection_request(&self) -> Option<(CollectionLayout, &RustLayout, &ShapeNode, bool)> {
        let (layout, shape, optional) = match (&self.layout, &self.shape) {
            (RustLayout::Optional { of }, ShapeNode::Optional { of: shape }) => {
                (of.as_ref(), shape.as_ref(), true)
            }
            (layout, shape) => (layout, shape, false),
        };
        match (layout, shape) {
            (RustLayout::List { of }, ShapeNode::List { of: shape }) => {
                Some((CollectionLayout::List, of, shape, optional))
            }
            (RustLayout::Map { of }, ShapeNode::Map { of: shape }) => {
                Some((CollectionLayout::Map, of, shape, optional))
            }
            _ => None,
        }
    }

    /// Exact ordinary list request; existing list-only callers retain their contract.
    pub fn list_request(&self) -> Option<(&RustLayout, &ShapeNode, bool)> {
        let (kind, element, shape, optional) = self.collection_request()?;
        (kind == CollectionLayout::List).then_some((element, shape, optional))
    }

    /// The nonnullable ordinary list element, retained for consumers that
    /// handle only nonnullable list declarations.
    pub fn list_element(&self) -> Option<(&RustLayout, &ShapeNode)> {
        self.list_request()
            .and_then(|(element, shape, optional)| (!optional).then_some((element, shape)))
    }

    fn parameter_source(&self) -> String {
        if self.collection_request().is_some() {
            format!(
                "{} {} {}",
                words::r#in::WORD.text,
                self.ty,
                Ys::ident(&self.name)
            )
        } else {
            format!("{} {}", self.ty, Ys::ident(&self.name))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Schema)]
#[data(crate = "yog_data")]
pub struct RecordBinding {
    pub name: String,
    pub wire_name: String,
    pub fields: Vec<FieldBinding>,
}

impl RecordBinding {
    pub fn source(&self) -> String {
        let fields = self
            .fields
            .iter()
            .map(|field| format!("{} {}", field.ty, Ys::ident(&field.name)))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{}public record {}({fields});\n",
            collection_using(&fields),
            Ys::ident(&self.name)
        )
    }
}

/// One checked case, preserving its source name and wire name separately.
#[derive(Debug, Clone, PartialEq, Schema)]
#[data(crate = "yog_data")]
pub struct EnumCaseBinding {
    pub rust_name: String,
    pub wire_name: String,
    #[data(default)]
    pub payload: Option<EnumPayloadBinding>,
}

/// A named payload is encoded as case fields; a wrapped payload is a single
/// source value, flattened on the wire only when its Schema is a record.
#[derive(Debug, Clone, PartialEq, Schema)]
#[data(crate = "yog_data", tag = "kind")]
pub enum EnumPayloadBinding {
    Named {
        fields: Vec<FieldBinding>,
    },
    Wrapped {
        ty: String,
        layout: RustLayout,
        shape: ShapeDoc,
    },
}

/// One enum shared by every method in its checked dependency contract.
#[derive(Debug, Clone, PartialEq, Schema)]
#[data(crate = "yog_data")]
pub struct EnumBinding {
    pub name: String,
    pub wire_name: String,
    #[data(default)]
    pub tag: Option<String>,
    pub variants: Vec<EnumCaseBinding>,
}

impl EnumBinding {
    pub fn case_index(&self, name: &str) -> Option<usize> {
        self.variants
            .iter()
            .position(|variant| pascal(&variant.rust_name) == name)
    }

    pub fn source(&self) -> String {
        let variants = self
            .variants
            .iter()
            .map(|variant| {
                let name = Ys::ident(&pascal(&variant.rust_name));
                match &variant.payload {
                    None => name,
                    Some(EnumPayloadBinding::Named { fields }) => {
                        let fields = fields
                            .iter()
                            .map(|field| format!("{} {}", field.ty, Ys::ident(&field.name)))
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("{name}({fields})")
                    }
                    Some(EnumPayloadBinding::Wrapped { ty, .. }) => format!("{name}({ty} Value)"),
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{}public enum {} {{ {variants} }}\n",
            collection_using(&variants),
            Ys::ident(&self.name)
        )
    }
}

/// One generated import and its record declarations. Wire metadata stays
/// available to both backends; source casing is never a wire-key surrogate.
#[derive(Debug, Clone, PartialEq, Schema)]
#[data(crate = "yog_data")]
pub struct ResultBinding {
    pub address: String,
    pub class_name: String,
    pub method_name: String,
    pub parameters: Vec<FieldBinding>,
    pub success: String,
    pub error: String,
    pub success_layout: RustLayout,
    pub error_layout: RustLayout,
    pub optional_transport: bool,
    pub records: Vec<RecordBinding>,
    #[data(default)]
    pub enums: Vec<EnumBinding>,
}

impl ResultBinding {
    pub fn method_source(&self) -> String {
        let params = self
            .parameters
            .iter()
            .map(FieldBinding::parameter_source)
            .collect::<Vec<_>>()
            .join(", ");
        let attribute = if self.optional_transport {
            system::TRY_IMPORT
        } else {
            system::IMPORT
        };
        let optional = if self.optional_transport { "?" } else { "" };
        format!(
            "[{attribute}({})]\npublic static extern {}<{}, {}>{optional} {}({params});",
            Ys::string(&self.address),
            system::RESULT,
            self.success,
            self.error,
            Ys::ident(&self.method_name)
        )
    }

    /// A dependency's imports share one class. The caller validates that
    /// methods, records and provider ownership do not collide before grouping.
    pub fn class_source<'a>(
        class_name: &str,
        bindings: impl IntoIterator<Item = &'a Self>,
    ) -> String {
        Self::class_methods_source(class_name, bindings.into_iter().map(Self::method_source))
    }

    /// The same generated dependency class can contain ordinary value
    /// imports and live-object results without shadowing another class.
    pub fn class_methods_source(
        class_name: &str,
        methods: impl IntoIterator<Item = String>,
    ) -> String {
        let methods = methods.into_iter().collect::<Vec<_>>().join("\n");
        format!(
            "using Yog.Native;\n{}\npublic class {} {{\n    {}\n}}\n",
            collection_using(&methods),
            Ys::ident(class_name),
            methods.replace('\n', "\n    ")
        )
    }

    /// One source type per file. This is a checked declaration surface,
    /// not a claim that compound reply lowering already exists.
    pub fn files(&self) -> BTreeMap<String, String> {
        let mut files = self
            .records
            .iter()
            .map(|record| (format!("{}.ys", record.name), record.source()))
            .collect::<BTreeMap<_, _>>();
        files.extend(
            self.enums
                .iter()
                .map(|binding| (format!("{}.ys", binding.name), binding.source())),
        );
        files.insert(
            format!("{}.ys", self.class_name),
            Self::class_source(&self.class_name, [self]),
        );
        files
    }
}

/// Generated source and exact checked wire metadata travel together, using
/// the same schema for the CLI, editor and future compiler consumers.
#[derive(Debug, Clone, PartialEq, Schema)]
#[data(crate = "yog_data")]
pub struct GeneratedImport {
    pub binding: ResultBinding,
    pub files: Vec<GeneratedFile>,
}

#[derive(Debug, Clone, PartialEq, Schema)]
#[data(crate = "yog_data")]
pub struct GeneratedFile {
    pub name: String,
    pub source: String,
}

impl GeneratedImport {
    /// Public class name of a dependency, using the same casing rules as
    /// individual exported methods. No authored import table is necessary.
    pub fn dependency_class(mod_id: &str) -> Result<String> {
        let class = pascal(mod_id);
        if !yog_ids::valid_namespace(mod_id) || !identifier(&class) {
            return Err(format!("invalid Rust export dependency name: {mod_id}"));
        }
        Ok(class)
    }

    /// Select exactly one contract of each kind. Unrelated or unsupported
    /// services remain in the snapshot; duplicate/missing entries for the
    /// requested service cannot be silently resolved by list order.
    pub fn from_metadata(
        metadata: &ImportMetadata,
        address: &str,
        class_name: &str,
        optional_transport: bool,
    ) -> Result<Self> {
        if metadata
            .object_results
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|result| result.address == address)
        {
            return Err("live object result requires object import lowering".into());
        }
        let import = unique(
            &metadata.contracts,
            |c| c.descriptor.address == address,
            "import",
        )?;
        let request = unique(
            &metadata.requests,
            |c| c.address == address,
            "request layout",
        )?;
        let reply = unique(
            &metadata.result_contracts,
            |c| c.address == address,
            "Result schema",
        )?;
        let layout = unique(
            &metadata.result_layouts,
            |c| c.address == address,
            "Result layout",
        )?;
        let binding = result_binding(
            import,
            request,
            reply,
            layout,
            class_name,
            optional_transport,
        )?;
        let files = binding
            .files()
            .into_iter()
            .map(|(name, source)| GeneratedFile { name, source })
            .collect();
        Ok(Self { binding, files })
    }
}

fn unique<'a, T>(items: &'a [T], matches: impl Fn(&T) -> bool, kind: &str) -> Result<&'a T> {
    let mut found = items.iter().filter(|item| matches(item));
    let first = found.next().ok_or_else(|| format!("missing {kind}"))?;
    if found.next().is_some() {
        return Err(format!("duplicate {kind}"));
    }
    Ok(first)
}

/// Generate only from matching metadata belonging to one service. Pointer
/// widths, unsupported schemas and conflicting names are rejected rather than
/// inferred; no output is returned for a partially checked contract.
pub fn result_binding(
    import: &ImportContract,
    request: &ImportRequestLayout,
    reply: &ResultImportContract,
    layout: &ResultImportLayout,
    class_name: &str,
    optional_transport: bool,
) -> Result<ResultBinding> {
    let descriptor = &import.descriptor;
    if descriptor.kind != AddressKind::Service
        || descriptor.address != request.address
        || descriptor.address != reply.address
        || descriptor.address != layout.address
        || !matches!(
            descriptor.reply.as_ref().map(|doc| &doc.root),
            Some(ShapeNode::Any)
        )
    {
        return Err("unmatched Rust Result import contracts".into());
    }
    let (class_name, method_name, parameters, mut builder) =
        checked_request(import, request, class_name)?;
    let success = builder.ty(&layout.success, &reply.success, &reply.success.root, true)?;
    let error = builder.ty(&layout.error, &reply.error, &reply.error.root, false)?;
    if builder.records.contains_key(&class_name) || builder.enums.contains_key(&class_name) {
        return Err("binding class collides with dependency type".into());
    }
    Ok(ResultBinding {
        address: descriptor.address.clone(),
        class_name,
        method_name,
        parameters,
        success,
        error,
        success_layout: layout.success.clone(),
        error_layout: layout.error.clone(),
        optional_transport,
        records: builder.records.into_values().collect(),
        enums: builder.enums.into_values().collect(),
    })
}

/// Verified request layout shared by value and live-object results.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestBinding {
    pub address: String,
    pub class_name: String,
    pub method_name: String,
    pub parameters: Vec<FieldBinding>,
    pub records: Vec<RecordBinding>,
    pub enums: Vec<EnumBinding>,
}

impl RequestBinding {
    /// Source counterpart of the verified object factory request. Object
    /// nullability is independent of host/transport failure.
    pub fn object_method_source(
        &self,
        objects: &crate::object_import::ObjectImports,
    ) -> Result<String> {
        let result = objects.result_source(&self.address)?;
        let params = self
            .parameters
            .iter()
            .map(FieldBinding::parameter_source)
            .collect::<Vec<_>>()
            .join(", ");
        Ok(format!(
            "[{}({})]\npublic static extern {result} {}({params});",
            system::IMPORT,
            Ys::string(&self.address),
            Ys::ident(&self.method_name)
        ))
    }

    pub fn from_metadata(
        metadata: &ImportMetadata,
        address: &str,
        class_name: &str,
    ) -> Result<Self> {
        let import = unique(
            &metadata.contracts,
            |c| c.descriptor.address == address,
            "import",
        )?;
        let request = unique(
            &metadata.requests,
            |c| c.address == address,
            "request layout",
        )?;
        let (class_name, method_name, parameters, builder) =
            checked_request(import, request, class_name)?;
        if builder.records.contains_key(&class_name) || builder.enums.contains_key(&class_name) {
            return Err("binding class collides with dependency type".into());
        }
        Ok(Self {
            address: address.to_owned(),
            class_name,
            method_name,
            parameters,
            records: builder.records.into_values().collect(),
            enums: builder.enums.into_values().collect(),
        })
    }
}

fn checked_request(
    import: &ImportContract,
    request: &ImportRequestLayout,
    class_name: &str,
) -> Result<(String, String, Vec<FieldBinding>, Builder)> {
    let descriptor = &import.descriptor;
    if descriptor.kind != AddressKind::Service || descriptor.address != request.address {
        return Err("unmatched Rust request contracts".into());
    }
    let (namespace, symbol) = descriptor
        .address
        .split_once(yog_ids::sep::NAMESPACE)
        .ok_or("import address requires an explicit namespace")?;
    if !yog_ids::valid_namespace(namespace) || !identifier(symbol) || !identifier(class_name) {
        return Err("invalid import address or binding class name".into());
    }
    let class_name = pascal(class_name);
    let method_name = pascal(symbol);
    if !identifier(&class_name) || !identifier(&method_name) || class_name == method_name {
        return Err("invalid generated binding name".into());
    }
    if import.parameters.len() != request.parameters.len()
        || import
            .parameters
            .iter()
            .zip(&request.parameters)
            .any(|(a, b)| a != &b.name)
    {
        return Err("mismatched Rust request parameter order".into());
    }
    let mut builder = Builder::default();
    let mut names = BTreeSet::new();
    let mut parameters = Vec::new();
    let schema = &descriptor.shape;
    let request_fields = if request.parameters.len() == 1 {
        None
    } else {
        let ShapeNode::Def { name } = &schema.root else {
            return Err("expected packed request record".into());
        };
        let Some(DefinitionDoc::Struct { fields, .. }) = schema.definition(name) else {
            return Err("missing packed request definition".into());
        };
        if fields.len() != request.parameters.len() {
            return Err("packed request arity mismatch".into());
        }
        Some(fields)
    };
    for (index, param) in request.parameters.iter().enumerate() {
        let name = camel(&param.name);
        if !identifier(&param.name) || !identifier(&name) || !names.insert(name.clone()) {
            return Err("invalid or duplicate request parameter".into());
        }
        let (shape, required, range) = if let Some(fields) = request_fields {
            let field = &fields[index];
            if field.name != param.name {
                return Err("packed request field key mismatch".into());
            }
            (&field.shape, field.required, field.range)
        } else {
            (&schema.root, true, None)
        };
        parameters.push(FieldBinding {
            name,
            wire_name: param.name.clone(),
            ty: builder.ty(&param.layout, schema, shape, false)?,
            layout: param.layout.clone(),
            required,
            shape: shape.clone(),
            range,
        });
    }
    Ok((class_name, method_name, parameters, builder))
}

#[derive(Default)]
struct Builder {
    records: BTreeMap<String, RecordBinding>,
    enums: BTreeMap<String, EnumBinding>,
}

impl Builder {
    fn ty(
        &mut self,
        layout: &RustLayout,
        doc: &ShapeDoc,
        node: &ShapeNode,
        allow_unit: bool,
    ) -> Result<String> {
        match layout {
            RustLayout::Scalar { scalar } => scalar_type(*scalar, node, allow_unit),
            RustLayout::Optional { of } => {
                let ShapeNode::Optional { of: shape } = node else {
                    return Err("optional wire shape mismatch".into());
                };
                if matches!(of.as_ref(), RustLayout::Optional { .. }) {
                    return Err("nested optional wire states are not distinguishable".into());
                }
                Ok(format!("{}?", self.ty(of, doc, shape, false)?))
            }
            RustLayout::List { of } => match node {
                ShapeNode::List { of: shape } => Ok(format!(
                    "{}<{}>",
                    system::LIST,
                    self.ty(of, doc, shape, false)?
                )),
                ShapeNode::Bytes
                    if matches!(
                        of.as_ref(),
                        RustLayout::Scalar {
                            scalar: RustScalar::U8
                        }
                    ) && Vec::<u8>::shape().describe().root == *node =>
                {
                    Ok(format!("{}[]", words::u8::WORD.text))
                }
                _ => Err("list wire shape mismatch".into()),
            },
            RustLayout::Map { of } => {
                let ShapeNode::Map { of: shape } = node else {
                    return Err("dictionary wire shape mismatch".into());
                };
                Ok(format!(
                    "{}<{}, {}>",
                    system::DICTIONARY,
                    words::string::WORD.text,
                    self.ty(of, doc, shape, false)?
                ))
            }
            RustLayout::Tuple { items } => {
                if !(2..=4).contains(&items.len())
                    || !matches!(node, ShapeNode::List { of } if matches!(of.as_ref(), ShapeNode::Any))
                {
                    return Err("tuple wire shape or arity mismatch".into());
                }
                let types = items
                    .iter()
                    .map(|item| self.ty(&item.layout, &item.shape, &item.shape.root, false))
                    .collect::<Result<Vec<_>>>()?;
                Ok(format!("({})", types.join(", ")))
            }
            RustLayout::TaggedEnum {
                name,
                tag,
                variants,
            } => self.tagged_enum(name, tag, variants, doc, node),
            RustLayout::UnitEnum { name, variants } => {
                let ShapeNode::Def { name: wire_name } = node else {
                    return Err("unit enum wire shape mismatch".into());
                };
                if name != wire_name || !identifier(name) || variants.is_empty() {
                    return Err("unit enum name mismatch or unsupported name".into());
                }
                let name = pascal(name);
                let Some(DefinitionDoc::Enum {
                    tag: None,
                    variants: wire,
                    ..
                }) = doc.definition(wire_name)
                else {
                    return Err("missing untagged enum definition".into());
                };
                if wire.len() != variants.len() || self.records.contains_key(&name) {
                    return Err("unit enum count or dependency type conflict".into());
                }
                let mut names = BTreeSet::new();
                let mut keys = BTreeSet::new();
                for (variant, wire) in variants.iter().zip(wire) {
                    let case = pascal(&variant.rust_name);
                    if !identifier(&variant.rust_name)
                        || !identifier(&case)
                        || !names.insert(case)
                        || !keys.insert(&variant.wire_name)
                        || variant.wire_name != wire.name
                        || wire.fields.is_some()
                    {
                        return Err("unit enum variant or wire key mismatch".into());
                    }
                }
                let binding = EnumBinding {
                    name: name.clone(),
                    wire_name: wire_name.clone(),
                    tag: None,
                    variants: variants
                        .iter()
                        .map(|case| EnumCaseBinding {
                            rust_name: case.rust_name.clone(),
                            wire_name: case.wire_name.clone(),
                            payload: None,
                        })
                        .collect(),
                };
                self.insert_enum(binding)
            }
            RustLayout::Record { name, fields } => {
                let ShapeNode::Def { name: wire_name } = node else {
                    return Err("record wire shape mismatch".into());
                };
                if name != wire_name || !identifier(name) {
                    return Err("record name mismatch or unsupported name".into());
                }
                let name = pascal(name);
                if self.enums.contains_key(&name) {
                    return Err("record collides with dependency enum".into());
                }
                let Some(DefinitionDoc::Struct {
                    fields: wire_fields,
                    ..
                }) = doc.definition(wire_name)
                else {
                    return Err("missing record definition".into());
                };
                let bindings = self.checked_fields(fields, wire_fields, doc)?;
                if self.enums.contains_key(&name) {
                    return Err("record collides with dependency enum".into());
                }
                let record = RecordBinding {
                    name: name.clone(),
                    wire_name: wire_name.clone(),
                    fields: bindings,
                };
                if let Some(previous) = self.records.get(&name) {
                    if previous != &record {
                        return Err("conflicting record definitions".into());
                    }
                } else {
                    self.records.insert(name.clone(), record);
                }
                Ok(Ys::ident(&name))
            }
        }
    }

    fn insert_enum(&mut self, binding: EnumBinding) -> Result<String> {
        if self.records.contains_key(&binding.name) {
            return Err("record collides with dependency enum".into());
        }
        let name = binding.name.clone();
        if let Some(previous) = self.enums.get(&name) {
            if previous != &binding {
                return Err("conflicting enum definitions".into());
            }
        } else {
            self.enums.insert(name.clone(), binding);
        }
        Ok(Ys::ident(&name))
    }

    fn checked_fields(
        &mut self,
        fields: &[RustFieldLayout],
        wire_fields: &[FieldDoc],
        doc: &ShapeDoc,
    ) -> Result<Vec<FieldBinding>> {
        if fields.len() != wire_fields.len() {
            return Err("payload field count mismatch".into());
        }
        let mut names = BTreeSet::new();
        let mut wire_keys = BTreeSet::new();
        fields
            .iter()
            .zip(wire_fields)
            .map(|(field, wire)| {
                let name = pascal(&field.rust_name);
                if field.wire_name != wire.name
                    || field.required != wire.required
                    || !identifier(&field.rust_name)
                    || !identifier(&name)
                    || !names.insert(name.clone())
                    || !wire_keys.insert(wire.name.as_str())
                {
                    return Err("payload field name or requiredness mismatch".into());
                }
                Ok(FieldBinding {
                    name,
                    wire_name: wire.name.clone(),
                    ty: self.ty(&field.layout, doc, &wire.shape, false)?,
                    layout: field.layout.clone(),
                    required: wire.required,
                    shape: wire.shape.clone(),
                    range: wire.range,
                })
            })
            .collect()
    }

    fn tagged_enum(
        &mut self,
        name: &str,
        tag: &str,
        variants: &[RustTaggedVariant],
        doc: &ShapeDoc,
        node: &ShapeNode,
    ) -> Result<String> {
        let ShapeNode::Def { name: wire_name } = node else {
            return Err("tagged enum wire shape mismatch".into());
        };
        if name != wire_name || !identifier(name) || variants.is_empty() || tag.is_empty() {
            return Err("tagged enum name or tag mismatch".into());
        }
        let name = pascal(name);
        let Some(DefinitionDoc::Enum {
            tag: Some(wire_tag),
            variants: wire,
            ..
        }) = doc.definition(wire_name)
        else {
            return Err("missing tagged enum definition".into());
        };
        if wire_tag != tag || wire.len() != variants.len() {
            return Err("tagged enum tag or case count mismatch".into());
        }
        let mut names = BTreeSet::new();
        let mut keys = BTreeSet::new();
        let variants = variants
            .iter()
            .zip(wire)
            .map(|(case, wire)| {
                let authored = pascal(&case.rust_name);
                if !identifier(&case.rust_name)
                    || !identifier(&authored)
                    || !names.insert(authored)
                    || !keys.insert(&case.wire_name)
                    || case.wire_name != wire.name
                {
                    return Err("tagged enum case name or wire key mismatch".into());
                }
                let fields = wire.fields.as_deref().ok_or("missing tagged case fields")?;
                if fields.iter().any(|field| field.name == tag) {
                    return Err("tagged payload collides with tag".into());
                }
                let payload = match &case.payload {
                    RustVariantLayout::Unit if fields.is_empty() => None,
                    RustVariantLayout::Unit => return Err("unit case has payload".into()),
                    RustVariantLayout::Named { fields: declared } => {
                        Some(EnumPayloadBinding::Named {
                            fields: self.checked_fields(declared, fields, doc)?,
                        })
                    }
                    RustVariantLayout::Wrapped { layout, shape } => {
                        let ty = self.ty(layout, shape, &shape.root, false)?;
                        if let RustLayout::Record {
                            fields: declared, ..
                        } = layout.as_ref()
                        {
                            let ShapeNode::Def { name } = &shape.root else {
                                return Err("wrapped record requires its definition".into());
                            };
                            let Some(DefinitionDoc::Struct {
                                fields: original, ..
                            }) = shape.definition(name)
                            else {
                                return Err("missing wrapped record definition".into());
                            };
                            let expected = self.checked_fields(declared, original, shape)?;
                            let flattened = self.checked_fields(declared, fields, doc)?;
                            if flattened != expected {
                                return Err(
                                    "wrapped record disagrees with flattened wire fields".into()
                                );
                            }
                        } else {
                            let [field] = fields else {
                                return Err("wrapped case requires one wire value".into());
                            };
                            if field.name != yog_data::schema::WRAPPED
                                || !field.required
                                || field.range.is_some()
                                || field.shape != shape.root
                                || self.ty(layout, doc, &field.shape, false)? != ty
                            {
                                return Err("wrapped case wire value mismatch".into());
                            }
                        }
                        Some(EnumPayloadBinding::Wrapped {
                            ty,
                            layout: *layout.clone(),
                            shape: shape.clone(),
                        })
                    }
                };
                Ok(EnumCaseBinding {
                    rust_name: case.rust_name.clone(),
                    wire_name: case.wire_name.clone(),
                    payload,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        self.insert_enum(EnumBinding {
            name,
            wire_name: wire_name.clone(),
            tag: Some(tag.to_owned()),
            variants,
        })
    }
}

fn collection_using(source: &str) -> String {
    if [system::LIST, system::DICTIONARY]
        .iter()
        .any(|name| source.contains(&format!("{name}<")))
    {
        format!("using {};\n", system::COLLECTIONS_GENERIC.join("."))
    } else {
        String::new()
    }
}

fn identifier(name: &str) -> bool {
    let mut chars = name.chars();
    // Conservative cross-target identifiers; never invent names for arbitrary wire keys.
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn scalar_type(scalar: RustScalar, node: &ShapeNode, allow_unit: bool) -> Result<String> {
    macro_rules! typed {
        ($ty:ty,$word:expr) => {{
            if <$ty>::shape().describe().root != *node {
                return Err("scalar wire shape mismatch".into());
            };
            Ok($word.to_owned())
        }};
    }
    match scalar {
        RustScalar::Unit if allow_unit => typed!((), clr::VOID),
        RustScalar::Unit => Err("unit is not a value field".into()),
        RustScalar::Bool => typed!(bool, words::bool::WORD.text),
        RustScalar::I8 => typed!(i8, words::i8::WORD.text),
        RustScalar::I16 => typed!(i16, words::i16::WORD.text),
        RustScalar::I32 => typed!(i32, words::i32::WORD.text),
        RustScalar::I64 => typed!(i64, words::i64::WORD.text),
        RustScalar::U8 => typed!(u8, words::u8::WORD.text),
        RustScalar::U16 => typed!(u16, words::u16::WORD.text),
        RustScalar::U32 => typed!(u32, words::u32::WORD.text),
        RustScalar::U64 => typed!(u64, words::u64::WORD.text),
        RustScalar::F32 => typed!(f32, words::f32::WORD.text),
        RustScalar::F64 => typed!(f64, words::f64::WORD.text),
        RustScalar::String => typed!(String, words::string::WORD.text),
        RustScalar::Isize | RustScalar::Usize => {
            Err("pointer-sized Rust type has no target-independent Yog Script width".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yog_api::{import, yog_export};
    use yog_event::bus::RustParameterLayout;
    use yog_script_analyze::{Env, check_in, declarations};

    #[yog_export]
    struct WireInput {
        dimension: String,
        x: i32,
    }

    #[yog_export]
    struct WireStack {
        #[data(rename = "wire_amount")]
        amount: u64,
        #[data(default)]
        hint: Option<String>,
    }

    #[yog_export]
    struct WireReply {
        contents: Vec<WireStack>,
    }

    #[yog_export]
    enum WireMode {
        Standby,
        #[data(rename = "wire-active")]
        Active,
    }

    #[yog_export]
    #[data(tag = "case")]
    enum WireSelection {
        Empty,
        #[data(rename = "signal-v2")]
        Signal {
            #[data(rename = "ch")]
            channels: u16,
            label: String,
        },
        Number(u8),
        Position(WireInput),
        Stacks(Vec<WireStack>),
    }

    import! {
        from "test-probe" {
            pub fn get_info(capability: String, pos: WireInput) -> ::std::result::Result<Option<WireReply>, String>;
            pub fn indexed(index: usize) -> ::std::result::Result<u64, String>;
            pub fn empty() -> ::std::result::Result<(), String>;
            pub fn selection(value: WireSelection) -> ::std::result::Result<WireSelection, String>;
            pub fn mode(value: WireMode) -> ::std::result::Result<WireMode, String>;
            pub fn singleton(value: u8) -> ::std::result::Result<u8, String>;
        }
    }

    import! {
        from "map-probe" {
            pub fn exchange(values: ::std::collections::HashMap<String, Option<Vec<u64>>>) -> ::std::result::Result<::std::collections::BTreeMap<String, Option<Vec<u64>>>, String>;
        }
    }

    #[test]
    fn exact_nested_map_uses_shared_collection_contract() {
        let metadata = map_probe::__yog_import_metadata();
        let decoded: ImportMetadata = yog_data::read_bytes(&yog_data::to_bytes(&metadata)).unwrap();
        assert_eq!(decoded, metadata);
        let binding = result_binding(
            &decoded.contracts[0],
            &decoded.requests[0],
            &decoded.result_contracts[0],
            &decoded.result_layouts[0],
            "MapProbe",
            true,
        )
        .unwrap();
        assert_eq!(
            binding.method_source(),
            "[TryImport(\"map-probe:exchange\")]\npublic static extern Result<Dictionary<string, List<u64>?>, string>? Exchange(in Dictionary<string, List<u64>?> values);"
        );
        let (kind, element, shape, optional) = binding.parameters[0].collection_request().unwrap();
        assert_eq!(kind, CollectionLayout::Map);
        assert!(matches!(element, RustLayout::Optional { .. }));
        assert!(matches!(shape, ShapeNode::Optional { .. }));
        assert!(!optional);

        // The metadata must not claim a list and a map accept the same wire shape.
        let mut bad = decoded.requests[0].clone();
        let RustLayout::Map { of } = &bad.parameters[0].layout else {
            panic!("expected dictionary metadata");
        };
        bad.parameters[0].layout = RustLayout::List { of: of.clone() };
        assert!(
            result_binding(
                &decoded.contracts[0],
                &bad,
                &decoded.result_contracts[0],
                &decoded.result_layouts[0],
                "MapProbe",
                true,
            )
            .is_err()
        );
    }

    fn contracts(
        name: &str,
    ) -> (
        ImportContract,
        ImportRequestLayout,
        ResultImportContract,
        ResultImportLayout,
    ) {
        let addr = format!("test-probe:{name}");
        (
            test_probe::__yog_import_contracts()
                .into_iter()
                .find(|c| c.descriptor.address == addr)
                .unwrap(),
            test_probe::__yog_import_request_layouts()
                .into_iter()
                .find(|c| c.address == addr)
                .unwrap(),
            test_probe::__yog_import_result_contracts()
                .into_iter()
                .find(|c| c.address == addr)
                .unwrap(),
            test_probe::__yog_import_result_layouts()
                .into_iter()
                .find(|c| c.address == addr)
                .unwrap(),
        )
    }

    #[test]
    fn compiled_metadata_routes_only_unique_exact_contracts() {
        let snapshot = test_probe::__yog_import_metadata();
        let bytes = yog_data::to_bytes(&snapshot);
        let decoded: ImportMetadata = yog_data::read_bytes(&bytes).unwrap();
        assert_eq!(decoded, snapshot);
        let generated =
            GeneratedImport::from_metadata(&decoded, "test-probe:get_info", "ProbeImports", true)
                .unwrap();
        assert_eq!(generated.files.len(), 4);
        let text = yog_data::to_text(&generated);
        assert_eq!(
            yog_data::from_text::<GeneratedImport>(&text).unwrap().value,
            generated
        );
        let mut duplicate = decoded.clone();
        duplicate.requests.push(duplicate.requests[0].clone());
        assert!(
            GeneratedImport::from_metadata(&duplicate, "test-probe:get_info", "ProbeImports", true)
                .unwrap_err()
                .contains("duplicate request layout")
        );
        let mut missing = decoded;
        missing.result_layouts.clear();
        assert!(
            GeneratedImport::from_metadata(&missing, "test-probe:get_info", "ProbeImports", true)
                .unwrap_err()
                .contains("missing Result layout")
        );
        assert!(
            GeneratedImport::from_metadata(&snapshot, "test-probe:missing", "ProbeImports", true)
                .is_err()
        );
    }

    #[test]
    fn exact_contracts_generate_checked_declarations_with_wire_keys() {
        let (import, req, reply, layout) = contracts("get_info");
        let binding = result_binding(&import, &req, &reply, &layout, "ProbeImports", true).unwrap();
        assert_eq!(
            binding.method_source(),
            "[TryImport(\"test-probe:get_info\")]\npublic static extern Result<WireReply?, string>? GetInfo(string capability, WireInput pos);"
        );
        let stack = binding
            .records
            .iter()
            .find(|r| r.name == "WireStack")
            .unwrap();
        assert_eq!(stack.fields[0].name, "Amount");
        assert_eq!(stack.fields[0].wire_name, "wire_amount");
        assert_eq!(stack.fields[0].ty, "u64");
        assert!(!stack.fields[1].required);
        assert!(stack.source().contains("u64 Amount, string? Hint"));
        use yog_event::Message;
        assert_eq!(
            ResultBinding::from_bytes(&binding.to_bytes()),
            Some(binding.clone())
        );
        let files = binding.files();
        assert_eq!(files.len(), 4);
        let decls = files
            .iter()
            .map(|(name, source)| declarations(name, source, Env::default()))
            .collect::<Vec<_>>();
        for (i, (name, source)) in files.iter().enumerate() {
            let others = decls
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, d)| d.as_slice())
                .collect::<Vec<_>>();
            let checked = check_in(
                name,
                source,
                Env {
                    others: &others,
                    ..Env::default()
                },
            );
            assert!(
                checked.problems.is_empty(),
                "{name}: {:?}",
                checked.problems
            );
        }
    }

    #[test]
    fn shape_mismatches_and_target_dependent_types_are_rejected() {
        let (import, req, reply, mut layout) = contracts("get_info");
        layout.success = RustLayout::Scalar {
            scalar: RustScalar::U64,
        };
        assert!(result_binding(&import, &req, &reply, &layout, "ProbeImports", true).is_err());
        let (import, req, reply, layout) = contracts("indexed");
        assert!(
            result_binding(&import, &req, &reply, &layout, "ProbeImports", true)
                .unwrap_err()
                .contains("pointer-sized")
        );
        let (import, mut req, reply, layout) = contracts("get_info");
        req.parameters.swap(0, 1);
        assert!(result_binding(&import, &req, &reply, &layout, "ProbeImports", true).is_err());
        let (import, req, reply, mut layout) = contracts("get_info");
        let RustLayout::Optional { of } = &mut layout.success else {
            panic!()
        };
        let RustLayout::Record { fields, .. } = of.as_mut() else {
            panic!()
        };
        let RustLayout::List { of } = &mut fields[0].layout else {
            panic!()
        };
        let RustLayout::Record { fields, .. } = of.as_mut() else {
            panic!()
        };
        fields[0].wire_name = "invented".into();
        assert!(result_binding(&import, &req, &reply, &layout, "ProbeImports", true).is_err());
        let (import, req, reply, mut layout) = contracts("get_info");
        let RustLayout::Optional { of } = &mut layout.success else {
            panic!()
        };
        let RustLayout::Record { fields, .. } = of.as_mut() else {
            panic!()
        };
        fields.push(RustFieldLayout {
            rust_name: "extra".into(),
            wire_name: "extra".into(),
            required: true,
            layout: RustLayout::Scalar {
                scalar: RustScalar::Bool,
            },
        });
        assert!(result_binding(&import, &req, &reply, &layout, "ProbeImports", true).is_err());
        let (import, mut req, reply, layout) = contracts("empty");
        req.parameters.push(RustParameterLayout {
            name: "fake".into(),
            layout: RustLayout::Scalar {
                scalar: RustScalar::Bool,
            },
        });
        assert!(result_binding(&import, &req, &reply, &layout, "ProbeImports", false).is_err());
    }

    #[test]
    fn tagged_enum_declarations_preserve_payloads_and_wire_names() {
        let (import, request, reply, layout) = contracts("selection");
        let binding =
            result_binding(&import, &request, &reply, &layout, "ProbeImports", false).unwrap();
        let selection = &binding.enums[0];
        assert_eq!(
            selection.source(),
            "using System.Collections.Generic;\npublic enum WireSelection { Empty, Signal(u16 Channels, string Label), Number(u8 Value), Position(WireInput Value), Stacks(List<WireStack> Value) }\n"
        );
        assert_eq!(selection.tag.as_deref(), Some("case"));
        let Some(EnumPayloadBinding::Named { fields }) = &selection.variants[1].payload else {
            panic!("named case");
        };
        assert_eq!(fields[0].wire_name, "ch");
        assert_eq!(selection.variants[1].wire_name, "signal-v2");
        assert_eq!(selection.case_index("Position"), Some(3));
        assert_eq!(binding.records.len(), 2);
        use yog_event::Message;
        assert_eq!(
            ResultBinding::from_bytes(&binding.to_bytes()),
            Some(binding.clone())
        );
        let mut files = binding.files();
        files.insert("UseSelection.ys".into(), "using System.Collections.Generic; public class UseSelection { public static WireSelection Create() { return WireSelection.Signal((u16)9, \"blue\"); } }".into());
        for (name, source) in &files {
            let other = files
                .iter()
                .filter(|(other, _)| *other != name)
                .map(|(name, source)| declarations(name, source, Env::default()))
                .collect::<Vec<_>>();
            let others = other.iter().map(Vec::as_slice).collect::<Vec<_>>();
            let checked = check_in(
                name,
                source,
                Env {
                    others: &others,
                    ..Env::default()
                },
            );
            assert!(
                checked.problems.is_empty(),
                "{name}: {:?}",
                checked.problems
            );
        }

        // Do not accept invented variant keys, wrong payload types, or flattened
        // fields that disagree with the independently supplied record Schema.
        for change in 0..4 {
            let mut bad = request.clone();
            let RustLayout::TaggedEnum { tag, variants, .. } = &mut bad.parameters[0].layout else {
                panic!()
            };
            match change {
                0 => *tag = "fake".into(),
                1 => variants.swap(0, 1),
                2 => {
                    let RustVariantLayout::Named { fields } = &mut variants[1].payload else {
                        panic!()
                    };
                    fields[0].layout = RustLayout::Scalar {
                        scalar: RustScalar::U8,
                    };
                }
                3 => {
                    let RustVariantLayout::Wrapped { shape, .. } = &mut variants[3].payload else {
                        panic!()
                    };
                    let ShapeNode::Def { name } = &shape.root else {
                        panic!()
                    };
                    let DefinitionDoc::Struct { fields, .. } = &mut shape
                        .defs
                        .0
                        .iter_mut()
                        .find(|(key, _)| key == name)
                        .unwrap()
                        .1
                    else {
                        panic!()
                    };
                    fields[0].range = Some([0.0, 1.0]);
                }
                _ => unreachable!(),
            }
            assert!(
                result_binding(&import, &bad, &reply, &layout, "ProbeImports", false).is_err(),
                "mutation {change}"
            );
        }
    }

    #[test]
    fn enum_source_cases_require_exact_schema_order_and_keys() {
        let (import, request, reply, layout) = contracts("mode");
        let binding =
            result_binding(&import, &request, &reply, &layout, "ProbeImports", false).unwrap();
        assert_eq!(binding.enums.len(), 1);
        assert_eq!(
            binding.enums[0].source(),
            "public enum WireMode { Standby, Active }\n"
        );
        assert_eq!(binding.enums[0].variants[1].wire_name, "wire-active");
        assert_eq!(binding.enums[0].case_index("Active"), Some(1));
        assert!(
            binding
                .method_source()
                .contains("Result<WireMode, string> Mode(WireMode value)")
        );
        let files = binding.files();
        for (name, source) in &files {
            let other = files
                .iter()
                .filter(|(other, _)| *other != name)
                .map(|(name, source)| declarations(name, source, Env::default()))
                .collect::<Vec<_>>();
            let others = other.iter().map(Vec::as_slice).collect::<Vec<_>>();
            assert!(
                check_in(
                    name,
                    source,
                    Env {
                        others: &others,
                        ..Env::default()
                    }
                )
                .problems
                .is_empty()
            );
        }
        let mut reordered = request.clone();
        let RustLayout::UnitEnum { variants, .. } = &mut reordered.parameters[0].layout else {
            panic!()
        };
        variants.swap(0, 1);
        assert!(
            result_binding(&import, &reordered, &reply, &layout, "ProbeImports", false).is_err()
        );
        let mut wrong = layout.clone();
        let RustLayout::UnitEnum { variants, .. } = &mut wrong.success else {
            panic!()
        };
        variants[1].wire_name = "invented".into();
        assert!(result_binding(&import, &request, &reply, &wrong, "ProbeImports", false).is_err());
        assert!(result_binding(&import, &request, &reply, &layout, "WireMode", false).is_err());
    }

    #[test]
    fn zero_and_single_request_shapes_are_not_wrapped_in_fake_records() {
        let (import, req, reply, layout) = contracts("empty");
        assert!(
            result_binding(&import, &req, &reply, &layout, "ProbeImports", false)
                .unwrap()
                .method_source()
                .contains("Result<Void, string> Empty()")
        );
        let (import, req, reply, layout) = contracts("singleton");
        let binding =
            result_binding(&import, &req, &reply, &layout, "ProbeImports", false).unwrap();
        assert!(binding.records.is_empty());
        assert!(
            binding
                .method_source()
                .contains("Result<u8, string> Singleton(u8 value)")
        );
    }
}
