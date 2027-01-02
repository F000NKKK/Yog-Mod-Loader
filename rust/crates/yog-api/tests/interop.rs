//! A mod's exports as bus services, and another mod's imports calling them —
//! here without a runtime: an export's provider answers encoded arguments
//! directly, and an import with no bus to call answers `None`.

use yog_api::yog_data::Schema;
use yog_api::yog_data::frame::{Packer, read_frame};
use yog_api::{Message, YogBytes, YogReply, import, yog_export};

#[yog_export]
pub fn scale(v: i32, by: i32) -> i32 {
    v * by
}

#[yog_export]
pub fn explode(code: u32) -> u32 {
    if code > 0 {
        panic!("the exporting mod failed");
    }
    code
}

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
pub struct Pipe {
    pub id: u32,
    pub name: String,
}

#[yog_export]
pub fn rename(pipe: Pipe, name: String) -> Pipe {
    Pipe { name, ..pipe }
}

import! {
    from "other" {
        pub fn scale(v: i32, by: i32) -> i32;
        pub fn explode(code: u32) -> u32;
        pub fn rename(pipe: Pipe, name: String) -> Pipe;
        pub fn stored() -> u64;
        pub fn registry_size(registry: PipeRegistry) -> u32;
        pub fn keyword(r#type: u8, value: u8) -> u8;
        pub fn configure(registry: &mut yog_api::Registry, spec: SignalSpec) -> Result<Option<SignalSpec>, String>;
    }
}

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    Disabled,
    Signal { channels: u16, attenuation: u8 },
}

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
pub struct SignalSpec {
    pub pipe: Pipe,
    pub modes: Vec<Mode>,
    pub optional: Option<u16>,
}

#[yog_export]
pub fn configure(
    _registry: &mut yog_api::Registry,
    spec: SignalSpec,
) -> Result<Option<SignalSpec>, String> {
    Ok(Some(spec))
}

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
pub struct PipeRegistry {
    pub entries: u32,
}

#[yog_export]
pub fn registry_size(registry: PipeRegistry) -> u32 {
    registry.entries
}

#[yog_export]
pub fn keyword(r#type: u8, value: u8) -> u8 {
    r#type + value
}

#[test]
fn a_registry_named_payload_is_not_an_injected_registry() {
    let input = PipeRegistry { entries: 17 };
    let (status, reply) = serve("registry_size", &input.to_bytes());
    assert_eq!(status, yog_abi::status::OK);
    assert_eq!(read_frame::<u32>(&reply), Some(17));
    assert_eq!(other::registry_size(input), None);
}

#[test]
fn offline_import_descriptors_match_the_actual_provider_wire_shapes() {
    let declared = other::__yog_import_descriptors();
    let exports = yog_api::__yog_export_registry().lock();
    assert_eq!(declared.len(), 7);
    for contract in &declared {
        let name = contract
            .address
            .strip_prefix("other:")
            .expect("import namespace");
        let provider = exports.iter().find(|e| e.name == name).expect("provider");
        let (request, reply) = (provider.shapes)();
        assert_eq!(contract.kind, yog_api::event::bus::AddressKind::Service);
        assert_eq!(contract.shape, request.describe(), "{name} request");
        assert_eq!(contract.reply, Some(reply.describe()), "{name} reply");
    }

    // The exported function takes the record itself, not a second wrapper.
    let configure = declared
        .iter()
        .find(|d| d.address == "other:configure")
        .expect("spec");
    assert_eq!(configure.shape, SignalSpec::shape().describe());
    assert_eq!(
        configure.reply,
        Some(<Result<Option<SignalSpec>, String>>::shape().describe())
    );
    // The contract is itself Yog Data and requires no runtime or manual IDL.
    let bytes = declared.to_bytes();
    assert_eq!(
        Vec::<yog_api::event::bus::Descriptor>::from_bytes(&bytes),
        Some(declared)
    );
}

