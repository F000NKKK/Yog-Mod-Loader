//! `yog publish exports`: the mod's `#[yog_export]` items as a crate on crates.io.

use crate::project::exports::{self, ExportItem, collect_rs_files};
use crate::project::manifest::{
    DEFAULT_EDITION, DEFAULT_LICENSE, MANIFEST, YogToml, latest_yog_api_version, project_root,
};

use crate::cli::pipeline::prepare::write_file;

/// What a mod's exports crate is made of.
struct Crate {
    name: String,
    mod_id: String,
    version: String,
    items: Vec<ExportItem>,
    /// The mod's sources, for the imports its items need.
    sources: Vec<String>,
}

/// The mod's `#[yog_export]` items, and what they're published under.
fn scan(proj: &std::path::Path, manifest: &YogToml) -> Result<Crate, String> {
    let src_dir = proj.join(yog_ids::project::SRC);
    if !src_dir.exists() {
        return Err("no src/ directory — nothing to export".into());
    }
    let sources = collect_rs_files(&src_dir)?
        .iter()
        .map(|p| std::fs::read_to_string(p).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    let items = sources.iter().flat_map(|src| exports::scan(src)).collect();
    Ok(Crate {
        name: exports::crate_name(&manifest.id),
        mod_id: manifest.id.clone(),
        version: manifest.version.clone(),
        items,
        sources,
    })
}

/// Writes the exports crate into `dir`: its `Cargo.toml` and `src/lib.rs`.
fn write_crate(dir: &std::path::Path, c: &Crate, manifest: &YogToml) -> Result<(), String> {
    let (system_uses, type_uses) = exports::collect_uses(&c.items, &c.sources);
    eprintln!("==> generating {} ({} export(s))", c.name, c.items.len());
    eprintln!("    system_uses: {system_uses:?}");
    eprintln!("    type_uses: {type_uses:?}");
    crate::files::remove(dir);
    std::fs::create_dir_all(dir.join(yog_ids::project::SRC)).map_err(|e| e.to_string())?;
    // Exports crates default to MIT OR Apache-2.0 regardless of the mod's own
    // license — an AGPL mod would otherwise force every consumer's dependency
    // tree under AGPL too, which kills adoption. `[mod] exports_license = "..."`
    // opts into a different license.
    let license = manifest
        .exports_license
        .clone()
        .unwrap_or_else(|| DEFAULT_LICENSE.to_string());
    // Resolve versions dynamically (same logic as `yog build`)
    let latest = latest_yog_api_version();
    let cargo_toml = exports::cargo_toml(&exports::CrateMeta {
        name: &c.name,
        version: &c.version,
        edition: manifest.edition.as_deref().unwrap_or(DEFAULT_EDITION),
        authors: &manifest.authors.join(", "),
        license: &license,
        mod_id: &c.mod_id,
        yog_api: manifest.yog_api_version.as_deref().unwrap_or(&latest),
    });
    write_file(&dir.join("Cargo.toml"), cargo_toml.as_bytes())?;
    let lib_rs = exports::lib_rs(&c.mod_id, &c.version, &c.items, &system_uses, &type_uses);
    write_file(
        &dir.join(yog_ids::project::SRC).join("lib.rs"),
        lib_rs.as_bytes(),
    )?;
    let functions = c.items.iter().any(|item| {
        item.kind == exports::ExportKind::Fn && exports::import_signature(&item.source).is_some()
    });
    write_contracts(dir, &c.name, &c.mod_id, functions)
}

/// Capture the actual compiled Schema and Rust layout, not a reconstruction
/// from source tokens. The ephemeral example is never part of the package.
fn write_contracts(
    dir: &std::path::Path,
    crate_name: &str,
    mod_id: &str,
    functions: bool,
) -> Result<(), String> {
    use yog_codegen_ys::interop::{ImportMetadata, decode_import_metadata};
    let destination = dir.join(yog_ids::file::EXPORT_CONTRACTS);
    if !functions {
        let metadata = ImportMetadata {
            contracts: vec![],
            requests: vec![],
            result_contracts: vec![],
            result_layouts: vec![],
            object_interfaces: None,
            object_templates: None,
            object_results: None,
        };
        return write_file(&destination, &yog_data::to_bytes(&metadata));
    }
    const EXAMPLE: &str = "yog_capture_export_contracts";
    let examples = dir.join("examples");
    let source = examples.join(format!("{EXAMPLE}.rs"));
    std::fs::create_dir_all(&examples).map_err(|error| error.to_string())?;
    write_file(&source, contract_example(crate_name).as_bytes())?;
    // Declare the temporary target explicitly: normalized Cargo packages
    // set autoexamples = false. Restore the exact publication manifest
    // before packaging, including when Cargo fails.
    let manifest = dir.join("Cargo.toml");
    let original = std::fs::read_to_string(&manifest).map_err(|error| error.to_string())?;
    let temporary = format!(
        "{original}\n[[example]]\nname = {EXAMPLE:?}\npath = {:?}\n",
        format!("examples/{EXAMPLE}.rs")
    );
    write_file(&manifest, temporary.as_bytes())?;
    let result = crate::cli::pipeline::targets::cargo_command().and_then(|mut cargo| {
        cargo
            .args([
                "run",
                "--quiet",
                "--example",
                EXAMPLE,
                "--",
                yog_ids::file::EXPORT_CONTRACTS,
            ])
            .current_dir(dir)
            .status()
            .map_err(|error| format!("compiling export contracts: {error}"))
    });
    write_file(&manifest, original.as_bytes())?;
    std::fs::remove_file(&source).map_err(|error| error.to_string())?;
    std::fs::remove_dir(&examples).map_err(|error| error.to_string())?;
    if !result?.success() {
        return Err(
            "cannot compile export contracts; use an SDK with Rust import metadata support".into(),
        );
    }
    let bytes = std::fs::read(&destination).map_err(|error| error.to_string())?;
    let metadata = decode_import_metadata(&bytes)?;
    if metadata.contracts.is_empty()
        || metadata
            .contracts
            .iter()
            .any(|contract| yog_ids::split(&contract.descriptor.address).0 != mod_id)
    {
        return Err("compiled export contracts do not match the published mod".into());
    }
    Ok(())
}

fn contract_example(crate_name: &str) -> String {
    format!(
        r#"fn main() -> std::io::Result<()> {{
    let path = std::env::args_os().nth(1).expect("metadata path");
    let metadata = {crate_name}::__yog_import_metadata();
    std::fs::write(path, yog_api::yog_data::to_bytes(&metadata))
}}
"#
    )
}

