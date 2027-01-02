//! Yog Script built for the JVM: each source compiled to Java
//! (`yog-script-java`), `javac` run on them, and a jar made of the classes
//! with its mods listed for `ServiceLoader` — what a `.yog` carries under
//! `scripts/` and the hosts load.

mod published;
pub use published::compile_published_jar;

use std::io::Write;
use std::path::{Path, PathBuf};

use yog_data::Diagnostic;
use yog_ids::script_problem;

/// Where a jar lists a service's providers.
const SERVICES_DIR: &str = "META-INF/services";
/// What separates a package's names.
const DOT: char = '.';
/// What separates a jar's folders: `/` whatever the platform (zip's).
const SLASH: char = '/';

/// What a build for one game version needs: `javac`, the Java the version
/// runs (its `java_version`), what the code is compiled against (that
/// version's loader jar), the package its classes go in, a folder to work in.
pub struct JvmBuild<'a> {
    pub javac: &'a Path,
    pub release: u32,
    pub classpath: &'a [PathBuf],
    pub package: &'a str,
    pub work: &'a Path,
    /// Its mod says it sends to the server (`yog.toml`'s `[network] to_server`).
    pub to_server: bool,
    /// The mod's files its sources include.
    pub files: Option<&'a dyn yog_script_analyze::macros::ModFiles>,
    /// The mod's id: its content's namespace.
    pub mod_id: &'a str,
    /// The mod's content files, each (kind, id): what its content
    /// declarations bind to.
    pub content: &'a [(String, String)],
}

/// Checked, target-independent JVM generation context. Java releases
/// affect javac, not the emitted source, so a project only lowers once.
pub struct JvmProject<'a> {
    pub package: &'a str,
    pub to_server: bool,
    pub files: Option<&'a dyn yog_script_analyze::macros::ModFiles>,
    pub mod_id: &'a str,
    pub content: &'a [(String, String)],
}

/// One actual Java class, with its originating Yog Script path.
pub struct GeneratedJava {
    pub source_path: String,
    pub class: yog_script_java::JavaClass,
}

/// Checked source snapshot, reused for all requested Java releases.
pub struct JvmSources {
    package: String,
    files: Vec<GeneratedJava>,
}

impl JvmSources {
    /// The exact code that is passed to javac.
    pub fn files(&self) -> &[GeneratedJava] {
        &self.files
    }
}

/// Generate each source once, preserving its actual project-relative path.
pub fn generate_java(
    sources: &[(String, String)],
    project: &JvmProject<'_>,
) -> Result<JvmSources, Vec<Diagnostic>> {
    generate_java_with_records(sources, project, &[])
}

/// Generate the JVM snapshot using its verified dependency record metadata.
pub fn generate_java_with_records(
    sources: &[(String, String)],
    project: &JvmProject<'_>,
    records: &[yog_codegen_ys::interop::RecordBinding],
) -> Result<JvmSources, Vec<Diagnostic>> {
    generate_java_with_imports(sources, project, records, &[])
}

/// Generate the JVM snapshot using verified provider compound metadata.
pub fn generate_java_with_imports(
    sources: &[(String, String)],
    project: &JvmProject<'_>,
    records: &[yog_codegen_ys::interop::RecordBinding],
    enums: &[yog_codegen_ys::interop::EnumBinding],
) -> Result<JvmSources, Vec<Diagnostic>> {
    let env = yog_script_analyze::Env {
        to_server: project.to_server,
        files: project.files,
        content: Some(project.content),
        ..Default::default()
    };
    let decls: Vec<Vec<yog_script_analyze::ast::Decl>> = sources
        .iter()
        .map(|(name, text)| yog_script_analyze::declarations(name, text, env))
        .collect();
    let mut files = Vec::with_capacity(sources.len());
    let mut names = std::collections::BTreeMap::new();
    for (i, (name, text)) in sources.iter().enumerate() {
        let others: Vec<&[yog_script_analyze::ast::Decl]> =
            project_but(&decls, i).map(|(_, d)| d).collect();
        let checked = yog_script_analyze::check_in(
            name,
            text,
            yog_script_analyze::Env {
                others: &others,
                ..env
            },
        );
        if checked.problems.iter().any(Diagnostic::is_error) {
            return Err(checked.problems);
        }
        let named: Vec<(&str, &[yog_script_analyze::ast::Decl])> = project_but(&decls, i)
            .map(|(j, d)| (sources[j].0.as_str(), d))
            .collect();
        let target = yog_script_java::Target {
            package: project.package,
            mod_id: Some(project.mod_id),
            others: &named,
        };
        let generated_import = name.starts_with(&format!("{}/", yog_ids::project::SCRIPT_IMPORTS));
        let class = yog_script_java::compile_in_with_imports(
            (name, text),
            &checked,
            &target,
            if generated_import { records } else { &[] },
            if generated_import { enums } else { &[] },
        )?;
        if let Some(previous) = names.insert(class.name.clone(), name) {
            return Err(vec![
                Diagnostic::error(
                    yog_data::Atom::new(script_problem::NOT_COMPILED),
                    format!("JVM class {} is also generated by {previous}", class.name),
                )
                .in_file(yog_data::Atom::new(name)),
            ]);
        }
        files.push(GeneratedJava {
            source_path: name.clone(),
            class,
        });
    }
    Ok(JvmSources {
        package: project.package.to_owned(),
        files,
    })
}