#[test]
fn offline_contracts_preserve_parameter_arity_and_names() {
    let contracts = other::__yog_import_contracts();
    let expected: &[(&str, &[&str])] = &[
        ("scale", &["v", "by"]),
        ("explode", &["code"]),
        ("rename", &["pipe", "name"]),
        ("stored", &[]),
        ("registry_size", &["registry"]),
        ("keyword", &["type", "value"]),
        ("configure", &["spec"]),
    ];
    assert_eq!(contracts.len(), expected.len());
    for (contract, (name, parameters)) in contracts.iter().zip(expected) {
        assert_eq!(contract.descriptor.address, format!("other:{name}"));
        assert_eq!(&contract.parameters, parameters);
        if parameters.len() != 1 {
            use yog_api::yog_data::schema::{DefinitionDoc, ShapeNode};
            let shape = &contract.descriptor.shape;
            let ShapeNode::Def { name } = &shape.root else {
                panic!("expected a wrapped argument record");
            };
            let Some(DefinitionDoc::Struct { fields, .. }) = shape.definition(name) else {
                panic!("missing argument record definition");
            };
            assert_eq!(
                fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
                *parameters
            );
        }
    }
    let (status, reply) = serve(
        "keyword",
        &args(|p| {
            1u8.pack(p);
            2u8.pack(p);
        }),
    );
    assert_eq!(status, yog_abi::status::OK);
    assert_eq!(read_frame::<u8>(&reply), Some(3));
    assert_eq!(
        contracts
            .iter()
            .map(|c| c.descriptor.clone())
            .collect::<Vec<_>>(),
        other::__yog_import_descriptors()
    );
    let bytes = contracts.to_bytes();
    assert_eq!(
        Vec::<yog_api::event::bus::ImportContract>::from_bytes(&bytes),
        Some(contracts)
    );
}

/// Runs export `name`'s provider on `payload` (a frame of its arguments): its status and reply.
fn serve(name: &str, payload: &[u8]) -> (u32, Vec<u8>) {
    let exports = yog_api::__yog_export_registry().lock();
    let entry = exports
        .iter()
        .find(|e| e.name == name)
        .expect("the export registered itself");
    let mut out = Vec::new();
    let st = unsafe {
        (entry.handler)(
            std::ptr::null_mut(),
            YogBytes::new(payload),
            &YogReply::to_vec(&mut out),
        )
    };
    (st, out)
}

/// An export's arguments as a frame: a record of them, in order.
fn args(put: impl FnOnce(&mut Packer)) -> Vec<u8> {
    let mut p = Packer::new();
    let at = p.begin();
    put(&mut p);
    p.end(at);
    p.finish()
}

#[test]
fn exports_register_themselves_when_the_library_loads() {
    let names: Vec<&str> = yog_api::__yog_export_registry()
        .lock()
        .iter()
        .map(|e| e.name)
        .collect();
    for n in ["scale", "explode", "rename"] {
        assert!(names.contains(&n), "{n} in {names:?}");
    }
    assert_eq!(
        yog_api::export_address("yog-pipes", "attach"),
        "yog-pipes:attach"
    );
}

#[test]
fn an_export_answers_its_arguments_by_name() {
    let (st, out) = serve(
        "scale",
        &args(|p| {
            21i32.pack(p);
            2i32.pack(p);
        }),
    );
    assert_eq!(st, yog_abi::status::OK);
    assert_eq!(read_frame::<i32>(&out), Some(42));
    let pipe = Pipe {
        id: 7,
        name: "old".into(),
    };
    let (_, out) = serve(
        "rename",
        &args(|p| {
            pipe.pack(p);
            "new".to_owned().pack(p);
        }),
    );
    assert_eq!(
        read_frame::<Pipe>(&out),
        Some(Pipe {
            id: 7,
            name: "new".into()
        })
    );
}

#[test]
fn a_panic_in_the_export_is_a_failed_call() {
    // A lone argument crosses as itself.
    let (st, _) = serve("explode", &yog_api::Message::to_bytes(&1u32));
    assert_eq!(st, yog_abi::status::FAILED);
    let (st, out) = serve("explode", &yog_api::Message::to_bytes(&0u32));
    assert_eq!(st, yog_abi::status::OK);
    assert_eq!(read_frame::<u32>(&out), Some(0));
    let (st, _) = serve("scale", &args(|p| 1i32.pack(p)));
    assert_eq!(st, yog_abi::status::BAD_PAYLOAD, "a missing argument");
}

