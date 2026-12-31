use super::*;
use crate::interop::decode_import_metadata;
use yog_data::Schema;
use yog_event::bus::{
    ImportContract, ImportRequestLayout, ResultImportContract, ResultImportLayout,
};
use yog_script_analyze::{Type, describe_object_interface, parse};

fn compiled_views() -> Vec<ObjectInterface> {
    let source = r#"
namespace Probe;
public interface IRoot<T> { T Next(T amount); T Current { get; set; } }
public interface ILeft : IRoot<i32> {}
public interface IRight : IRoot<i32> {}
public interface IDiamond : ILeft, IRight {}
public interface IWide : IRoot<i64> {}
"#;
    let parsed = parse("Contract.ys", source);
    assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    ["ILeft", "IDiamond", "IWide"]
        .into_iter()
        .map(|name| {
            describe_object_interface("Contract.ys", source, &parsed.file, &[], &Type::own(name))
                .unwrap()
        })
        .collect()
}

fn snapshot() -> ImportMetadata {
    ImportMetadata {
        contracts: vec![],
        requests: vec![],
        result_contracts: vec![],
        result_layouts: vec![],
        object_interfaces: Some(compiled_views()),
        object_templates: None,
        object_results: None,
    }
}

#[test]
fn checked_closed_contracts_roundtrip_and_bind_exact_inherited_slots() {
    let snapshot = snapshot();
    let binary = yog_data::to_bytes(&snapshot);
    let text = yog_data::to_text(&snapshot);
    for encoded in [binary.as_slice(), text.as_bytes()] {
        let decoded = decode_import_metadata(encoded).unwrap();
        assert_eq!(decoded, snapshot);
        let index = ObjectImports::from_metadata("probe", &decoded).unwrap();
        let left = "Probe.ILeft";
        let diamond = "Probe.IDiamond";
        let wide = "Probe.IWide";
        let narrow_slot = "Probe.IRoot<i32>::Next(i32):i32";
        let wide_slot = "Probe.IRoot<i64>::Next(i64):i64";
        assert_eq!(index.views().count(), 3);
        assert_eq!(index.view(diamond).unwrap().members.len(), 3);
        assert_eq!(
            index.member(left, narrow_slot),
            index.member(diamond, narrow_slot)
        );
        assert_ne!(
            index.address(left, narrow_slot),
            index.address(diamond, narrow_slot)
        );
        assert_eq!(
            index.address(wide, wide_slot),
            yog_ids::object_method_address("probe", wide, wide_slot)
        );
        assert!(index.member(wide, narrow_slot).is_none());
        assert!(index.member(diamond, "Next(i32):i32").is_none());
        assert!(index.address("Probe.IRoot<i32>", narrow_slot).is_none());
        assert!(
            index
                .member(diamond, "Probe.IRoot<i32>::get:Current():i32")
                .is_some()
        );
        assert!(
            index
                .member(diamond, "Probe.IRoot<i32>::set:Current(i32):void")
                .is_some()
        );
    }
}

#[test]
fn refuses_duplicate_and_conflicting_slots_instead_of_selecting_first() {
    let mut invalid = snapshot();
    let views = invalid.object_interfaces.as_mut().unwrap();
    views.push(views[0].clone());
    assert!(
        ObjectImports::from_metadata("probe", &invalid)
            .unwrap_err()
            .contains("duplicate object interface")
    );
    let mut invalid = snapshot();
    let member = invalid.object_interfaces.as_ref().unwrap()[0].members[0].clone();
    invalid.object_interfaces.as_mut().unwrap()[0]
        .members
        .push(member);
    assert!(
        ObjectImports::from_metadata("probe", &invalid)
            .unwrap_err()
            .contains("duplicate object member")
    );
    let mut invalid = snapshot();
    let member = invalid.object_interfaces.as_mut().unwrap()[0]
        .members
        .iter_mut()
        .find(|member| member.name == "Next")
        .unwrap();
    member.parameters[0].0 = "different".into();
    assert!(
        ObjectImports::from_metadata("probe", &invalid)
            .unwrap_err()
            .contains("conflicting declaration")
    );
    assert!(ObjectImports::from_metadata("bad:provider", &snapshot()).is_err());
}

