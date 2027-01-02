//! A mod's Yog Script built for the JVM: a jar per game version the
//! loader SDK runs, made for that version's Java, each in the `.yog` as
//! `scripts/<mc>/<mod>.jar` — the hosts load their own version's.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use yog_script_build::{
    JvmCompile, JvmProject, JvmSources, compile_published_jar, generate_java_with_imports,
};

use super::{
    artifacts::{self, Backend},
    targets::TargetPlan,
};
use crate::diagnostics;
use crate::project::manifest::YogToml;

/// What a mod's compiled Yog Script's package starts with: `yogscript.<mod>`.
use yog_ids::script_jvm::PACKAGE_ROOT;
/// Where its builds work, under the build folder.
const WORK_DIR: &str = "scripts";
/// The compiler, on `PATH` when no JDK of the version's Java is installed
/// (a newer one compiles for an older release); in a JDK, with the
/// platform's executable suffix (`javac.exe` on Windows).
const JAVAC: &str = "javac";
/// Where a JDK keeps its tools.
const JDK_BIN: &str = "bin";

/// Generate JVM source once after the project's normal source checks, and
/// publish the exact text to its stable inspection paths. No JDK required.
pub(crate) fn generate(
    root: &Path,
    meta: &YogToml,
    content: &[(String, String)],
    targets: &TargetPlan,
) -> Result<JvmSources, String> {
    let snapshot = targets.jvm_snapshot(root)?;
    let files = yog_script_build::FilesBeside {
        base: root.to_path_buf(),
    };
    let package = format!("{PACKAGE_ROOT}.{}", yog_ids::mod_lib_name(&meta.id));
    let project = JvmProject {
        package: &package,
        to_server: meta.to_server,
        files: Some(&files),
        mod_id: &meta.id,
        content,
    };
    let generated = generate_java_with_imports(
        &snapshot.sources,
        &project,
        &snapshot.records,
        &snapshot.enums,
    )
    .map_err(|problems| {
        diagnostics::report_all(&problems);
        problems.iter().for_each(|d| yog_logging::error!("{d}"));
        "the Yog Script did not generate JVM source".to_owned()
    })?;
    artifacts::publish(
        root,
        Backend::Java,
        generated
            .files()
            .iter()
            .map(|file| (file.source_path.as_str(), file.class.source.as_str())),
    )?;
    Ok(generated)
}

/// The mod's scripts' jars as `.yog` entries. Every Java release compiles
/// the same checked source snapshot published by the generator.
pub(crate) fn jars(
    root: &Path,
    meta: &YogToml,
    build_dir: &Path,
    generated: &JvmSources,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    if generated.files().is_empty() {
        return Ok(Vec::new());
    }
    let home = yog_home::Home::locate()?;
    let resolver = yog_home::targets::Resolver::new(&home)?;
    let api = resolver.java_api_jar().ok_or(
        "Yog Script needs the loader SDK's java-api jar: `./build.sh build api` in the SDK",
    )?;
    let paths = generated
        .files()
        .iter()
        .map(|file| artifacts::published_input(root, Backend::Java, &file.source_path))
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (mc, java) in versions(&resolver)? {
        let javac = resolver.jdk(java)?.map_or_else(
            || PathBuf::from(JAVAC),
            |jdk| {
                jdk.join(JDK_BIN)
                    .join(format!("{JAVAC}{}", std::env::consts::EXE_SUFFIX))
            },
        );
        let work = build_dir.join(WORK_DIR).join(&mc);
        let jar = build_dir
            .join(WORK_DIR)
            .join(format!("{mc}-{}.jar", meta.id));
        let b = JvmCompile {
            javac: &javac,
            release: java,
            classpath: std::slice::from_ref(&api),
            work: &work,
        };
        if let Err(problems) = compile_published_jar(generated, &paths, &b, &jar) {
            diagnostics::report_all(&problems);
            problems.iter().for_each(|d| yog_logging::error!("{d}"));
            return Err(format!("the Yog Script didn't build for {mc}"));
        }
        let bytes = std::fs::read(&jar).map_err(|e| format!("{}: {e}", jar.display()))?;
        out.push((
            format!("{}/{mc}/{}.jar", yog_ids::archive::SCRIPTS, meta.id),
            bytes,
        ));
        yog_logging::info!("scripts for {mc} (Java {java})");
    }
    Ok(out)
}

/// The game versions the SDK's loaders run, each with its Java.
fn versions(resolver: &yog_home::targets::Resolver) -> Result<BTreeMap<String, u32>, String> {
    let mut out = BTreeMap::new();
    for t in resolver.targets()? {
        if let (Some(mc), Some(java)) = (t.variant.clone(), t.java()) {
            out.insert(mc, java);
        }
    }
    if out.is_empty() {
        return Err("no game version to build the Yog Script for: no loader SDK".into());
    }
    Ok(out)
}
