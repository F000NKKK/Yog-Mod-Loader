//! Resolve export packages through Cargo's actual dependency graph rather
//! than guessing a registry directory or picking the newest cached version.
use serde::Deserialize;
use std::{
    fs,
    path::{Path, PathBuf},
};
use yog_codegen_ys::interop::{GeneratedImport, decode_import_metadata};
use yog_script_build::native::DependencyImportSnapshot;

#[derive(Deserialize)]
struct Graph {
    packages: Vec<Package>,
    resolve: Option<Resolve>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    manifest_path: PathBuf,
}

#[derive(Deserialize)]
struct Resolve {
    root: Option<String>,
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<Dependency>,
    #[serde(default)]
    features: Vec<String>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    pkg: String,
}

/// Exact package identity and path as resolved by the project Cargo graph.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ExportPackage {
    pub(crate) mod_id: String,
    pub(crate) package_id: String,
    pub(crate) version: String,
    pub(crate) manifest_path: PathBuf,
    api_manifest_path: Option<PathBuf>,
    api_package_id: Option<String>,
    features: Vec<String>,
    api_features: Vec<String>,
}

pub(crate) fn resolve(
    metadata: &[u8],
    dependencies: &[(String, String)],
) -> Result<Vec<ExportPackage>, String> {
    let graph: Graph = serde_json::from_slice(metadata).map_err(|error| error.to_string())?;
    let graph_resolve = graph
        .resolve
        .ok_or("Cargo metadata omitted dependency resolution")?;
    let root_id = graph_resolve
        .root
        .ok_or("Cargo metadata omitted the root package")?;
    let root = graph_resolve
        .nodes
        .iter()
        .find(|node| node.id == root_id)
        .ok_or("Cargo metadata omitted the root dependency node")?;
    let mut resolved = Vec::new();
    for (mod_id, _) in dependencies {
        GeneratedImport::dependency_class(mod_id)?;
        let alias = yog_ids::rust_name(mod_id);
        let mut edges = root.deps.iter().filter(|dep| dep.name == alias);
        let edge = edges
            .next()
            .ok_or_else(|| format!("Cargo did not resolve export dependency {mod_id}"))?;
        if edges.next().is_some() {
            return Err(format!(
                "Cargo resolved ambiguous export dependency {mod_id}"
            ));
        }
        let package = graph
            .packages
            .iter()
            .find(|package| package.id == edge.pkg)
            .ok_or_else(|| format!("Cargo omitted package for export dependency {mod_id}"))?;
        if package.name != crate::project::exports::crate_name(mod_id) {
            return Err(format!(
                "Cargo resolved unexpected package for export dependency {mod_id}: {}",
                package.name
            ));
        }
        let package_node = graph_resolve
            .nodes
            .iter()
            .find(|node| node.id == package.id);
        let api_package = package_node
            .and_then(|node| node.deps.iter().find(|dep| dep.name == "yog_api"))
            .and_then(|edge| {
                graph
                    .packages
                    .iter()
                    .find(|package| package.id == edge.pkg && package.name == "yog-api")
            });
        let api_manifest_path = api_package.map(|package| package.manifest_path.clone());
        let features = package_node
            .map(|node| node.features.clone())
            .unwrap_or_default();
        let api_features = api_package
            .and_then(|package| {
                graph_resolve
                    .nodes
                    .iter()
                    .find(|node| node.id == package.id)
            })
            .map(|node| node.features.clone())
            .unwrap_or_default();
        resolved.push(ExportPackage {
            mod_id: mod_id.clone(),
            package_id: package.id.clone(),
            version: package.version.clone(),
            manifest_path: package.manifest_path.clone(),
            api_manifest_path,
            api_package_id: api_package.map(|package| package.id.clone()),
            features,
            api_features,
        });
    }
    resolved.sort_by(|left, right| left.mod_id.cmp(&right.mod_id));
    Ok(resolved)
}

/// Resolve the exact graph Cargo builds, including path/registry patches and
/// dependency renames. A second locked query may verify the final graph.
pub(crate) fn graph(
    build_dir: &Path,
    dependencies: &[(String, String)],
    locked: bool,
) -> Result<Vec<ExportPackage>, String> {
    let mut cargo = crate::cli::cargo_command()?;
    cargo.args(["metadata", "-q", "--format-version", "1"]);
    if locked {
        cargo.arg("--locked");
    }
    let output = cargo
        .current_dir(build_dir)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "cannot resolve Rust export dependencies: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    resolve(&output.stdout, dependencies)
}

