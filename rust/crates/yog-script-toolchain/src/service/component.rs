//! Resolve each service from the selected product, without falling back from an invalid receipt.
use crate::frontend::{Role, worker_name};
use std::path::{Path, PathBuf};

pub(super) struct InstalledWorker {
    pub(super) program: PathBuf,
    pub(super) version: Option<String>,
}

fn component(role: Role) -> Result<&'static str, String> {
    match role {
        Role::Generator => Ok("yog.script.generator"),
        Role::Compiler => Ok("yog.script.compiler"),
        Role::Analyzer => Ok("yog.script.analyzer"),
        Role::Coordinator => Err("coordinator is not a worker".into()),
    }
}

impl InstalledWorker {
    pub(super) fn resolve(role: Role, sibling: &Path) -> Result<Self, String> {
        let sdk = crate::project::sdk::current()?;
        Self::resolve_in(role, sibling, sdk.as_ref())
    }

    pub(super) fn resolve_in(
        role: Role,
        sibling: &Path,
        sdk: Option<&yog_home::sdk::SdkSelection>,
    ) -> Result<Self, String> {
        if let Some(sdk) = sdk {
            let selected = sdk.component(component(role)?)?;
            return Self::from_receipt(role, selected);
        }
        let home = yog_home::Home::locate()?;
        let profile = home.active_profile()?;
        let components = home.active_components()?;
        Self::selected(role, sibling, &profile, &components)
    }

    fn from_receipt(
        role: Role,
        selected: &yog_home::components::Installed,
    ) -> Result<Self, String> {
        let name = worker_name(role);
        let filename = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let program = if selected.path.is_file() {
            selected.path.clone()
        } else {
            selected.path.join("bin").join(filename)
        };
        if !program.is_file() {
            return Err(format!(
                "selected {name} executable is missing; repair the product"
            ));
        }
        Ok(Self {
            program,
            version: Some(selected.version.clone()),
        })
    }

    fn selected(
        role: Role,
        sibling: &Path,
        profile: &yog_home::profile::Profile,
        components: &yog_home::components::Components,
    ) -> Result<Self, String> {
        let id = component(role)?;
        let name = worker_name(role);
        let filename = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        if profile.has_pins() && profile.pins(id).is_none() {
            return Err(format!("{name} is not selected for this product"));
        }
        if let Some(selected) = components.newest(id) {
            return Self::from_receipt(role, selected);
        }
        if profile.pins(id).is_some() {
            return Err(format!("selected {name} is missing; repair the product"));
        }
        let program = sibling.with_file_name(filename);
        if program.is_file() {
            Ok(Self {
                program,
                version: None,
            })
        } else {
            Err(format!(
                "install {name} alongside the CLI or select it in Yog Installer"
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yog_home::components::{Components, Installed};

    #[test]
    fn independently_pinned_worker_versions_do_not_fall_back_to_cli_siblings() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "yog-worker-selection-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        let receipt = root.join("profile.toml");
        std::fs::write(&receipt, "[selections.stable.versions]\n'yog.script.generator' = ['0.1.0']\n'yog.script.compiler' = ['0.1.1']\n").unwrap();
        let profile = yog_home::profile::Profile::read(&receipt, "stable").unwrap();
        let mut components = Components::default();
        for (role, version) in [
            (Role::Generator, "0.1.0"),
            (Role::Compiler, "0.1.1"),
            (Role::Compiler, "0.2.0"),
        ] {
            let id = component(role).unwrap();
            let path = root.join(format!("{id}-{version}"));
            std::fs::write(&path, "test executable").unwrap();
            components.put(Installed {
                id: id.into(),
                version: version.into(),
                path,
            });
        }
        let sibling = root.join("yog");
        std::fs::write(
            sibling.with_file_name(format!(
                "yog-script-compiler{}",
                std::env::consts::EXE_SUFFIX
            )),
            "unrelated sibling",
        )
        .unwrap();
        let restricted = profile.restrict(components);
        let generator =
            InstalledWorker::selected(Role::Generator, &sibling, &profile, &restricted).unwrap();
        let compiler =
            InstalledWorker::selected(Role::Compiler, &sibling, &profile, &restricted).unwrap();
        assert_eq!(generator.version.as_deref(), Some("0.1.0"));
        assert_eq!(compiler.version.as_deref(), Some("0.1.1"));
        assert_ne!(generator.program, compiler.program);
        std::fs::remove_file(&compiler.program).unwrap();
        assert!(
            InstalledWorker::selected(Role::Compiler, &sibling, &profile, &restricted).is_err()
        );
        assert!(
            InstalledWorker::selected(Role::Analyzer, &sibling, &profile, &restricted).is_err()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