/// The external Java compiler and its release-specific build directory.
pub struct JvmCompile<'a> {
    pub javac: &'a Path,
    pub release: u32,
    pub classpath: &'a [PathBuf],
    pub work: &'a Path,
}

/// Compatibility entry point for callers that supply in-memory source.
/// A project uses compile_published_jar instead, without a second source tree.
pub fn compile_generated_jar(
    generated: &JvmSources,
    b: &JvmCompile<'_>,
    jar: &Path,
) -> Result<(), Vec<Diagnostic>> {
    let src = b.work.join("java");
    let classes = b.work.join("classes");
    let fail = |e: std::io::Error| {
        vec![Diagnostic::error(
            yog_data::Atom::new(script_problem::NOT_COMPILED),
            e.to_string(),
        )]
    };
    let _ = std::fs::remove_dir_all(b.work);
    std::fs::create_dir_all(&classes).map_err(fail)?;
    let dir = generated
        .package
        .split(DOT)
        .fold(src, |path, part| path.join(part));
    std::fs::create_dir_all(&dir).map_err(fail)?;
    let mut files = Vec::with_capacity(generated.files.len());
    let mut mods = Vec::new();
    for generated in &generated.files {
        let class = &generated.class;
        let file = dir.join(format!("{}.java", class.name));
        std::fs::write(&file, &class.source).map_err(fail)?;
        files.push(file);
        mods.extend(class.mods.iter().cloned());
    }
    javac(b, &files, &classes)?;
    write_jar(&classes, &mods, jar).map_err(fail)
}

/// Compatibility entry point: generate and compile one Java release.
pub fn build_jar(
    sources: &[(String, String)],
    b: &JvmBuild<'_>,
    jar: &Path,
) -> Result<(), Vec<Diagnostic>> {
    let generated = generate_java(
        sources,
        &JvmProject {
            package: b.package,
            to_server: b.to_server,
            files: b.files,
            mod_id: b.mod_id,
            content: b.content,
        },
    )?;
    compile_generated_jar(
        &generated,
        &JvmCompile {
            javac: b.javac,
            release: b.release,
            classpath: b.classpath,
            work: b.work,
        },
        jar,
    )
}

/// Every source's declarations but the `skip`th's, each with its index.
fn project_but(
    decls: &[Vec<yog_script_analyze::ast::Decl>],
    skip: usize,
) -> impl Iterator<Item = (usize, &[yog_script_analyze::ast::Decl])> {
    decls
        .iter()
        .enumerate()
        .filter(move |(j, _)| *j != skip)
        .map(|(j, d)| (j, d.as_slice()))
}

/// `javac` on `files`, its classes into `classes`.
fn javac(b: &JvmCompile<'_>, files: &[PathBuf], classes: &Path) -> Result<(), Vec<Diagnostic>> {
    let classpath = std::env::join_paths(b.classpath).map_err(|e| {
        vec![Diagnostic::error(
            yog_data::Atom::new(script_problem::NOT_COMPILED),
            e.to_string(),
        )]
    })?;
    let out = substrate_process::command(b.javac)
        .arg("--release")
        .arg(b.release.to_string())
        .arg("-encoding")
        .arg("UTF-8")
        .arg("-d")
        .arg(classes)
        .arg("-cp")
        .arg(classpath)
        .args(files)
        .output()
        .map_err(|e| {
            vec![Diagnostic::error(
                yog_data::Atom::new(script_problem::NOT_COMPILED),
                format!("javac: {e}"),
            )]
        })?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr).to_string();
    Err(vec![Diagnostic::error(
        yog_data::Atom::new(script_problem::NOT_COMPILED),
        format!("javac rejected the compiled code (a compiler bug):\n{said}"),
    )])
}

/// The jar: every class under `classes`, and the mods listed.
fn write_jar(classes: &Path, mods: &[String], jar: &Path) -> std::io::Result<()> {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(jar)?);
    let options = zip::write::SimpleFileOptions::default();
    for file in walk(classes)? {
        let name = file
            .strip_prefix(classes)
            .map_err(std::io::Error::other)?
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(&SLASH.to_string());
        zip.start_file(name, options)?;
        zip.write_all(&std::fs::read(&file)?)?;
    }
    if !mods.is_empty() {
        zip.start_file(
            format!(
                "{SERVICES_DIR}{SLASH}{}",
                yog_script_ids::jvm::MOD_INTERFACE
            ),
            options,
        )?;
        zip.write_all(mods.join("\n").as_bytes())?;
    }
    zip.finish()?;
    Ok(())
}

/// Every file under `dir`.
fn walk(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            out.extend(walk(&path)?);
        } else {
            out.push(path);
        }
    }
    Ok(out)
}