/// Scans the mod for `#[yog_export]` items, generates an `-exports` crate,
/// and publishes it to crates.io (`dry_run`: only generates it).
pub(crate) fn publish_exports(dry_run: bool) -> Result<(), String> {
    let proj = project_root()?;
    let manifest = YogToml::read(&proj.join(MANIFEST))?;
    let c = scan(&proj, &manifest)?;
    if c.items.is_empty() {
        eprintln!("==> no #[yog_export] items found — nothing to publish");
        return Ok(());
    }
    // Generated in obj/exports/<crate>/.
    let dir = proj
        .join(yog_ids::project::OBJ)
        .join(EXPORTS_DIR)
        .join(&c.name);
    write_crate(&dir, &c, &manifest)?;
    if dry_run {
        eprintln!("==> dry-run: skipping cargo publish");
        eprintln!("    generated crate is at: {}", dir.display());
        eprintln!("    Run `cargo publish` manually from that directory, or");
        eprintln!("    re-run without --dry-run to publish automatically.");
        return Ok(());
    }
    eprintln!("==> cargo publish (--allow-dirty)");
    let status = crate::cli::pipeline::targets::cargo_command()?
        .args(["publish", "--allow-dirty"])
        .current_dir(&dir)
        .status()
        .map_err(|e| format!("cargo publish failed: {e}"))?;
    if !status.success() {
        return Err(format!("cargo publish exited with {status}"));
    }
    crate::files::remove(&dir);
    eprintln!("==> published {} v{}", c.name, c.version);
    Ok(())
}

/// Where exports crates are generated, under `obj/`.
const EXPORTS_DIR: &str = "exports";