#[test]
fn an_import_without_a_bus_answers_none() {
    assert_eq!(other::scale(21, 2), None);
}

/// Energy stored, in FE.
#[yog_export(implements = "test:energy/storage")]
pub fn stored() -> u64 {
    0
}

#[test]
fn an_export_carries_its_description() {
    let exports = yog_api::__yog_export_registry().lock();
    let entry = exports
        .iter()
        .find(|e| e.name == "stored")
        .expect("registered");
    assert_eq!(entry.doc, "Energy stored, in FE.");
    assert_eq!(entry.implements, ["test:energy/storage"]);
    let (_, answer) = (entry.shapes)();
    assert!(matches!(answer, yog_api::yog_data::Shape::Int { .. }));
}

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
pub struct NamedResponse {
    #[data(rename = "wire_key")]
    pub value: u32,
    #[data(default)]
    pub optional: Option<String>,
}

mod shadow {
    pub type Result<T, E> = (T, E);
}

type AliasedReply = Result<Option<Pipe>, String>;

mod custom_result {
    use yog_api::yog_data::{Reader, Schema, Shape, Value, ValueRef};

    pub struct Unschematized;
    pub struct Result<T, E>(std::marker::PhantomData<(T, E)>);

    impl<T, E> Schema for Result<T, E> {
        fn shape() -> Shape {
            Shape::Any
        }
        fn read(_: &ValueRef<'_>, _: &mut Reader<'_>) -> Option<Self> {
            Some(Self(std::marker::PhantomData))
        }
        fn write(&self) -> Value {
            Value::Null
        }
    }
}

import! {
    from "shape-probe" {
        pub fn actual() -> ::std::result::Result<Option<NamedResponse>, String>;
        pub fn shadowed() -> shadow::Result<i32, String>;
        pub fn ordinary() -> Pipe;
        pub fn aliased() -> AliasedReply;
        pub fn custom() -> custom_result::Result<custom_result::Unschematized, custom_result::Unschematized>;
    }
}

import! { from "empty-shape-probe" {} }

#[test]
fn offline_result_contracts_report_only_actual_result_payloads() {
    use yog_api::event::bus::ResultImportContract;
    use yog_api::yog_data::schema::{DefinitionDoc, ShapeNode};
    let contracts = other::__yog_import_result_contracts();
    let [contract] = contracts.as_slice() else {
        panic!("one declared Result: {contracts:?}");
    };
    assert_eq!(contract.address, "other:configure");
    assert_eq!(contract.success, Option::<SignalSpec>::shape().describe());
    assert_eq!(contract.error, String::shape().describe());
    let ShapeNode::Optional { of } = &contract.success.root else {
        panic!("expected nullable success");
    };
    let ShapeNode::Def { name } = of.as_ref() else {
        panic!("expected named record");
    };
    let Some(DefinitionDoc::Struct { fields, .. }) = contract.success.definition(name) else {
        panic!("expected record fields");
    };
    assert_eq!(
        fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["pipe", "modes", "optional"]
    );
    assert_eq!(
        Vec::<ResultImportContract>::from_bytes(&contracts.to_bytes()),
        Some(contracts)
    );
    let qualified = shape_probe::__yog_import_result_contracts();
    assert_eq!(qualified.len(), 2);
    assert_eq!(qualified[0].address, "shape-probe:actual");
    assert_eq!(
        qualified[0].success,
        Option::<NamedResponse>::shape().describe()
    );
    assert_eq!(qualified[0].error, String::shape().describe());
    let ShapeNode::Optional { of } = &qualified[0].success.root else {
        panic!("expected nullable response");
    };
    let ShapeNode::Def { name } = of.as_ref() else {
        panic!("expected named response");
    };
    let Some(DefinitionDoc::Struct { fields, .. }) = qualified[0].success.definition(name) else {
        panic!("expected actual schema fields");
    };
    assert_eq!(
        fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["wire_key", "optional"]
    );
    assert!(!fields[1].required);
    assert_eq!(qualified[1].address, "shape-probe:aliased");
    assert_eq!(qualified[1].success, Option::<Pipe>::shape().describe());
    assert_eq!(qualified[1].error, String::shape().describe());
    assert_eq!(shape_probe::__yog_import_contracts().len(), 5);
    assert!(empty_shape_probe::__yog_import_result_contracts().is_empty());
}