#[test]
fn previous_function_only_metadata_still_decodes_without_object_views() {
    #[derive(Schema)]
    #[data(crate = "yog_data")]
    struct LegacyMetadata {
        contracts: Vec<ImportContract>,
        requests: Vec<ImportRequestLayout>,
        result_contracts: Vec<ResultImportContract>,
        result_layouts: Vec<ResultImportLayout>,
    }
    yog_api::import! {
        from "legacy-probe" {
            pub fn get_count(delta: i32) -> Result<i32, String>;
        }
    }
    let current = legacy_probe::__yog_import_metadata();
    let legacy = LegacyMetadata {
        contracts: current.contracts.clone(),
        requests: current.requests.clone(),
        result_contracts: current.result_contracts.clone(),
        result_layouts: current.result_layouts.clone(),
    };
    let bytes = yog_data::to_bytes(&legacy);
    let source = yog_data::to_text(&legacy);
    // An ordinary function-only package must remain readable by the old CLI.
    assert_eq!(yog_data::to_bytes(&current), bytes);
    assert_eq!(yog_data::to_text(&current), source);
    for encoded in [bytes.as_slice(), source.as_bytes()] {
        let decoded = decode_import_metadata(encoded).unwrap();
        assert_eq!(decoded, current);
        assert!(decoded.object_interfaces.is_none());
        assert!(decoded.object_templates.is_none());
        assert_eq!(
            ObjectImports::from_metadata("probe", &decoded)
                .unwrap()
                .views()
                .count(),
            0
        );
    }
}

fn factory_snapshot() -> ImportMetadata {
    use yog_event::bus::Descriptor;
    let mut metadata = snapshot();
    let result = |name: &str, identity: &str, nullable| ObjectResultContract {
        address: format!("probe:{name}"),
        identity: identity.into(),
        nullable,
    };
    let results = vec![
        result("open", "Probe.ILeft", false),
        result("find", "Probe.IDiamond", true),
    ];
    metadata.contracts = results
        .iter()
        .map(|r| ImportContract {
            descriptor: Descriptor {
                address: r.address.clone(),
                kind: AddressKind::Service,
                doc: String::new(),
                shape: bool::shape().describe(),
                reply: Some(if r.nullable {
                    Option::<ObjectLease>::shape().describe()
                } else {
                    ObjectLease::shape().describe()
                }),
                interfaces: vec![],
            },
            parameters: vec!["present".into()],
        })
        .collect();
    metadata.object_results = Some(results);
    metadata
}

#[test]
fn object_results_bind_the_closed_view_and_not_a_wire_record() {
    use crate::interop::GeneratedImport;
    let metadata = factory_snapshot();
    for bytes in [
        yog_data::to_bytes(&metadata),
        yog_data::to_text(&metadata).into_bytes(),
    ] {
        let decoded = decode_import_metadata(&bytes).unwrap();
        assert_eq!(decoded, metadata);
        let index = ObjectImports::from_metadata("probe", &decoded).unwrap();
        assert_eq!(index.results().count(), 2);
        let open = index.result("probe:open").unwrap();
        assert_eq!(open.identity, "Probe.ILeft");
        assert!(!open.nullable);
        let find = index.result("probe:find").unwrap();
        assert_eq!(find.identity, "Probe.IDiamond");
        assert!(find.nullable);
        assert!(index.result("other:find").is_none());
        assert!(index.result("probe:unknown").is_none());
        for address in ["probe:open", "probe:find"] {
            assert!(
                GeneratedImport::from_metadata(&decoded, address, "Probe", true)
                    .unwrap_err()
                    .contains("live object result")
            );
        }
    }
}

