use super::*;

#[test]
fn empty_request_retains_unit_local_and_pin() {
    let mut code = String::new();
    render(&mut code, "Empty", &[]);
    assert!(code.contains("type Local = ();"));
    assert!(code.contains("type Pin = ();"));
    assert!(code.contains("Some((Self {  }, ()))"));
}

#[test]
fn mixed_request_composes_local_wire_and_pins_in_checked_order() {
    let mut code = String::new();
    render(&mut code, "Mixed", &mixed_fields());
    assert!(code.contains("type Local = (<::yog_api::ValueArguments<u64> as ::yog_api::ObjectArguments>::Local, <::yog_api::LiveArgument<ExactContract> as ::yog_api::ObjectArguments>::Local, <::yog_api::ValueArguments<bool> as ::yog_api::ObjectArguments>::Local,);"));
    assert!(code.contains("#[data(rename = \"target\")]\n    arg_1: <::yog_api::LiveArgument<ExactContract> as ::yog_api::ObjectArguments>::Wire,"));
    assert!(
        code.contains(
            "<::yog_api::LiveArgument<ExactContract> as ::yog_api::ObjectArguments>::Pin"
        )
    );
    assert!(code.contains("::valid(&value.1)"));
    assert!(code.contains("let (arg_1, pin_1) = <::yog_api::LiveArgument<ExactContract> as ::yog_api::ObjectArguments>::encode(arg_1)?;"));
    assert!(code.contains("Some((Self { arg_0, arg_1, arg_2 }, (pin_0, pin_1, pin_2,)))"));
    assert!(code.contains("let arg_1 = <::yog_api::LiveArgument<ExactContract> as ::yog_api::ObjectArguments>::decode(value.arg_1)?;"));
}

fn mixed_fields() -> [RequestField; 3] {
    [
        RequestField::value("seed".into(), "u64".into()),
        RequestField {
            name: "target".into(),
            codec: "::yog_api::LiveArgument<ExactContract>".into(),
            live: None,
        },
        RequestField::value("enabled".into(), "bool".into()),
    ]
}

#[test]
fn generated_mixed_records_share_local_owner_and_named_wire_abi() {
    use std::{fs, path::Path, process::Command};

    let mut code = String::new();
    render(&mut code, "Mixed", &mixed_fields());
    render(&mut code, "Independent", &mixed_fields());
    render(
        &mut code,
        "Ordinary",
        &[RequestField::value("seed".into(), "u64".into())],
    );
    let nested = [RequestField {
        name: "targets".into(),
        codec: "::yog_api::MapArguments<::yog_api::OptionalArgument<::yog_api::ListArguments<::yog_api::OptionalArgument<::yog_api::PairArguments<::yog_api::LiveArgument<ExactContract>, ::yog_api::ValueArguments<i32>>>>>>".into(),
        live: None,
    }];
    render(&mut code, "Nested", &nested);
    render(&mut code, "NestedIndependent", &nested);
    code.push_str(include_str!(
        "../../../../tests/fixtures/native_objects/transport.rs.txt"
    ));
    code.push_str(include_str!("fixture.rs.txt"));

    let root = std::env::temp_dir().join(format!("yog-object-request-{}", std::process::id()));
    fs::create_dir_all(root.join("src")).unwrap();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let api = crates.join("yog-api").canonicalize().unwrap();
    let abi = crates.join("yog-abi").canonicalize().unwrap();
    fs::write(
        root.join("Cargo.toml"),
        format!(
            "[package]\nname='native-object-request-probe'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nyog-api={{path={:?}}}\nyog-abi={{path={:?}}}\n",
            api.to_string_lossy(), abi.to_string_lossy()
        ),
    )
    .unwrap();
    fs::copy(crates.join("../Cargo.lock"), root.join("Cargo.lock")).unwrap();
    fs::write(root.join("src/main.rs"), code).unwrap();
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
        .join("native-object-probe");
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", target)
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    fs::remove_dir_all(root).unwrap();
}
