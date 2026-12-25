//! Runtime view of the Installer's per-product version selections.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::components::{Components, Installed};

/// Product identity inherited by CLI processes launched from an installed product.
pub const PRODUCT_ENV: &str = "YOG_PRODUCT_ID";
/// Installer-owned selection receipt under the Yog home.
pub const FILE: &str = "component-ownership.toml";

#[derive(Default, Deserialize)]
pub(crate) struct Receipt {
    #[serde(default)]
    selections: BTreeMap<String, Selection>,
    #[serde(default)]
    external: BTreeMap<String, Vec<ExternalBinding>>,
}

#[derive(Deserialize, Hash)]
struct ExternalBinding {
    id: String,
    version: String,
    path: PathBuf,
}

#[derive(Deserialize)]
struct Selection {
    #[serde(default)]
    versions: BTreeMap<String, BTreeSet<String>>,
}

/// Exact allowed versions for a product; older receipts without pins remain unscoped.
#[derive(Default)]
pub struct Profile {
    versions: BTreeMap<String, BTreeSet<String>>,
    external: Vec<ExternalBinding>,
}

impl Receipt {
    pub(crate) fn read(path: &Path) -> Result<Self, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("reading {}: {e}", path.display())),
        };
        toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The exact, live external binding shared by product profiles. This
    /// does not grant an unpinned version or choose between distinct paths.
    pub(crate) fn unique_external(
        &self,
        id: &str,
        version: &str,
    ) -> Result<Option<Installed>, String> {
        let mut selected: Option<(&ExternalBinding, PathBuf)> = None;
        for (product, bindings) in &self.external {
            let pinned = self
                .selections
                .get(product)
                .and_then(|selection| selection.versions.get(id))
                .is_some_and(|pins| pins.contains(version));
            if !pinned {
                continue;
            }
            for binding in bindings.iter().filter(|binding| {
                binding.id == id && binding.version == version && binding.path.is_absolute()
            }) {
                // Missing external tools are not installations. Compare real
                // path identity but retain the receipt spelling for execution.
                let Ok(identity) = binding.path.canonicalize() else {
                    continue;
                };
                match &selected {
                    None => selected = Some((binding, identity)),
                    Some((_, previous)) if *previous == identity => {}
                    Some(_) => {
                        return Err(format!(
                            "ambiguous external bindings for {id} {version}; select a product or repair the bindings in Yog Installer"
                        ));
                    }
                }
            }
        }
        Ok(selected.map(|(binding, _)| Installed {
            id: binding.id.clone(),
            version: binding.version.clone(),
            path: binding.path.clone(),
        }))
    }
}

impl Profile {
    pub fn read(path: &Path, product: &str) -> Result<Self, String> {
        let mut receipt = Receipt::read(path)?;
        let versions = receipt
            .selections
            .remove(product)
            .map(|selection| selection.versions)
            .unwrap_or_default();
        let external = receipt.external.remove(product).unwrap_or_default();
        Ok(Self { versions, external })
    }

    /// Process-local comparison key for checking whether a product's selected
    /// tools changed. Other products' selections do not affect it.
    pub fn revision(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        self.versions.hash(&mut hash);
        self.external.hash(&mut hash);
        hash.finish()
    }

    pub fn has_pins(&self) -> bool {
        !self.versions.is_empty()
    }

    /// Exact selected versions, if this component has explicit pins.
    pub fn pins(&self, id: &str) -> Option<&BTreeSet<String>> {
        self.versions.get(id)
    }

    /// Reject a tool version outside an explicitly selected version set.
    pub fn require_version(&self, id: &str, version: &str) -> Result<(), String> {
        if self.pins(id).is_some_and(|pins| !pins.contains(version)) {
            return Err(format!(
                "{id} {version} is not selected for this product; modify the development components in Yog Installer"
            ));
        }
        Ok(())
    }

