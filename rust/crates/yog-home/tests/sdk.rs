use std::{fs, path::PathBuf};
use yog_home::{
    Home,
    components::{Components, Installed},
    sdk::SdkVersion,
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "yog-sdk-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn rejects_ranges_paths_and_noncanonical_versions() {
    for version in [
        "",
        "..",
        "../1.0.0",
        "1.0",
        "latest",
        "^1.0.0",
        "1.0.0+build",
        "01.0.0",
    ] {
        assert!(version.parse::<SdkVersion>().is_err(), "{version}");
    }
    assert_eq!(
        "1.2.3-beta.1".parse::<SdkVersion>().unwrap().to_string(),
        "1.2.3-beta.1"
    );
}

#[test]
fn parallel_sdks_resolve_exact_receipts_and_never_fall_back() {
    let fixture = Fixture::new();
    let home = Home::at(fixture.0.clone());
    let mut inventory = Components::default();
    for version in ["1.0.0", "2.0.0"] {
        let component = home.component_dir("fixture.generator", version);
        fs::create_dir_all(&component).unwrap();
        inventory.put(Installed {
            id: "fixture.generator".into(),
            version: version.into(),
            path: component,
        });
        let file = home.toolchain_sdk_file(&version.parse().unwrap());
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        inventory.put(Installed {
            id: yog_home::components::id::TOOLCHAIN_SDK.into(),
            version: version.into(),
            path: file.parent().unwrap().to_path_buf(),
        });
        fs::write(file, format!("schema = 1\nversion = '{version}'\nprotocol = 1\n[components]\n'fixture.generator' = '{version}'\n")).unwrap();
    }
    inventory.write(&home.components_file()).unwrap();
    for version in ["1.0.0", "2.0.0"] {
        let selection = home.toolchain_sdk(&version.parse().unwrap()).unwrap();
        assert_eq!(
            selection.component("fixture.generator").unwrap().version,
            version
        );
        assert!(selection.component("fixture.compiler").is_err());
    }
    inventory.remove("fixture.generator", "1.0.0");
    inventory.write(&home.components_file()).unwrap();
    assert!(
        home.toolchain_sdk(&"1.0.0".parse().unwrap())
            .unwrap_err()
            .contains("missing fixture.generator 1.0.0")
    );
    assert!(home.toolchain_sdk(&"2.0.0".parse().unwrap()).is_ok());
    inventory.remove(yog_home::components::id::TOOLCHAIN_SDK, "2.0.0");
    inventory.write(&home.components_file()).unwrap();
    assert!(
        home.toolchain_sdk(&"2.0.0".parse().unwrap())
            .unwrap_err()
            .contains("unavailable")
    );
    let file = home.toolchain_sdk_file(&"2.0.0".parse().unwrap());
    inventory.put(Installed {
        id: yog_home::components::id::TOOLCHAIN_SDK.into(),
        version: "2.0.0".into(),
        path: file.parent().unwrap().to_path_buf(),
    });
    inventory.write(&home.components_file()).unwrap();
    fs::write(
        file,
        "schema = 1\nversion = '3.0.0'\nprotocol = 1\n[components]\n'fixture.generator' = '2.0.0'",
    )
    .unwrap();
    assert!(
        home.toolchain_sdk(&"2.0.0".parse().unwrap())
            .unwrap_err()
            .contains("identity")
    );
}
