//! Runtime view of the Installer's per-product version selections.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;

use crate::components::Components;

/// Product identity inherited by CLI processes launched from an installed product.
pub const PRODUCT_ENV: &str = "YOG_PRODUCT_ID";
/// Installer-owned selection receipt under the Yog home.
pub const FILE: &str = "component-ownership.toml";

#[derive(Deserialize)]
struct Receipt {
    #[serde(default)]
    selections: BTreeMap<String, Selection>,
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
}

impl Profile {
    pub fn read(path: &Path, product: &str) -> Result<Self, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("reading {}: {e}", path.display())),
        };
        let mut receipt: Receipt =
            toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let versions = receipt
            .selections
            .remove(product)
            .map(|selection| selection.versions)
            .unwrap_or_default();
        Ok(Self { versions })
    }

    /// Exact selected versions, if this component has explicit pins.
    pub fn pins(&self, id: &str) -> Option<&BTreeSet<String>> {
        self.versions.get(id)
    }

    /// Keep only versions selected for this product. A missing selected version
    /// must never silently resolve to an unrelated installed version.
    pub fn restrict(&self, mut components: Components) -> Components {
        components.installed.retain(|component| {
            self.pins(&component.id)
                .is_none_or(|versions| versions.contains(&component.version))
        });
        components
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Home, components::Installed};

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