impl ExportPackage {
    pub(crate) fn snapshot(&self, root: &Path) -> Result<DependencyImportSnapshot, String> {
        let path = self
            .manifest_path
            .parent()
            .ok_or("export package manifest has no parent")?
            .join(yog_ids::file::EXPORT_CONTRACTS);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.capture_legacy(root)?
            }
            Err(error) => {
                return Err(format!(
                    "Rust exports {} v{}: {}: {error}",
                    self.mod_id,
                    self.version,
                    path.display()
                ));
            }
        };
        let metadata = decode_import_metadata(&bytes)
            .map_err(|error| format!("Rust exports {} v{}: {error}", self.mod_id, self.version))?;
        Ok(DependencyImportSnapshot {
            mod_id: self.mod_id.clone(),
            package_id: self.package_id.clone(),
            api_package_id: self.api_package_id.clone(),
            features: self.features.clone(),
            api_features: self.api_features.clone(),
            metadata,
        })
    }

    /// Older exports crates contain the same generated Rust import module,
    /// but no packaged metadata file. Compile a host-only probe against the
    /// exact resolved source and SDK, reusing Cargo's incremental cache.
    fn capture_legacy(&self, root: &Path) -> Result<Vec<u8>, String> {
        GeneratedImport::dependency_class(&self.mod_id)?;
        let package = self
            .manifest_path
            .parent()
            .ok_or("export package manifest has no parent")?;
        let api = self
            .api_manifest_path
            .as_deref()
            .and_then(Path::parent)
            .ok_or_else(|| {
                format!(
                    "Rust exports {} v{} has no resolved Yog API",
                    self.mod_id, self.version
                )
            })?;
        let relative = Path::new(yog_ids::project::SCRIPT_EXPORT_PROBES).join(&self.mod_id);
        super::artifacts::verify_ancestors(root, &relative.join("src"))?;
        let directory = root.join(relative);
        let source = directory.join("src");
        for file in [
            directory.join("Cargo.toml"),
            directory.join("Cargo.lock"),
            directory.join("project.lock"),
            directory.join(yog_ids::file::EXPORT_CONTRACTS),
            source.join("main.rs"),
        ] {
            super::artifacts::verify_file(&file)?;
        }
        fs::create_dir_all(&source).map_err(|error| error.to_string())?;
        let manifest = format!(
            r#"[package]
name = "yog-export-contract-probe"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]

[dependencies]
exports = {{ package = {:?}, path = {:?}, default-features = false, features = {:?} }}
yog-api = {{ path = {:?}, default-features = false, features = {:?} }}

[patch.crates-io]
yog-api = {{ path = {:?} }}
"#,
            crate::project::exports::crate_name(&self.mod_id),
            package
                .to_str()
                .ok_or("non-UTF8 Rust export package path")?,
            self.features,
            api.to_str().ok_or("non-UTF8 Yog API package path")?,
            self.api_features,
            api.to_str().ok_or("non-UTF8 Yog API package path")?,
        );
        crate::write_if_changed(&directory.join("Cargo.toml"), manifest)?;
        crate::write_if_changed(
            &source.join("main.rs"),
            r#"fn main() -> std::io::Result<()> {
    let path = std::env::args_os().nth(1).expect("metadata path");
    let metadata = exports::__yog_import_metadata();
    std::fs::write(path, yog_api::yog_data::to_bytes(&metadata))
}
"#,
        )?;
        // Seed exact registry versions from the complete project lock when
        // it changes, instead of resolving against arbitrary cached releases.
        let lock = fs::read_to_string(root.join(yog_ids::project::OBJ).join("Cargo.lock"))
            .map_err(|error| error.to_string())?;
        let seed = directory.join("project.lock");
        if fs::read_to_string(&seed).ok().as_deref() != Some(&lock) {
            crate::write_if_changed(&directory.join("Cargo.lock"), &lock)?;
            crate::write_if_changed(&seed, lock)?;
        }
        let output = crate::cli::cargo_command()?
            .args([
                "run",
                "--quiet",
                "--offline",
                "--",
                yog_ids::file::EXPORT_CONTRACTS,
            ])
            .current_dir(&directory)
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "cannot generate legacy Rust exports {} v{} with the resolved SDK: {}",
                self.mod_id,
                self.version,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        fs::read(directory.join(yog_ids::file::EXPORT_CONTRACTS)).map_err(|error| error.to_string())
    }
}

