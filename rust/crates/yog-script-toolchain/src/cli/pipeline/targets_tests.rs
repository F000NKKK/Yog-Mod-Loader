use super::*;

#[test]
fn cargo_commands_pin_the_abi_compiler_even_with_an_inherited_override() {
    let command = cargo_command().unwrap();
    assert_eq!(
        command
            .get_envs()
            .find(|(key, _)| *key == "RUSTUP_TOOLCHAIN")
            .and_then(|(_, value)| value),
        Some(std::ffi::OsStr::new(RUST_TOOLCHAIN))
    );
}
#[cfg(unix)]
#[test]
fn managed_zigbuild_and_zig_use_exact_receipts_not_cargo_path() {
    use std::{fs, os::unix::fs::PermissionsExt};
    use yog_home::components::{Components, Installed, id};
    use yog_home::profile::Profile;

    let root = std::env::temp_dir().join(format!(
        "yog-zigbuild-selection-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let bin = root.join("components/cargo-zigbuild/0.25.1/bin");
    let zig_dir = root.join("tools/zig/0.15.2");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&zig_dir).unwrap();
    let executable = bin.join("cargo-zigbuild");
    let zig = zig_dir.join("zig");
    fs::write(
        &executable,
        "#!/bin/sh\n[ \"$1\" = --version ] && printf 'cargo-zigbuild 0.25.1\\n'\n",
    )
    .unwrap();
    fs::write(
        &zig,
        "#!/bin/sh\n[ \"$1\" = version ] && printf '0.15.2\\n'\n",
    )
    .unwrap();
    for file in [&executable, &zig] {
        fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let receipt = root.join("profile.toml");
    fs::write(
        &receipt,
        "[selections.stable.versions]\n'cargo-zigbuild' = ['0.25.1']\nzig = ['0.15.2']\n",
    )
    .unwrap();
    let profile = Profile::read(&receipt, "stable").unwrap();
    let mut inventory = Components::default();
    inventory.put(Installed {
        id: id::CARGO_ZIGBUILD.into(),
        version: "0.25.1".into(),
        path: executable.clone(),
    });
    inventory.put(Installed {
        id: id::CARGO_ZIGBUILD.into(),
        version: "9.0.0".into(),
        path: root.join("other"),
    });
    inventory.put(Installed {
        id: id::ZIG.into(),
        version: "0.15.2".into(),
        path: zig_dir.clone(),
    });
    let components = profile.restrict(inventory);
    let builder = Builder::resolve(&profile, &components, || {
        panic!("must not probe the global Cargo path")
    })
    .unwrap();
    let cmd = builder.command().unwrap();
    assert_eq!(cmd.get_program(), executable.as_os_str());
    assert_eq!(cmd.get_args().collect::<Vec<_>>(), ["zigbuild"]);
    assert!(
        cmd.get_envs()
            .any(|(key, value)| key == "CARGO_ZIGBUILD_ZIG_COMMAND"
                && value == Some(zig.as_os_str()))
    );
    assert!(
        cmd.get_envs()
            .any(|(key, value)| key == "CARGO_ZIGBUILD_ZIG_COMMAND_ARGS" && value.is_none())
    );
    fs::write(
        &executable,
        "#!/bin/sh\nprintf 'cargo-zigbuild 0.25.0\\n'\n",
    )
    .unwrap();
    let error = Builder::resolve(&profile, &components, || {
        panic!("wrong installed version must not fall back")
    })
    .err()
    .unwrap();
    assert!(
        error.contains("0.25.1") && error.contains("0.25.0"),
        "{error}"
    );
    fs::remove_file(&executable).unwrap();
    assert!(
        Builder::resolve(&profile, &components, || panic!(
            "missing selected executable must not fall back"
        ))
        .is_err()
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unmanaged_native_build_can_still_use_cargo() {
    let builder = Builder::resolve(&Default::default(), &Default::default(), || false).unwrap();
    assert_eq!(builder.command().unwrap().get_program(), "cargo");
    assert_eq!(
        builder.command().unwrap().get_args().collect::<Vec<_>>(),
        ["build"]
    );
}
#[test]
fn rust_toolchain_receipt_is_the_exact_abi_version_not_the_newest() {
    use std::fs;
    use yog_home::components::{Components, Installed, id};
    use yog_home::profile::Profile;
    let root = std::env::temp_dir().join(format!(
        "yog-rust-receipt-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let bin = root.join("selected bin");
    fs::create_dir_all(&bin).unwrap();
    for name in ["cargo", "rustc", "rustup"] {
        fs::write(
            bin.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
            "fixture",
        )
        .unwrap();
    }
    let receipt = root.join("profile.toml");
    fs::write(
        &receipt,
        format!("[selections.stable.versions]\n'rust.toolchain' = ['{RUST_TOOLCHAIN}', '9.0.0']\n"),
    )
    .unwrap();
    let profile = Profile::read(&receipt, "stable").unwrap();
    let mut inventory = Components::default();
    inventory.put(Installed {
        id: id::RUST_TOOLCHAIN.into(),
        version: RUST_TOOLCHAIN.into(),
        path: bin.clone(),
    });
    inventory.put(Installed {
        id: id::RUST_TOOLCHAIN.into(),
        version: "9.0.0".into(),
        path: root.join("other"),
    });
    assert_eq!(
        selected_rust_bin(&profile, &inventory).unwrap(),
        Some(bin.clone())
    );
    inventory.remove(id::RUST_TOOLCHAIN, RUST_TOOLCHAIN);
    assert!(selected_rust_bin(&profile, &inventory).is_err());
    fs::remove_dir_all(root).unwrap();
}
#[test]
#[ignore = "requires isolated, installed cargo-zigbuild and Zig executables"]
fn real_managed_zigbuild_links_without_global_plugin_path() {
    use std::{fs, path::PathBuf};
    use yog_home::components::{Components, Installed, id};
    use yog_home::profile::Profile;
    let zigbuild =
        PathBuf::from(std::env::var_os("YOG_TEST_ZIGBUILD").expect("absolute cargo-zigbuild path"));
    let zig = PathBuf::from(std::env::var_os("YOG_TEST_ZIG").expect("absolute Zig path"));
    let root = std::env::temp_dir().join(format!(
        "yog-managed-zigbuild-real-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname='yog-managed-fixture'\nversion='0.1.0'\nedition='2024'\n",
    )
    .unwrap();
    fs::write(
        root.join("src/main.rs"),
        "fn main() { println!(\"managed linker\"); }",
    )
    .unwrap();
    let receipt = root.join("profile.toml");
    fs::write(
        &receipt,
        "[selections.stable.versions]\n'cargo-zigbuild' = ['0.25.1']\nzig = ['0.15.2']\n",
    )
    .unwrap();
    let profile = Profile::read(&receipt, "stable").unwrap();
    let components = Components {
        installed: vec![
            Installed {
                id: id::CARGO_ZIGBUILD.into(),
                version: "0.25.1".into(),
                path: zigbuild,
            },
            Installed {
                id: id::ZIG.into(),
                version: "0.15.2".into(),
                path: zig,
            },
        ],
    };
    let builder = Builder::resolve(&profile, &components, || {
        panic!("must not search PATH for the Cargo subcommand")
    })
    .unwrap();
    let triple = platform::host().expect("supported host").triple;
    let result = builder
        .command()
        .unwrap()
        .current_dir(&root)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .env("CARGO_ZIGBUILD_CACHE_DIR", root.join("zigbuild-cache"))
        .env("ZIG_GLOBAL_CACHE_DIR", root.join("zig-global-cache"))
        .env("ZIG_LOCAL_CACHE_DIR", root.join("zig-local-cache"))
        .args(["--release", "--offline", "--target", triple])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let executable = root
        .join("target")
        .join(triple)
        .join("release")
        .join(format!(
            "yog-managed-fixture{}",
            std::env::consts::EXE_SUFFIX
        ));
    let output = Command::new(executable).output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "managed linker"
    );
    fs::remove_dir_all(root).unwrap();
}