type NetworkId = u64;

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
pub struct ExactResource {
    pub kind: String,
    pub data: Vec<u8>,
}

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
#[data(rename_all = "camelCase")]
pub struct ExactStack {
    pub resource: ExactResource,
    #[data(rename = "wire_amount")]
    pub amount: NetworkId,
    pub native_index: usize,
    #[data(default)]
    pub limit: Option<u32>,
    #[data(skip)]
    pub cache: Vec<u64>,
}

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
pub struct ExactNetwork {
    pub network: u64,
    pub count: u32,
    pub contents: Vec<ExactStack>,
}

#[yog_export]
pub struct NestedUnsupported {
    pub mode: Mode,
}

#[yog_export]
pub struct RecursiveLayout {
    pub children: Vec<RecursiveLayout>,
}

type ExactReply = Result<Option<ExactNetwork>, String>;

import! {
    from "layout-probe" {
        pub fn exact() -> ExactReply;
        pub fn scalar() -> Result<u64, String>;
        pub fn machine_word() -> Result<usize, String>;
        pub fn unsupported() -> Result<NestedUnsupported, String>;
        pub fn recursive() -> Result<RecursiveLayout, String>;
        pub fn ordinary() -> ExactNetwork;
        pub fn shadowed() -> shadow::Result<i32, String>;
        pub fn custom() -> custom_result::Result<custom_result::Unschematized, custom_result::Unschematized>;
    }
}

import! {
    from "imported-layout" {
        pub struct LocalRecord {
            pub value: u16,
        }
        pub fn get() -> Result<LocalRecord, String>;
    }
}

#[test]
fn offline_exact_result_layouts_keep_nominal_widths_and_wire_names() {
    use RustLayout::{List, Optional, Record, Scalar};
    use yog_api::event::bus::{ResultImportLayout, RustLayout, RustScalar};
    let scalar = |scalar| Scalar { scalar };
    let layouts = layout_probe::__yog_import_result_layouts();
    assert_eq!(
        layouts
            .iter()
            .map(|l| l.address.as_str())
            .collect::<Vec<_>>(),
        [
            "layout-probe:exact",
            "layout-probe:scalar",
            "layout-probe:machine_word",
            "layout-probe:unsupported",
        ]
    );
    let Optional { of } = &layouts[0].success else {
        panic!("nullable record")
    };
    let Record { name, fields } = of.as_ref() else {
        panic!("record")
    };
    assert_eq!(name, "ExactNetwork");
    assert_eq!(fields[0].layout, scalar(RustScalar::U64));
    assert_eq!(fields[1].layout, scalar(RustScalar::U32));
    let List { of } = &fields[2].layout else {
        panic!("list")
    };
    let Record { name, fields } = of.as_ref() else {
        panic!("nested record")
    };
    assert_eq!(name, "ExactStack");
    assert_eq!(fields.len(), 4);
    assert_eq!(fields[1].rust_name, "amount");
    assert_eq!(fields[1].wire_name, "wire_amount");
    assert_eq!(fields[1].layout, scalar(RustScalar::U64));
    assert_eq!(fields[2].wire_name, "nativeIndex");
    assert_eq!(fields[2].layout, scalar(RustScalar::Usize));
    assert!(!fields[3].required);
    assert_eq!(
        fields[3].layout,
        Optional {
            of: Box::new(scalar(RustScalar::U32))
        }
    );
    let Record { fields, .. } = &fields[0].layout else {
        panic!("nested resource")
    };
    assert_eq!(fields[0].layout, scalar(RustScalar::String));
    assert_eq!(
        fields[1].layout,
        List {
            of: Box::new(scalar(RustScalar::U8))
        }
    );
    assert_eq!(layouts[0].error, scalar(RustScalar::String));
    assert_eq!(layouts[1].success, scalar(RustScalar::U64));
    assert_eq!(layouts[2].success, scalar(RustScalar::Usize));
    assert_eq!(
        Vec::<ResultImportLayout>::from_bytes(&layouts.to_bytes()),
        Some(layouts)
    );
    // The descriptor API still reports schemas for cyclic records; only
    // acyclic layouts (including data enums) have exact metadata.
    assert_eq!(layout_probe::__yog_import_contracts().len(), 8);
    assert_eq!(layout_probe::__yog_import_result_contracts().len(), 5);
    let imported = imported_layout::__yog_import_result_layouts();
    let Record { fields, .. } = &imported[0].success else {
        panic!("import-defined record")
    };
    assert_eq!(fields[0].layout, scalar(RustScalar::U16));
    let other_layouts = other::__yog_import_result_layouts();
    assert_eq!(other_layouts.len(), 1);
    assert_eq!(other_layouts[0].address, "other:configure");
    assert!(empty_shape_probe::__yog_import_result_layouts().is_empty());
}