/// The preflight graph and the final linked graph may differ in generated
/// native dependencies. Verify that every selected export package is still
/// the exact same package before publishing the shared editor cache.
pub(crate) fn verify(
    packages: &[ExportPackage],
    snapshots: &[DependencyImportSnapshot],
) -> Result<(), String> {
    if packages.len() != snapshots.len()
        || packages.iter().zip(snapshots).any(|(package, snapshot)| {
            package.mod_id != snapshot.mod_id
                || package.package_id != snapshot.package_id
                || package.api_package_id != snapshot.api_package_id
                || package.features != snapshot.features
                || package.api_features != snapshot.api_features
        })
    {
        return Err("Rust export dependency resolution changed during native generation; retry with the final lock".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_direct_edge_wins_over_newer_transitive_or_cached_version() {
        let graph = json!({
            "packages": [
                {"id":"old","name":"yog_pipes_exports","version":"0.15.0","manifest_path":"/old/Cargo.toml"},
                {"id":"new","name":"yog_pipes_exports","version":"0.16.0","manifest_path":"/new/Cargo.toml"}
            ],
            "resolve": {"root": "mod", "nodes": [
                {"id":"mod","deps":[{"name":"yog_pipes","pkg":"old"}]},
                {"id":"old","deps":[{"name":"yog_pipes","pkg":"new"}]}
            ]}
        });
        let result = resolve(
            &serde_json::to_vec(&graph).unwrap(),
            &[("yog-pipes".into(), "=\"0.15.0\"".into())],
        )
        .unwrap();
        assert_eq!(result[0].version, "0.15.0");
        assert_eq!(result[0].package_id, "old");
        assert_eq!(result[0].manifest_path, PathBuf::from("/old/Cargo.toml"));
        assert!(
            resolve(
                &serde_json::to_vec(&graph).unwrap(),
                &[("other-mod".into(), "*".into())]
            )
            .is_err()
        );
    }

    #[test]
    fn wrong_package_under_the_expected_alias_is_rejected() {
        let graph = json!({
            "packages":[{"id":"wrong","name":"unrelated","version":"1.0.0","manifest_path":"/wrong/Cargo.toml"}],
            "resolve":{"root":"mod","nodes":[{"id":"mod","deps":[{"name":"yog_pipes","pkg":"wrong"}]}]}
        });
        assert!(
            resolve(
                &serde_json::to_vec(&graph).unwrap(),
                &[("yog-pipes".into(), "*".into())]
            )
            .unwrap_err()
            .contains("unexpected package")
        );
    }
}

#[cfg(test)]
mod actual_package_tests {
    use super::*;
    use yog_script_build::native::{NativeSource, ProjectImports};

    /// Exercises the published legacy crate (which has no exports.ydata)
    /// through Cargo and uses the actual VLSI network service in both the
    /// compiler and the editor cache. No hand-written metadata or selection.
    #[test]
    #[ignore = "requires the published Yog Pipes 0.15.0 source and VLSI checkout"]
    fn real_pipes_legacy_dependency_generates_vlsi_imports() {
        let pipes = PathBuf::from(
            std::env::var_os("YOG_PIPES_EXPORT_FIXTURE").expect("published Pipes fixture"),
        );
        let vlsi = PathBuf::from(std::env::var_os("YOG_VLSI_FIXTURE").expect("VLSI fixture"));
        let api = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../yog-api")
            .canonicalize()
            .unwrap();
        let root = std::env::temp_dir().join(format!("yog-real-pipes-{}", std::process::id()));
        let obj = root.join(yog_ids::project::OBJ);
        fs::create_dir_all(&obj).unwrap();
        let manifest = format!(
            r#"[package]
name = "real-pipes-probe"
version = "0.0.0"
edition = "2024"
[workspace]
[lib]
path = "lib.rs"
[dependencies]
yog-pipes = {{ package = "yog_pipes_exports", path = {:?} }}
[patch.crates-io]
yog-api = {{ path = {:?} }}
"#,
            pipes.to_str().unwrap(),
            api.to_str().unwrap()
        );
        fs::write(obj.join("Cargo.toml"), manifest).unwrap();
        fs::write(obj.join("lib.rs"), "").unwrap();
        fs::write(
            root.join(yog_ids::file::MANIFEST),
            "[mod]\nid='probe'\n[dependencies.exports]\nyog-pipes='0.15.0'\n",
        )
        .unwrap();
        let workspace_lock = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
        fs::copy(workspace_lock, obj.join("Cargo.lock")).unwrap();
        let dependencies = [("yog-pipes".to_owned(), "0.15.0".to_owned())];
        let packages = graph(&obj, &dependencies, false).unwrap();
        assert_eq!(packages[0].version, "0.15.0");
        assert!(
            !pipes.join(yog_ids::file::EXPORT_CONTRACTS).exists(),
            "fixture must be the legacy package"
        );
        let snapshot = packages[0].snapshot(&root).unwrap();
        // The current VLSI checkout deliberately has no authored snapshot.
        // Assert signatures against the published dependency itself rather
        // than the removed imports/pipes.ydata or old PascalCase paths.
        for (symbol, method, success, parameters) in [
            ("level", "Level", "u8", &["string", "PipePos", "u8"][..]),
            (
                "emit",
                "Emit",
                "Void",
                &["string", "PipePos", "u8", "u8"][..],
            ),
            (
                "network_info",
                "NetworkInfo",
                "NetworkInfo?",
                &["string", "PipePos"][..],
            ),
            ("refresh", "Refresh", "Void", &["PipePos"][..]),
            (
                "set_color",
                "SetColor",
                "Void",
                &["string", "PipePos", "u8"][..],
            ),
            (
                "unregister_endpoint",
                "UnregisterEndpoint",
                "Void",
                &["string", "PipePos"][..],
            ),
            ("wake", "Wake", "Void", &["PipePos"][..]),
        ] {
            let generated = GeneratedImport::from_metadata(
                &snapshot.metadata,
                &format!("yog-pipes:{symbol}"),
                "YogPipes",
                true,
            )
            .unwrap();
            assert_eq!(generated.binding.method_name, method);
            assert_eq!(generated.binding.success, success);
            assert_eq!(generated.binding.error, "string");
            assert!(generated.binding.optional_transport);
            assert_eq!(
                generated
                    .binding
                    .parameters
                    .iter()
                    .map(|parameter| parameter.ty.as_str())
                    .collect::<Vec<_>>(),
                parameters
            );
        }
        let mut imports = ProjectImports::default();
        imports
            .add_dependency("yog-pipes", &snapshot.metadata)
            .unwrap();
        // The real service now uses an authored value object for the face
        // offset. Include its checked declaration, not a synthetic stub.
        let cable_files = [
            "src/cables/models/CableFaceOffset.ys",
            "src/cables/services/CableNetworkService.ys",
        ];
        let cable_sources = cable_files.map(|name| fs::read_to_string(vlsi.join(name)).unwrap());
        let sources = cable_files
            .iter()
            .zip(&cable_sources)
            .map(|(name, text)| NativeSource { name, text })
            .collect::<Vec<_>>();
        let output = imports.lower(&sources).unwrap();
        assert!(output.code.contains("yog_verified_import_"));
        verify(
            &graph(&obj, &dependencies, true).unwrap(),
            std::slice::from_ref(&snapshot),
        )
        .unwrap();
        DependencyImportSnapshot::write_cache(&root, vec![snapshot]).unwrap();
        assert!(
            ProjectImports::read_manifest(&root)
                .unwrap()
                .editor_sources()
                .iter()
                .any(|(name, source)| name.ends_with("YogPipes.g.ys")
                    && [
                        "NetworkInfo(",
                        "Level(",
                        "Emit(",
                        "Refresh(",
                        "SetColor(",
                        "UnregisterEndpoint(",
                        "Wake("
                    ]
                    .iter()
                    .all(|method| source.contains(method)))
        );
        eprintln!(
            "Actual legacy Yog Pipes: {} unsupported contracts reported, typed network service and editor cache verified",
            imports.unsupported().len()
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