#[test]
fn invalid_object_result_contracts_are_rejected_before_codegen() {
    let candidate = factory_snapshot();
    let rejected = |change: fn(&mut ImportMetadata)| {
        let mut metadata = candidate.clone();
        change(&mut metadata);
        assert!(ObjectImports::from_metadata("probe", &metadata).is_err());
    };
    rejected(|m| m.object_results.as_mut().unwrap()[0].identity = "Probe.IRoot<i32>".into());
    rejected(|m| m.object_results.as_mut().unwrap()[0].identity = "Probe.I<$0>".into());
    rejected(|m| m.object_results.as_mut().unwrap()[0].address = "other:open".into());
    rejected(|m| m.object_results.as_mut().unwrap()[0].address = "probe:".into());
    rejected(|m| m.object_results.as_mut().unwrap()[0].nullable = true);
    rejected(|m| m.object_results.as_mut().unwrap()[1].nullable = false);
    rejected(|m| m.contracts[0].descriptor.reply = Some(String::shape().describe()));
    rejected(|m| m.contracts[0].descriptor.kind = AddressKind::Event);
    rejected(|m| {
        m.contracts.remove(0);
    });
    rejected(|m| m.contracts.push(m.contracts[0].clone()));
    rejected(|m| {
        let results = m.object_results.as_mut().unwrap();
        results.push(results[0].clone());
    });
}

#[test]
fn previous_object_view_metadata_remains_byte_identical() {
    #[derive(Schema)]
    #[data(crate = "yog_data")]
    struct PreviousObjectMetadata {
        contracts: Vec<ImportContract>,
        requests: Vec<ImportRequestLayout>,
        result_contracts: Vec<ResultImportContract>,
        result_layouts: Vec<ResultImportLayout>,
        object_interfaces: Option<Vec<ObjectInterface>>,
        object_templates: Option<Vec<ObjectInterfaceTemplate>>,
    }
    let metadata = snapshot();
    let previous = PreviousObjectMetadata {
        contracts: metadata.contracts.clone(),
        requests: metadata.requests.clone(),
        result_contracts: metadata.result_contracts.clone(),
        result_layouts: metadata.result_layouts.clone(),
        object_interfaces: metadata.object_interfaces.clone(),
        object_templates: metadata.object_templates.clone(),
    };
    assert_eq!(yog_data::to_bytes(&metadata), yog_data::to_bytes(&previous));
    assert_eq!(yog_data::to_text(&metadata), yog_data::to_text(&previous));
    assert_eq!(
        decode_import_metadata(&yog_data::to_bytes(&previous)).unwrap(),
        metadata
    );
}

fn collection_templates() -> Vec<ObjectInterfaceTemplate> {
    let source = "namespace Probe; public record struct Row(i64 Id);";
    let parsed = parse("Contract.ys", source);
    ["ICollection", "IEnumerable", "IEnumerator"]
        .into_iter()
        .map(|name| {
            yog_script_analyze::describe_object_interface_template(
                "Contract.ys",
                source,
                &parsed.file,
                &[],
                name,
                1,
            )
            .unwrap()
        })
        .collect()
}

#[test]
fn actual_collection_templates_roundtrip_without_becoming_live_views() {
    let mut snapshot = snapshot();
    let templates = collection_templates();
    snapshot.object_templates = Some(templates.clone());
    let bytes = yog_data::to_bytes(&snapshot);
    let source = yog_data::to_text(&snapshot);
    for encoded in [bytes.as_slice(), source.as_bytes()] {
        let decoded = decode_import_metadata(encoded).unwrap();
        assert_eq!(decoded, snapshot);
        let index = ObjectImports::from_metadata("probe", &decoded).unwrap();
        assert_eq!(index.templates().count(), 3);
        for template in &templates {
            assert_eq!(index.template(&template.identity), Some(template));
            assert!(index.view(&template.identity).is_none());
            for member in &template.members {
                assert!(
                    index
                        .address(&template.identity, &member.dispatch_signature())
                        .is_none()
                );
            }
        }
        let collection = index
            .template("System.Collections.Generic.ICollection<$0>")
            .unwrap();
        assert_eq!(
            collection.bases,
            ["System.Collections.Generic.IEnumerable<$0>"]
        );
        assert!(
            collection
                .members
                .iter()
                .any(|m| m.signature() == "Add($0):void")
        );
        let enumerable = index
            .template("System.Collections.Generic.IEnumerable<$0>")
            .unwrap();
        assert_eq!(
            enumerable.generics[0].variance,
            Some(yog_event::bus::ObjectVariance::Out)
        );
        assert_eq!(
            enumerable.members[0].result,
            "System.Collections.Generic.IEnumerator<$0>"
        );
        let cursor = index
            .template("System.Collections.Generic.IEnumerator<$0>")
            .unwrap();
        assert_eq!(cursor.bases, ["System.IDisposable"]);
        assert!(
            cursor
                .members
                .iter()
                .any(|m| m.signature() == "get:Current():$0")
        );
    }
}

