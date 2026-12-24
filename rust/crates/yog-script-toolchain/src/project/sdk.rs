//! Project SDK resolution occurs before project mutations or worker selection.
use crate::{
    frontend::Role,
    project::manifest::{MANIFEST, YogToml},
};
use yog_home::{Home, sdk::SdkSelection};

pub(crate) fn component(role: Role) -> &'static str {
    match role {
        Role::Coordinator => "yog.cli",
        Role::Generator => "yog.script.generator",
        Role::Compiler => "yog.script.compiler",
        Role::Analyzer => "yog.script.analyzer",
    }
}

/// Resolve receipts without interpreting the selected CLI's protocol or native
/// ABI: a launcher must be able to dispatch even to a different SDK generation.
pub(crate) fn selected() -> Result<Option<SdkSelection>, String> {
    let path = std::env::current_dir()
        .map_err(|e| e.to_string())?
        .join(MANIFEST);
    if !path.is_file() {
        return Ok(None);
    }
    let project = YogToml::read(&path)?;
    project
        .sdk_version
        .as_ref()
        .map(|version| Home::locate()?.toolchain_sdk(version))
        .transpose()
}

pub(crate) fn current() -> Result<Option<SdkSelection>, String> {
    let Some(sdk) = selected()? else {
        return Ok(None);
    };
    for role in [
        Role::Coordinator,
        Role::Generator,
        Role::Compiler,
        Role::Analyzer,
    ] {
        sdk.component(component(role))?;
    }
    let version = sdk.version();
    if sdk.protocol() != crate::service::WORKER_PROTOCOL_VERSION {
        return Err(format!(
            "SDK {version}: unsupported worker protocol {}",
            sdk.protocol()
        ));
    }
    let rust = sdk.component(yog_home::components::id::RUST_TOOLCHAIN)?;
    if rust.version != crate::cli::RUST_TOOLCHAIN {
        return Err(format!(
            "SDK {version}: requires Rust {}; use its matching CLI",
            rust.version
        ));
    }
    Ok(Some(sdk))
}

/// Read-only project selection for editors. The launcher can report an older
/// SDK without starting it or interpreting that SDK's worker protocol.
pub(crate) fn describe() -> Result<serde_json::Value, String> {
    let Some(sdk) = selected()? else {
        return Ok(serde_json::Value::Null);
    };
    let components: std::collections::BTreeMap<_, _> = sdk
        .components()
        .iter()
        .map(|(id, receipt)| (id, &receipt.version))
        .collect();
    Ok(
        serde_json::json!({ "version": sdk.version().to_string(), "protocol": sdk.protocol(), "components": components }),
    )
}

pub(crate) fn require(role: Role, build: &str) -> Result<(), String> {
    if let Some(sdk) = current()? {
        let expected = sdk.component(component(role))?;
        if expected.version != build {
            return Err(format!(
                "SDK {} requires {} {}, found {build}; launch the SDK's selected tool",
                sdk.version(),
                expected.id,
                expected.version
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::project::manifest::parse_yog_toml;
    use yog_formats::manifest::ScriptTarget;

    #[test]
    fn sdk_and_per_file_targets_are_independent() {
        let project = parse_yog_toml("[mod]\nid = 'fixture'\n[sdk]\nversion = '1.2.3'\n[script]\ntarget = 'jvm'\n[script.files]\n'src/Native.ys' = 'rust'\n").unwrap();
        assert_eq!(project.sdk_version.unwrap().to_string(), "1.2.3");
        let script = project.script.unwrap();
        assert_eq!(script.target, ScriptTarget::Jvm);
        assert_eq!(
            script.files.0,
            vec![("src/Native.ys".into(), ScriptTarget::Rust)]
        );
        assert!(parse_yog_toml("[mod]\nid = 'fixture'\n[sdk]\nversion = '^1.2'\n").is_err());
    }
}