#[test]
fn offline_request_layouts_retain_ordered_types_and_names() {
    use yog_api::event::bus::{ImportRequestLayout, RustLayout, RustScalar};
    let scalar = |scalar| RustLayout::Scalar { scalar };
    let layouts = other::__yog_import_request_layouts();
    assert_eq!(layouts.len(), 7); // SignalSpec contains a supported data enum.
    let scale = layouts.iter().find(|l| l.address == "other:scale").unwrap();
    assert_eq!(scale.parameters[0].name, "v");
    assert_eq!(scale.parameters[1].name, "by");
    assert!(
        scale
            .parameters
            .iter()
            .all(|p| p.layout == scalar(RustScalar::I32))
    );
    let rename = layouts
        .iter()
        .find(|l| l.address == "other:rename")
        .unwrap();
    let RustLayout::Record { name, fields } = &rename.parameters[0].layout else {
        panic!("named record argument")
    };
    assert_eq!(name, "Pipe");
    assert_eq!(fields[0].wire_name, "id");
    assert_eq!(fields[0].layout, scalar(RustScalar::U32));
    assert_eq!(rename.parameters[1].layout, scalar(RustScalar::String));
    assert_eq!(
        layouts
            .iter()
            .find(|l| l.address == "other:stored")
            .unwrap()
            .parameters,
        []
    );
    let keyword = layouts
        .iter()
        .find(|l| l.address == "other:keyword")
        .unwrap();
    assert_eq!(keyword.parameters[0].name, "type");
    assert_eq!(keyword.parameters[0].layout, scalar(RustScalar::U8));
    assert_eq!(
        Vec::<ImportRequestLayout>::from_bytes(&layouts.to_bytes()),
        Some(layouts)
    );
    assert_eq!(layout_probe::__yog_import_request_layouts().len(), 8);
    assert!(empty_shape_probe::__yog_import_request_layouts().is_empty());
}

type PositionalReply = Result<Option<(u64, Vec<(u16, NamedResponse)>, bool)>, String>;

import! {
    from "tuple-layout-probe" {
        pub fn exchange(value: (u8, u64), nested: (String, bool, Option<u16>, NamedResponse)) -> PositionalReply;
        pub fn unsupported(value: (u8, Mode)) -> Result<u8, String>;
        pub fn cyclic(value: (RecursiveLayout, u16)) -> Result<u8, String>;
    }
}

