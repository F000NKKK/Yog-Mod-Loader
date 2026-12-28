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

#[yog_export]
struct NestedResource {
    id: String,
    data: Vec<u8>,
}

#[yog_export]
struct NestedStack {
    resource: NestedResource,
    amount: u64,
}

#[yog_export]
struct NestedReply {
    stacks: Vec<NestedStack>,
}

import! {
    from "native-probe" {
        pub fn info(key: String) -> std::result::Result<Option<Reply>, String>;
        pub fn guessed() -> std::result::Result<Defaulted, String>;
        pub fn scalar() -> std::result::Result<u64, String>;
        pub fn network() -> std::result::Result<Option<NestedReply>, String>;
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

#[test]
fn verified_nested_paths_borrow_lists_and_preserve_element_widths() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
using System.Collections.Generic;
mod Caller {
    public static u64 Amount(i32 index) {
        let reply = Imports.Network();
        if (reply == null || reply.IsErr()) { return 0u64; }
        let entry = reply.Unwrap();
        if (entry == null || index < 0 || index >= entry.Stacks.Count) { return 0u64; }
        return entry.Stacks[index].Amount;
    }
    public static bool IdMatches(i32 index, string wanted) {
        let reply = Imports.Network();
        if (reply == null || reply.IsErr()) { return false; }
        let entry = reply.Unwrap();
        if (entry == null || index < 0 || index >= entry.Stacks.Count) { return false; }
        return entry.Stacks[index].Resource.Id == wanted;
    }
    public static u8 ByteAt(i32 index, i32 offset) {
        let reply = Imports.Network();
        if (reply == null || reply.IsErr()) { return (u8)0; }
        let entry = reply.Unwrap();
        if (entry == null || index < 0 || index >= entry.Stacks.Count) { return (u8)0; }
        if (offset < 0 || offset >= entry.Stacks[index].Resource.Data.Count) { return (u8)0; }
        return entry.Stacks[index].Resource.Data[offset];
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:network",
        class_name: "Imports",
        optional_transport: true,
    };
    let output = lower_project_with_imports(&files, &[spec]).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(output.code.contains("collection count exceeds i32"));
    assert!(output.code.contains("negative collection index"));
    assert!(output.code.contains(".as_str()"));
    assert!(!output.code.contains(".clone()"));
}

#[test]
fn verified_list_cannot_escape_into_an_owned_local() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
using System.Collections.Generic;
mod Caller {
    public static i32 Count() {
        let reply = Imports.Network();
        if (reply == null || reply.IsErr()) { return -1; }
        let entry = reply.Unwrap();
        if (entry == null) { return 0; }
        let stacks = entry.Stacks;
        return stacks.Count;
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:network",
        class_name: "Imports",
        optional_transport: true,
    };
    assert!(lower_project_with_imports(&files, &[spec]).is_err());
}

#[test]
fn verified_list_cannot_mutate_the_decoded_owner() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
using System.Collections.Generic;
mod Caller {
    public static i32 Count() {
        let reply = Imports.Network();
        if (reply == null || reply.IsErr()) { return -1; }
        let entry = reply.Unwrap();
        if (entry == null) { return 0; }
        entry.Stacks.Clear();
        return entry.Stacks.Count;
    }
}
"#,
    }];
    let spec = NativeImportSpec {
        metadata: &metadata,
        address: "native-probe:network",
        class_name: "Imports",
        optional_transport: true,
    };
    assert!(lower_project_with_imports(&files, &[spec]).is_err());
}

#[test]
fn verified_import_projection_can_return_optional_unsigned_value() {
    use crate::native::{NativeImportSpec, NativeSource, lower_project_with_imports};
    let metadata = native_probe::__yog_import_metadata();
    let files = [NativeSource {
        name: "Caller.ys",
        text: r#"
mod Caller {
    public static u64? MaybeAmount(string key) {
        let reply = Imports.Info(key);
        if (reply == null || reply.IsErr()) { return null; }
        let entry = reply.Unwrap();
        if (entry == null) { return null; }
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
    assert!(output.code.contains("Option<u64>"));
    assert!(output.code.contains("return None;"));
    assert!(output.code.contains("return Some("));
    assert!(output.requires_sdk());
}
