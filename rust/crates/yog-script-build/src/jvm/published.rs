//! javac's public JavaCompiler interface reads the authoritative .g.java
//! files through logical Class.java URIs. No source tree is materialized
//! for each target release, and IDE paths remain the actual inputs.

use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{ChildStdin, Stdio},
};
use yog_data::{Atom, Diagnostic};
use yog_ids::script_problem;

use super::{JvmCompile, JvmSources, write_jar};

const DRIVER_NAME: &str = "YogPublishedCompiler.java";
const DRIVER: &str = include_str!("YogPublishedCompiler.java");
const MANIFEST: &str = "sources.list";

fn failed(message: impl std::fmt::Display) -> Vec<Diagnostic> {
    vec![Diagnostic::error(
        Atom::new(script_problem::NOT_COMPILED),
        message.to_string(),
    )]
}

/// Compile exactly the generated files published by the current project.
/// The selected JDK's Java launcher obtains javac via ToolProvider; only
/// its logical file names differ from the physical .g.java paths.
pub fn compile_published_jar(
    generated: &JvmSources,
    paths: &[PathBuf],
    build: &JvmCompile<'_>,
    jar: &Path,
) -> Result<(), Vec<Diagnostic>> {
    let manifest = input_manifest(generated, paths, build)?;
    let classes = build.work.join("classes");
    let _ = fs::remove_dir_all(build.work);
    fs::create_dir_all(&classes).map_err(failed)?;
    let driver = build.work.join(DRIVER_NAME);
    let list = build.work.join(MANIFEST);
    fs::write(&driver, DRIVER).map_err(failed)?;
    fs::write(&list, manifest).map_err(failed)?;
    compile(generated, build, &driver, &list, &classes)?;
    let mods = generated
        .files()
        .iter()
        .flat_map(|file| file.class.mods.iter().cloned())
        .collect::<Vec<_>>();
    write_jar(&classes, &mods, jar).map_err(failed)
}

fn input_manifest(
    generated: &JvmSources,
    paths: &[PathBuf],
    build: &JvmCompile<'_>,
) -> Result<String, Vec<Diagnostic>> {
    if generated.files().len() != paths.len() {
        return Err(failed("generated Java source/path count mismatch"));
    }
    let work = fs::canonicalize(build.work).unwrap_or_else(|_| build.work.to_path_buf());
    let mut seen = BTreeSet::new();
    let mut manifest = String::new();
    for (source, path) in generated.files().iter().zip(paths) {
        let canonical = fs::canonicalize(path).map_err(failed)?;
        if canonical.starts_with(&work) || !seen.insert(canonical.clone()) {
            return Err(failed(format!(
                "invalid published Java input: {}",
                path.display()
            )));
        }
        let absolute = std::path::absolute(path).map_err(failed)?;
        let name = absolute
            .to_str()
            .ok_or_else(|| failed("generated Java path must be UTF-8"))?;
        // Paths only. The expected bytes travel through stdin for validation,
        // never as a second on-disk source input.
        manifest.push_str(&source.class.name);
        manifest.push('\0');
        manifest.push_str(name);
        manifest.push('\0');
    }
    Ok(manifest)
}

fn compile(
    generated: &JvmSources,
    build: &JvmCompile<'_>,
    driver: &Path,
    list: &Path,
    classes: &Path,
) -> Result<(), Vec<Diagnostic>> {
    let java = build
        .javac
        .with_file_name(format!("java{}", std::env::consts::EXE_SUFFIX));
    let classpath = std::env::join_paths(build.classpath).map_err(failed)?;
    let mut child = substrate_process::command(java)
        .arg("--source")
        .arg("17")
        .arg(driver)
        .arg(list)
        .arg("--release")
        .arg(build.release.to_string())
        .arg("-encoding")
        .arg("UTF-8")
        .arg("-d")
        .arg(classes)
        .arg("-cp")
        .arg(classpath)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let sent = send_snapshot(
        generated,
        child
            .stdin
            .take()
            .ok_or_else(|| failed("missing Java compiler stdin"))?,
    );
    let output = child.wait_with_output().map_err(failed)?;

    if output.status.success() {
        sent.map_err(failed)
    } else {
        Err(failed(format!(
            "javac rejected the published generated code:\n{}",
            String::from_utf8_lossy(&output.stderr)
        )))
    }
}

fn send_snapshot(generated: &JvmSources, mut pipe: ChildStdin) -> std::io::Result<()> {
    for source in generated.files() {
        let bytes = source.class.source.as_bytes();
        let size = u32::try_from(bytes.len()).map_err(std::io::Error::other)?;
        pipe.write_all(&size.to_be_bytes())?;
        pipe.write_all(bytes)?;
    }
    Ok(())
}