#[test]
fn malformed_template_and_open_dispatch_are_refused() {
    let mut snapshot = snapshot();
    let templates = collection_templates();
    let collection = templates[0].clone();
    snapshot.object_templates = Some(vec![collection.clone(), collection.clone()]);
    assert!(ObjectImports::from_metadata("probe", &snapshot).is_err());
    let mut invalid = collection.clone();
    invalid.members[0].result = "$1".into();
    snapshot.object_templates = Some(vec![invalid]);
    assert!(ObjectImports::from_metadata("probe", &snapshot).is_err());
    let mut invalid = collection.clone();
    invalid.members[0].declared_by = "Other.Contract".into();
    snapshot.object_templates = Some(vec![invalid]);
    assert!(ObjectImports::from_metadata("probe", &snapshot).is_err());
    let open = ObjectInterface {
        identity: collection.identity.clone(),
        members: collection.members,
    };
    assert!(open.address("probe", &open.members[0]).is_none());
    snapshot.object_templates = None;
    snapshot.object_interfaces = Some(vec![open]);
    assert!(ObjectImports::from_metadata("probe", &snapshot).is_err());
}

#[test]
fn method_templates_keep_scoped_generic_contracts_and_reject_open_dispatch() {
    let source = r#"
namespace Probe;
public interface IStore<T> {
    readonly R Convert<R>(in T value, ref R target) where R : class;
}
"#;
    let parsed = parse("Contract.ys", source);
    let template = yog_script_analyze::describe_object_interface_template(
        "Contract.ys",
        source,
        &parsed.file,
        &[],
        "IStore",
        1,
    )
    .unwrap();
    let mut snapshot = snapshot();
    snapshot.object_templates = Some(vec![template.clone()]);
    for encoded in [
        yog_data::to_bytes(&snapshot),
        yog_data::to_text(&snapshot).into_bytes(),
    ] {
        let decoded = decode_import_metadata(&encoded).unwrap();
        assert_eq!(decoded, snapshot);
        let index = ObjectImports::from_metadata("probe", &decoded).unwrap();
        assert_eq!(index.template(&template.identity), Some(&template));
    }
    let mut invalid = template.clone();
    invalid.members[0].result = "$2".into();
    snapshot.object_templates = Some(vec![invalid]);
    assert!(ObjectImports::from_metadata("probe", &snapshot).is_err());
    let mut invalid = template.clone();
    invalid.members[0]
        .declaration
        .as_mut()
        .unwrap()
        .passes
        .pop();
    snapshot.object_templates = Some(vec![invalid]);
    assert!(ObjectImports::from_metadata("probe", &snapshot).is_err());

    let mut member = template.members[0].clone();
    member.declared_by = "Probe.IStore<i32>".into();
    member.parameters = vec![
        ("value".into(), "i32".into()),
        ("target".into(), "i64".into()),
    ];
    member.result = "i64".into();
    let view = ObjectInterface {
        identity: member.declared_by.clone(),
        members: vec![member.clone()],
    };
    assert!(view.address("probe", &member).is_none());
    snapshot.object_templates = None;
    snapshot.object_interfaces = Some(vec![view]);
    assert!(ObjectImports::from_metadata("probe", &snapshot).is_err());
}

