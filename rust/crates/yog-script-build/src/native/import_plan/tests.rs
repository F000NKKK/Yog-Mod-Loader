use super::*;
use yog_api::{import, yog_export};

#[yog_export]
struct Reply {
    #[data(rename = "amount-count")]
    amount: u64,
    #[data(default)]
    note: Option<String>,
}

#[yog_export]
struct Defaulted {
    #[data(default)]
    count: i32,
}

import! {
    from "native-probe" {
        pub fn info(key: String) -> std::result::Result<Option<Reply>, String>;
        pub fn guessed() -> std::result::Result<Defaulted, String>;
        pub fn scalar() -> std::result::Result<u64, String>;
    }
}

#[test]
fn exact_native_wire_keys_widths_and_transport() {
    let metadata = native_probe::__yog_import_metadata();
    let plan =
        NativeImportPlan::from_metadata(&metadata, "native-probe:info", "Imports", true).unwrap();
    assert!(
        plan.rust
            .contains("#[data(rename = \"amount-count\")]\n    pub part_0: u64")
    );
    assert!(plan.rust.contains("#[data(rename = \"note\", default)]"));
    assert!(plan.rust.contains("call_export_record_result::<_, ::std::option::Option<YogImportWire0>, ::std::string::String>"));
    assert!(plan.rust.contains("&part_0)"));
    let required =
        NativeImportPlan::from_metadata(&metadata, "native-probe:info", "Imports", false).unwrap();
    assert!(required.rust.contains(".expect("));
    let scalar =
        NativeImportPlan::from_metadata(&metadata, "native-probe:scalar", "Imports", true).unwrap();
    assert!(
        scalar
            .rust
            .contains("call_export_result::<_, u64, ::std::string::String>")
    );
    assert!(!scalar.rust.contains("call_export_record_result"));
}

#[test]
fn refused_provider_defaults_are_not_invented() {
    let metadata = native_probe::__yog_import_metadata();
    assert!(
        NativeImportPlan::from_metadata(&metadata, "native-probe:guessed", "Imports", true)
            .err()
            .unwrap()
            .contains("unsupported provider constraints")
    );
}
