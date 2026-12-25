//! Exact, side-by-side toolchain SDKs installed under the Yog home.
use crate::{
    Home,
    components::{Components, Installed, id},
    profile::{self, Receipt},
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
    str::FromStr,
};

/// An exact SDK release identity, safe as a directory name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SdkVersion(semver::Version);

impl FromStr for SdkVersion {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let version = semver::Version::parse(value)
            .map_err(|e| format!("SDK version must be exact SemVer: {e}"))?;
        if !version.build.is_empty() || version.to_string() != value {
            return Err("SDK version must be canonical SemVer without build metadata".into());
        }
        Ok(Self(version))
    }
}

impl fmt::Display for SdkVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    version: String,
    protocol: u16,
    components: BTreeMap<String, String>,
}

/// An installed SDK resolved against exact component receipts. A terminal
/// without an inherited product may reuse a unique selected external tool.
#[derive(Clone, Debug)]
pub struct SdkSelection {
    version: SdkVersion,
    protocol: u16,
    components: BTreeMap<String, Installed>,
}

impl SdkSelection {
    pub fn version(&self) -> &SdkVersion {
        &self.version
    }

    pub fn protocol(&self) -> u16 {
        self.protocol
    }

    /// All exact resolved component receipts for this SDK.
    pub fn components(&self) -> &BTreeMap<String, Installed> {
        &self.components
    }

    pub fn component(&self, id: &str) -> Result<&Installed, String> {
        self.components
            .get(id)
            .ok_or_else(|| format!("SDK {} does not specify component {id}", self.version))
    }
}

impl Home {
    /// Installed, immutable manifest for an exact toolchain SDK release.
    pub fn toolchain_sdk_file(&self, version: &SdkVersion) -> PathBuf {
        self.component_dir(id::TOOLCHAIN_SDK, &version.to_string())
            .join("sdk.toml")
    }

    /// Receipts can use an equivalent native path (for example a Windows
    /// extended path, or a relocated home). Verify physical identity while
    /// keeping the immutable archive and its manifest inside the home.
    fn verified_sdk_manifest(&self, manifest: &Path, receipt: &Path) -> Option<PathBuf> {
        let home = self.root().canonicalize().ok()?;
        let components = self
            .root()
            .join(crate::COMPONENTS_DIR)
            .canonicalize()
            .ok()?;
        let family = manifest.parent()?.parent()?.canonicalize().ok()?;
        let archive = manifest.parent()?.canonicalize().ok()?;
        let file = manifest.canonicalize().ok()?;
        if components.parent() != Some(home.as_path())
            || family.parent() != Some(components.as_path())
            || archive.parent() != Some(family.as_path())
            || archive.file_name() != manifest.parent()?.file_name()
            || receipt.canonicalize().ok()? != archive
            || file.parent() != Some(archive.as_path())
            || !file.is_file()
        {
            return None;
        }
        Some(file)
    }

    /// Does not select a newer SDK or component when an exact receipt is absent.
    pub fn toolchain_sdk(&self, version: &SdkVersion) -> Result<SdkSelection, String> {
        let path = self.toolchain_sdk_file(version);
        let inventory = self.active_components()?;
        let expected = version.to_string();
        let mut receipts = inventory
            .installed
            .iter()
            .filter(|item| item.id == id::TOOLCHAIN_SDK && item.version == expected);
        let receipt = receipts.next().ok_or_else(|| {
            format!("SDK {version} unavailable; install/select it in Yog Installer")
        })?;
        let invalid_receipt =
            || format!("SDK {version}: invalid or ambiguous SDK archive receipt; repair the SDK");
        if receipts.next().is_some() || !receipt.path.is_absolute() {
            return Err(invalid_receipt());
        }
        let path = self
            .verified_sdk_manifest(&path, &receipt.path)
            .ok_or_else(invalid_receipt)?;
        let source = std::fs::read_to_string(&path).map_err(|e| {
            format!(
                "SDK {version} unavailable ({}: {e}); install it with Yog Installer",
                path.display()
            )
        })?;
        let manifest: Manifest = toml::from_str(&source)
            .map_err(|e| format!("invalid SDK manifest {}: {e}", path.display()))?;
        if manifest.schema != 1
            || manifest.version.parse::<SdkVersion>()? != *version
            || manifest.protocol == 0
        {
            return Err(format!(
                "invalid SDK {version} manifest identity, schema or protocol"
            ));
        }
        if manifest.components.is_empty() {
            return Err(format!("SDK {version} has no components"));
        }
        let components = self.resolve_sdk_components(&inventory, version, manifest.components)?;
        Ok(SdkSelection {
            version: version.clone(),
            protocol: manifest.protocol,
            components,
        })
    }

    fn resolve_sdk_components(
        &self,
        inventory: &Components,
        version: &SdkVersion,
        required: BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, Installed>, String> {
        let mut components = BTreeMap::new();
        let terminal = std::env::var_os(profile::PRODUCT_ENV).is_none_or(|value| value.is_empty());
        // Load the external receipts only if an exact managed member is
        // missing. Read a single snapshot for the whole SDK selection.
        let mut external = None;
        for (id, expected) in required {
            // Component versions may be non-SemVer (e.g. JDK build numbers);
            // match the literal receipt, never interpret a version range.
            if id.is_empty() || expected.is_empty() {
                return Err(format!(
                    "SDK {version}: empty component identity or version"
                ));
            }
            let mut matches = inventory
                .installed
                .iter()
                .filter(|item| item.id == id && item.version == expected);
            let selected = matches.next();
            let invalid = || {
                format!(
                    "SDK {version}: invalid or ambiguous receipt for {id} {expected}; repair the SDK"
                )
            };
            if matches.next().is_some() || selected.is_some_and(|item| !item.path.is_absolute()) {
                return Err(invalid());
            }
            if let Some(item) = selected.filter(|item| item.path.exists()) {
                components.insert(id, item.clone());
                continue;
            }
            if terminal {
                let receipt = if let Some(receipt) = &external {
                    receipt
                } else {
                    external.insert(Receipt::read(&self.root().join(profile::FILE))?)
                };
                if let Some(binding) = receipt
                    .unique_external(&id, &expected)
                    .map_err(|error| format!("SDK {version}: {error}"))?
                {
                    components.insert(id, binding);
                    continue;
                }
            }
            return Err(if selected.is_some() {
                invalid()
            } else {
                format!(
                    "SDK {version}: missing {id} {expected}; install/select it in Yog Installer"
                )
            });
        }
        Ok(components)
    }
}