#[test]
fn old_closed_member_encoding_is_unchanged() {
    #[derive(yog_data::Schema)]
    #[data(crate = "yog_data")]
    struct LegacyMember {
        declared_by: String,
        kind: yog_event::bus::ObjectMemberKind,
        name: String,
        parameters: Vec<(String, String)>,
        result: String,
    }
    let legacy = LegacyMember {
        declared_by: "Probe.IFoo".into(),
        kind: yog_event::bus::ObjectMemberKind::Method,
        name: "Run".into(),
        parameters: vec![("value".into(), "i32".into())],
        result: "bool".into(),
    };
    let current = ObjectMember {
        declared_by: legacy.declared_by.clone(),
        kind: legacy.kind,
        name: legacy.name.clone(),
        parameters: legacy.parameters.clone(),
        result: legacy.result.clone(),
        declaration: None,
    };
    assert_eq!(yog_data::to_bytes(&current), yog_data::to_bytes(&legacy));
    assert_eq!(yog_data::to_text(&current), yog_data::to_text(&legacy));
}

fn declaration_template(source: &str, name: &str, arity: usize) -> ObjectInterfaceTemplate {
    let parsed = parse("Contract.ys", source);
    assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    yog_script_analyze::describe_object_interface_template(
        "Contract.ys",
        source,
        &parsed.file,
        &[],
        name,
        arity,
    )
    .unwrap()
}

fn generated_declaration(
    template: ObjectInterfaceTemplate,
) -> Result<crate::interop::GeneratedFile, String> {
    let identity = template.identity.clone();
    let mut snapshot = snapshot();
    snapshot.object_templates = Some(vec![template]);
    ObjectImports::from_metadata("probe", &snapshot)?.declaration(&identity)
}

#[test]
fn generated_authored_generic_declaration_roundtrips_with_real_checker() {
    let dependency = r#"
namespace Probe;
public interface IMarker<T> {}
public interface IParent<T> {}
"#;
    let source = format!(
        r#"{dependency}
public interface IStore<T> : IParent<System.Collections.Generic.List<T>> {{
    readonly R Convert<R>(in T value, ref R target) where R : class, IMarker<T>;
    T Convert(T value);
    void Take(out T result);
    void Replace(move T value);
    i32 Count(params T[] values);
    async System.Threading.Tasks.Task<T> Fetch();
    T Current {{ get; set; }}
    T this[i32 index] {{ get; set; }}
    T this[i64 index] {{ get; }}
    (i32, T?) Nested(T[,] values);
}}
"#
    );
    let mut original = declaration_template(&source, "IStore", 1);
    let generated = generated_declaration(original.clone()).unwrap();
    assert_eq!(generated.name, "IStore.g.ys");
    assert!(generated.source.contains("T this[i32 index] { get; set; }"));
    assert!(generated.source.contains("T this[i64 index] { get; }"));
    assert!(generated.source.contains(
        "readonly R Convert<R>(in T value, ref R target) where R : class, Probe.IMarker<T>;"
    ));
    assert!(
        generated
            .source
            .contains("async System.Threading.Tasks.Task<T> Fetch();")
    );
    assert!(generated.source.contains("i32 Count(params T[] values);"));
    let sibling = parse("Dependencies.ys", dependency);
    let parsed = parse(&generated.name, &generated.source);
    assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    let mut checked = yog_script_analyze::describe_object_interface_template(
        &generated.name,
        &generated.source,
        &parsed.file,
        &[&sibling.file.decls],
        "IStore",
        1,
    )
    .unwrap();
    original.members.sort_by_key(ObjectMember::signature);
    checked.members.sort_by_key(ObjectMember::signature);
    assert_eq!(checked, original);
}

#[test]
fn generated_variance_constraints_and_keyword_names_roundtrip() {
    let source = r#"
namespace Probe;
public interface IMarker {}
public interface IValue<out T> where T : class, IMarker {
    T @new();
}
"#;
    let original = declaration_template(source, "IValue", 1);
    let generated = generated_declaration(original.clone()).unwrap();
    assert!(
        generated
            .source
            .contains("IValue<out T> where T : class, Probe.IMarker")
    );
    assert!(generated.source.contains("T @new();"));
    let sibling = parse("Marker.ys", "namespace Probe; public interface IMarker {}");
    let parsed = parse(&generated.name, &generated.source);
    let checked = yog_script_analyze::describe_object_interface_template(
        &generated.name,
        &generated.source,
        &parsed.file,
        &[&sibling.file.decls],
        "IValue",
        1,
    )
    .unwrap();
    assert_eq!(checked, original);
}

