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
        assert_eq!(
            ObjectImports::from_metadata("probe", &decoded)
                .unwrap()
                .views()
                .count(),
            0
        );
    }
}