    /// Keep only versions selected for this product. A missing selected version
    /// must never silently resolve to an unrelated installed version.
    pub fn restrict(&self, mut components: Components) -> Components {
        components.installed.retain(|component| {
            self.pins(&component.id)
                .is_none_or(|versions| versions.contains(&component.version))
        });
        // External bindings are runtime-only; do not turn system tools into
        // managed receipts or allow a stale binding to override an installation.
        for binding in &self.external {
            if !binding.path.is_absolute()
                || !binding.path.exists()
                || !self
                    .pins(&binding.id)
                    .is_some_and(|pins| pins.contains(&binding.version))
            {
                continue;
            }
            components.installed.retain(|component| {
                component.id != binding.id
                    || component.version != binding.version
                    || component.path.exists()
            });
            if !components
                .installed
                .iter()
                .any(|c| c.id == binding.id && c.version == binding.version)
            {
                components.installed.push(Installed {
                    id: binding.id.clone(),
                    version: binding.version.clone(),
                    path: binding.path.clone(),
                });
            }
        }
        components
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Home, components::Installed};

    #[test]
    fn external_paths_are_product_scoped_and_never_owned() {
        let root = std::env::temp_dir().join(format!("yog-home-external-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let executable = root.join("system-tool");
        std::fs::write(&executable, "tool").unwrap();
        let home = Home::at(root.clone());
        let inventory = Components::default();
        inventory.write(&home.components_file()).unwrap();
        std::fs::write(root.join(FILE), format!(
            "[selections.stable.versions]\n'fixture.tool' = ['1.0.0']\n[[external.stable]]\nid = 'fixture.tool'\nversion = '1.0.0'\npath = {:?}\n",
            executable.to_string_lossy()
        )).unwrap();
        assert_eq!(
            home.components_for_product("stable")
                .unwrap()
                .newest("fixture.tool")
                .unwrap()
                .path,
            executable
        );
        assert!(
            home.components_for_product("nightly")
                .unwrap()
                .newest("fixture.tool")
                .is_none()
        );
        assert_eq!(home.components().unwrap(), inventory);
        std::fs::remove_file(executable).unwrap();
        assert!(
            home.components_for_product("stable")
                .unwrap()
                .newest("fixture.tool")
                .is_none()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn product_profiles_resolve_independently_without_changing_inventory() {
        let root = std::env::temp_dir().join(format!("yog-home-profile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = Home::at(root.clone());
        let inventory = Components {
            installed: ["1.0.0", "2.0.0", "3.0.0"]
                .into_iter()
                .map(|version| Installed {
                    id: "some.sdk".into(),
                    version: version.into(),
                    path: root.join(version),
                })
                .collect(),
        };
        inventory.write(&home.components_file()).unwrap();
        std::fs::write(
            root.join(FILE),
            r#"
[selections."editor.stable"]
workloads = ["development"]
unchecked = []
checked = []
[selections."editor.stable".versions]
"some.sdk" = ["1.0.0", "2.0.0"]

[selections."editor.nightly"]
workloads = ["development"]
unchecked = []
checked = []
[selections."editor.nightly".versions]
"some.sdk" = ["3.0.0"]

[selections."editor.missing"]
workloads = []
unchecked = []
checked = []
[selections."editor.missing".versions]
"some.sdk" = ["4.0.0"]
"#,
        )
        .unwrap();
        let stable = home.profile("editor.stable").unwrap().revision();
        assert_eq!(stable, home.profile("editor.stable").unwrap().revision());
        assert_ne!(stable, home.profile("editor.nightly").unwrap().revision());
        let profile = home.profile("editor.stable").unwrap();
        assert!(profile.require_version("some.sdk", "1.0.0").is_ok());
        assert!(profile.require_version("some.sdk", "3.0.0").is_err());
        assert!(profile.require_version("unscoped", "3.0.0").is_ok());
        let scoped = |product| home.components_for_product(product).unwrap();
        assert_eq!(
            scoped("editor.stable").newest("some.sdk").unwrap().version,
            "2.0.0"
        );
        assert_eq!(
            scoped("editor.nightly").newest("some.sdk").unwrap().version,
            "3.0.0"
        );
        assert!(scoped("editor.missing").newest("some.sdk").is_none());
        assert_eq!(scoped("legacy"), inventory);
        assert_eq!(home.components().unwrap(), inventory);
        std::fs::write(root.join(FILE), "[").unwrap();
        assert!(home.components_for_product("editor.stable").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