#[test]
fn generated_declarations_refuse_source_injection_and_inconsistent_accessors() {
    let source = "public interface IStore<T> { T Current { get; set; } T Fetch(); }";
    let template = declaration_template(source, "IStore", 1);
    let mut bad = template.clone();
    bad.members
        .iter_mut()
        .find(|m| m.name == "Fetch")
        .unwrap()
        .result = "i32; } public interface Injected { i32".into();
    assert!(generated_declaration(bad).is_err());
    let mut bad = template.clone();
    bad.members
        .iter_mut()
        .find(|m| m.name == "Fetch")
        .unwrap()
        .result = "Prefix$0".into();
    assert!(generated_declaration(bad).is_err());
    let mut bad = template.clone();
    bad.members
        .iter_mut()
        .find(|m| m.name == "Fetch")
        .unwrap()
        .name = "Bad;".into();
    assert!(generated_declaration(bad).is_err());
    let mut bad = template;
    bad.members
        .iter_mut()
        .find(|m| m.kind == yog_event::bus::ObjectMemberKind::PropertySet)
        .unwrap()
        .parameters[0]
        .1 = "i32".into();
    assert!(generated_declaration(bad).is_err());
}

#[test]
fn actual_sdk_collection_templates_emit_readable_declarations() {
    let source = "public record struct Row(i64 Id);";
    for contract in [
        "ICollection",
        "IEnumerable",
        "IEnumerator",
        "IReadOnlySet",
        "IAsyncEnumerator",
    ] {
        let template = declaration_template(source, contract, 1);
        let file = generated_declaration(template).unwrap_or_else(|e| panic!("{contract}: {e}"));
        assert!(parse(&file.name, &file.source).problems.is_empty());
        assert!(
            file.source
                .contains(&format!("public interface {contract}<"))
        );
        if contract == "IReadOnlySet" {
            assert!(
                file.source.contains(
                    "readonly bool IsSubsetOf(in System.Collections.Generic.IEnumerable<T>"
                )
            );
        }
    }
}

#[test]
fn closed_input_slot_roundtrip_and_reject_malformed_shapes() {
    use yog_event::bus::{ObjectMemberKind, ObjectPass};
    let source = r#"
namespace Probe;
public interface IArg {}
public interface IConsumer { i32 Read(in IArg arg, i32 count); }
"#;
    let parsed = parse("Contract.ys", source);
    let view = describe_object_interface(
        "Contract.ys",
        source,
        &parsed.file,
        &[],
        &Type::own("IConsumer"),
    )
    .unwrap();
    let mut metadata = snapshot();
    metadata.object_interfaces = Some(vec![view.clone()]);
    let signature = "Probe.IConsumer::Read(in Probe.IArg,i32):i32";
    let binary = yog_data::to_bytes(&metadata);
    let text = yog_data::to_text(&metadata);
    for bytes in [binary.as_slice(), text.as_bytes()] {
        let decoded = decode_import_metadata(bytes).unwrap();
        assert_eq!(decoded, metadata);
        let index = ObjectImports::from_metadata("probe", &decoded).unwrap();
        assert_eq!(
            index.address(&view.identity, signature),
            view.address("probe", &view.members[0])
        );
        assert!(index.address(&view.identity, signature).is_some());
        assert!(
            index
                .address(&view.identity, "Probe.IConsumer::Read(Probe.IArg,i32):i32")
                .is_none()
        );
    }
    for case in 0..6 {
        let mut bad = metadata.clone();
        let view = &mut bad.object_interfaces.as_mut().unwrap()[0];
        let member = &mut view.members[0];
        let declaration = member.declaration.as_mut().unwrap();
        match case {
            0 => {
                declaration.passes.pop();
            }
            1 => declaration.passes[0] = Some(ObjectPass::Ref),
            2 => declaration.variadic = true,
            3 => declaration.asynchronous = true,
            4 => member.kind = ObjectMemberKind::IndexGet,
            5 => member.parameters[0].1 = "$0".into(),
            _ => unreachable!(),
        }
        assert!(!member.is_closed_slot());
        assert!(view.address("probe", &view.members[0]).is_none());
        assert!(ObjectImports::from_metadata("probe", &bad).is_err());
    }
}