#[test]
fn tuple_layout_uses_actual_element_schemas_without_inventing_records() {
    use yog_api::event::bus::{ImportMetadata, RustLayout, RustScalar};
    use yog_api::yog_data::schema::ShapeNode;

    let requests = tuple_layout_probe::__yog_import_request_layouts();
    let [request, tagged] = requests.as_slice() else {
        panic!("two supported exact requests: {requests:?}");
    };
    assert_eq!(tagged.address, "tuple-layout-probe:unsupported");
    let RustLayout::Tuple { items } = &tagged.parameters[0].layout else {
        panic!("expected pair with data enum");
    };
    assert!(matches!(items[1].layout, RustLayout::TaggedEnum { .. }));
    let RustLayout::Tuple { items } = &request.parameters[0].layout else {
        panic!("expected positional pair");
    };
    assert_eq!(items.len(), 2);
    assert_eq!(
        items[0].layout,
        RustLayout::Scalar {
            scalar: RustScalar::U8
        }
    );
    assert_eq!(
        items[1].layout,
        RustLayout::Scalar {
            scalar: RustScalar::U64
        }
    );
    assert_eq!(items[0].shape, u8::shape().describe());
    assert_eq!(items[1].shape, u64::shape().describe());
    let RustLayout::Tuple { items } = &request.parameters[1].layout else {
        panic!("expected positional quadruple");
    };
    assert_eq!(items.len(), 4);
    assert_eq!(items[3].shape, NamedResponse::shape().describe());

    let result_layouts = tuple_layout_probe::__yog_import_result_layouts();
    let RustLayout::Optional { of } = &result_layouts[0].success else {
        panic!("expected optional triple");
    };
    let RustLayout::Tuple { items } = of.as_ref() else {
        panic!("expected triple");
    };
    assert_eq!(items.len(), 3);
    assert_eq!(
        items[1].shape,
        Vec::<(u16, NamedResponse)>::shape().describe()
    );
    let RustLayout::List { of } = &items[1].layout else {
        panic!("expected list of pairs");
    };
    let RustLayout::Tuple { items } = of.as_ref() else {
        panic!("expected nested pair");
    };
    assert_eq!(items[1].shape, NamedResponse::shape().describe());

    let contracts = tuple_layout_probe::__yog_import_result_contracts();
    let ShapeNode::Optional { of } = &contracts[0].success.root else {
        panic!("expected optional");
    };
    assert!(matches!(of.as_ref(), ShapeNode::List { of } if matches!(of.as_ref(), ShapeNode::Any)));
    let metadata = ImportMetadata {
        contracts: tuple_layout_probe::__yog_import_contracts(),
        requests,
        result_contracts: contracts,
        result_layouts,
        object_interfaces: None,
        object_templates: None,
        object_results: None,
    };
    assert_eq!(
        ImportMetadata::from_bytes(&metadata.to_bytes()),
        Some(metadata)
    );
}

#[yog_export]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VerifiedMode {
    Standby,
    #[data(rename = "wire-active")]
    Active,
}

import! {
    from "unit-enum-probe" {
        pub fn mode(value: VerifiedMode) -> Result<VerifiedMode, String>;
    }
}

#[test]
fn unit_enum_layout_uses_compiled_wire_names() {
    use yog_api::event::bus::{RustEnumVariant, RustLayout};
    let requests = unit_enum_probe::__yog_import_request_layouts();
    let [request] = requests.as_slice() else {
        panic!("expected one checked enum contract")
    };
    let RustLayout::UnitEnum { name, variants } = &request.parameters[0].layout else {
        panic!("expected exact unit enum layout");
    };
    let yog_api::yog_data::Shape::Enum(schema) = VerifiedMode::shape() else {
        panic!("expected schema enum")
    };
    assert_eq!(name, schema.name);
    assert!(schema.tag.is_none());
    assert_eq!(
        variants,
        &vec![
            RustEnumVariant {
                rust_name: "Standby".into(),
                wire_name: schema.variants[0].name.into()
            },
            RustEnumVariant {
                rust_name: "Active".into(),
                wire_name: "wire-active".into()
            },
        ]
    );
    assert_eq!(
        unit_enum_probe::__yog_import_result_layouts()[0].success,
        request.parameters[0].layout
    );
    assert_eq!(
        VerifiedMode::from_bytes(&VerifiedMode::Active.to_bytes()).unwrap(),
        VerifiedMode::Active
    );
}

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
struct TaggedPosition {
    #[data(rename = "world")]
    dimension: String,
    coordinate: i32,
}

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
#[data(tag = "case")]
enum TaggedMode {
    Idle,
    #[data(rename = "signal-level")]
    Signal {
        channels: u16,
        #[data(rename = "loss")]
        attenuation: u8,
    },
    Text(String),
    Position(TaggedPosition),
}

