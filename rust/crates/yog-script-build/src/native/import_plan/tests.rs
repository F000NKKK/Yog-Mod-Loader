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

#[test]
fn verified_contract_attaches_to_an_authored_native_call() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
mod Caller {
    public static u64 Read(string key) {
        let reply = Imports.Info(key);
        if (reply == null) { return 1u64; }
        if (reply.IsErr()) { return 2u64; }
        let entry: Reply? = reply.Unwrap();
        if (entry == null) { return 3u64; }
        return entry.Amount;
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:info",
        class_name: "Imports",
        optional_transport: true,
    };
    let output = lower_project_with_imports(&files, &[spec]).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(output.code.contains("yog_verified_import_0::invoke"));
    assert!(output.code.contains("call_export_record_result"));
    assert!(output.code.contains(".part_0"));
    assert!(output.requires_sdk());
}

#[test]
fn verified_contract_rejects_authored_generated_file_collision() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Reply.ys",
        text: "public record Reply(i32 Amount);",
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:info",
        class_name: "Imports",
        optional_transport: true,
    };
    assert!(lower_project_with_imports(&files, &[spec]).is_err());
}

#[test]
fn verified_record_cannot_escape_a_direct_temporary_result() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
mod Caller {
    public static u64 Read(string key) {
        let entry = Imports.Info(key).Unwrap();
        if (entry == null) { return 0u64; }
        return entry.Amount;
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:info",
        class_name: "Imports",
        optional_transport: false,
    };
    assert!(lower_project_with_imports(&files, &[spec]).is_err());
}