#[cfg(test)]
mod contract_tests {
    use super::*;
    use std::{fs, path::PathBuf};
    use yog_codegen_ys::interop::decode_import_metadata;

    #[test]
    #[ignore = "requires published Yog Pipes 0.15.0 source and the VLSI legacy reference"]
    fn compiled_export_contract_is_in_package_without_ephemeral_example() {
        let pipes = PathBuf::from(
            std::env::var_os("YOG_PIPES_EXPORT_FIXTURE").expect("published Pipes fixture"),
        );
        let vlsi = PathBuf::from(std::env::var_os("YOG_VLSI_FIXTURE").expect("VLSI reference"));
        let api = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../yog-api")
            .canonicalize()
            .unwrap();
        let directory =
            std::env::temp_dir().join(format!("yog-publish-contracts-{}", std::process::id()));
        fs::create_dir_all(directory.join("src")).unwrap();
        let mut cargo = fs::read_to_string(pipes.join("Cargo.toml")).unwrap();
        cargo.push_str(&format!(
            "\n[patch.crates-io]\nyog-api = {{ path = {:?} }}\n",
            api.to_str().unwrap()
        ));
        fs::write(directory.join("Cargo.toml"), cargo).unwrap();
        fs::copy(pipes.join("src/lib.rs"), directory.join("src/lib.rs")).unwrap();
        fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock"),
            directory.join("Cargo.lock"),
        )
        .unwrap();
        write_contracts(&directory, "yog_pipes_exports", "yog-pipes", true).unwrap();
        let actual = fs::read(directory.join(yog_ids::file::EXPORT_CONTRACTS)).unwrap();
        let previous = fs::read(vlsi.join("imports/pipes.ydata")).unwrap();
        let actual = decode_import_metadata(&actual).unwrap();
        let previous = decode_import_metadata(&previous).unwrap();
        // The historical VLSI snapshot predates tuple and enum layout support.
        // Existing contracts and layouts must remain exact; newly supported
        // layouts are additive and must not disappear from the compiled package.
        assert_eq!(actual.contracts, previous.contracts);
        assert_eq!(actual.result_contracts, previous.result_contracts);
        assert_eq!(actual.object_interfaces, previous.object_interfaces);
        assert_eq!(actual.object_templates, previous.object_templates);
        assert_eq!(actual.requests.len(), previous.requests.len() + 3);
        assert_eq!(
            actual.result_layouts.len(),
            previous.result_layouts.len() + 4
        );
        for layout in &previous.requests {
            assert!(
                actual.requests.contains(layout),
                "request layout changed: {}",
                layout.address
            );
        }
        for layout in &previous.result_layouts {
            assert!(
                actual.result_layouts.contains(layout),
                "result layout changed: {}",
                layout.address
            );
        }
        let added_requests = actual
            .requests
            .iter()
            .filter(|layout| !previous.requests.contains(layout))
            .map(|layout| layout.address.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        let added_results = actual
            .result_layouts
            .iter()
            .filter(|layout| !previous.result_layouts.contains(layout))
            .map(|layout| layout.address.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            added_requests,
            [
                "yog-pipes:broadcast",
                "yog-pipes:post",
                "yog-pipes:register_kind",
            ]
            .into_iter()
            .collect()
        );
        assert_eq!(
            added_results,
            [
                "yog-pipes:indication",
                "yog-pipes:latest",
                "yog-pipes:pipe_info",
                "yog-pipes:receive",
            ]
            .into_iter()
            .collect()
        );
        assert!(!directory.join("examples").exists());
        let list = crate::cli::cargo_command()
            .unwrap()
            .args(["package", "--list", "--allow-dirty", "--offline"])
            .current_dir(&directory)
            .output()
            .unwrap();
        assert!(
            list.status.success(),
            "{}",
            String::from_utf8_lossy(&list.stderr)
        );
        let list = String::from_utf8(list.stdout).unwrap();
        assert!(
            list.lines()
                .any(|name| name == yog_ids::file::EXPORT_CONTRACTS)
        );
        assert!(!list.contains("yog_capture_export_contracts"));
        fs::remove_dir_all(directory).unwrap();
    }
}