import! {
    from "tagged-enum-probe" {
        pub fn mode(value: TaggedMode) -> Result<TaggedMode, String>;
    }
}

#[test]
fn tagged_enum_layout_retains_source_payload_and_wire_names() {
    use yog_api::event::bus::{RustLayout, RustScalar, RustVariantLayout};
    let requests = tagged_enum_probe::__yog_import_request_layouts();
    let [request] = requests.as_slice() else {
        panic!("expected checked tagged enum contract")
    };
    let RustLayout::TaggedEnum {
        name,
        tag,
        variants,
    } = &request.parameters[0].layout
    else {
        panic!("expected tagged enum layout");
    };
    assert_eq!(name, "TaggedMode");
    assert_eq!(tag, "case");
    assert_eq!(variants.len(), 4);
    assert_eq!(variants[1].rust_name, "Signal");
    assert_eq!(variants[1].wire_name, "signal-level");
    assert!(matches!(variants[0].payload, RustVariantLayout::Unit));
    let RustVariantLayout::Named { fields } = &variants[1].payload else {
        panic!("expected named case")
    };
    assert_eq!(fields[0].rust_name, "channels");
    assert_eq!(
        fields[0].layout,
        RustLayout::Scalar {
            scalar: RustScalar::U16
        }
    );
    assert_eq!(fields[1].rust_name, "attenuation");
    assert_eq!(fields[1].wire_name, "loss");
    assert_eq!(
        fields[1].layout,
        RustLayout::Scalar {
            scalar: RustScalar::U8
        }
    );
    let RustVariantLayout::Wrapped { layout, .. } = &variants[2].payload else {
        panic!("expected wrapped scalar")
    };
    assert_eq!(
        layout.as_ref(),
        &RustLayout::Scalar {
            scalar: RustScalar::String
        }
    );
    let RustVariantLayout::Wrapped { layout, .. } = &variants[3].payload else {
        panic!("expected wrapped record")
    };
    let RustLayout::Record { fields, .. } = layout.as_ref() else {
        panic!("expected record payload")
    };
    assert_eq!(fields[0].wire_name, "world");
    assert_eq!(
        fields[1].layout,
        RustLayout::Scalar {
            scalar: RustScalar::I32
        }
    );
    assert_eq!(
        tagged_enum_probe::__yog_import_result_layouts()[0].success,
        request.parameters[0].layout
    );
    assert_eq!(
        RustLayout::from_bytes(&request.parameters[0].layout.to_bytes()),
        Some(request.parameters[0].layout.clone())
    );
    for value in [
        TaggedMode::Idle,
        TaggedMode::Signal {
            channels: 256,
            attenuation: 255,
        },
        TaggedMode::Text("Омск 🧪".into()),
        TaggedMode::Position(TaggedPosition {
            dimension: "world".into(),
            coordinate: i32::MIN,
        }),
    ] {
        assert_eq!(TaggedMode::from_bytes(&value.to_bytes()), Some(value));
    }
}

#[yog_export]
#[derive(Debug, Clone, PartialEq)]
enum RecursiveTagged {
    Leaf,
    Children(Vec<RecursiveTagged>),
}

import! {
    from "recursive-tagged-probe" {
        pub fn echo(value: RecursiveTagged) -> Result<RecursiveTagged, String>;
    }
}

#[test]
fn recursive_tagged_enum_remains_unverified_without_losing_schema() {
    let descriptor = recursive_tagged_probe::__yog_import_metadata();
    assert_eq!(descriptor.contracts.len(), 1);
    assert_eq!(descriptor.result_contracts.len(), 1);
    assert!(descriptor.requests.is_empty());
    assert!(descriptor.result_layouts.is_empty());
    let value = RecursiveTagged::Children(vec![RecursiveTagged::Leaf]);
    assert_eq!(RecursiveTagged::from_bytes(&value.to_bytes()), Some(value));
}
