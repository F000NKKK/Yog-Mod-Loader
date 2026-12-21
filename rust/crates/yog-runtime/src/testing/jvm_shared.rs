//! The tests' one JVM (a process may start one), shared by every JVM test.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use substrate_lock::Locked;

use jni::JavaVM;

use crate::testing::jvm::{javac_path, jdk, start};

/// The tests' one JVM (a process may start one): its classes in one
/// directory each test compiles its sources into (found when first asked
/// for, so a test compiling after another started it is fine), and Mixin's
/// and ASM's jars when they're in Gradle's cache (`YOG_MIXIN_CP` overrides).
pub struct Shared {
    pub jdk: PathBuf,
    pub classes: PathBuf,
    /// Mixin's and ASM's jars, when found: what the nanite tests need.
    pub mixin: Option<OsString>,
    pub vm: JavaVM,
}

static SHARED: std::sync::OnceLock<Option<Shared>> = std::sync::OnceLock::new();

/// The shared JVM, started the first time; `None` without a JDK.
pub fn shared() -> Option<&'static Shared> {
    SHARED
        .get_or_init(|| {
            let jdk = jdk()?;
            let classes =
                std::env::temp_dir().join(format!("yog-jvm-tests-{}", std::process::id()));
            std::fs::create_dir_all(&classes).ok()?;
            let mixin = mixin_classpath();
            let cp = classpath(&classes, mixin.as_deref());
            let vm = start(&jdk, Path::new(&cp));
            Some(Shared {
                jdk,
                classes,
                mixin,
                vm,
            })
        })
        .as_ref()
}

impl Shared {
    /// Compiles `sources` into the shared classes (against what's there and the jars).
    pub fn compile(&self, sources: &[PathBuf]) -> bool {
        // One javac at a time into the one directory (the tests run in parallel).
        static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = COMPILING.locked();
        let cp = classpath(&self.classes, self.mixin.as_deref());
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let source_path = std::env::join_paths([
            root.join("java-api/src/main/java"),
            root.join("java-common/src/main/java"),
            root.join("../../Substrate-Data/ports/java/src/main/java"),
        ])
        .expect("Java source roots form a search path");
        Command::new(javac_path(&self.jdk))
            // Mixin's jar carries an annotation processor; nothing here is for it.
            .arg("-proc:none")
            .arg("-cp")
            .arg(cp)
            .arg("-sourcepath")
            .arg(source_path)
            .arg("-d")
            .arg(&self.classes)
            .args(sources)
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// Join the class output directory and optional jar path-list without assuming the path separator.
fn classpath(classes: &Path, jars: Option<&OsStr>) -> OsString {
    std::env::join_paths(
        std::iter::once(classes.to_path_buf())
            .chain(jars.into_iter().flat_map(std::env::split_paths)),
    )
    .expect("Java classes and jars form a classpath")
}

/// Mixin's, ASM's and MixinExtras' jars: `YOG_MIXIN_CP`, else the newest in Gradle's cache.
fn mixin_classpath() -> Option<OsString> {
    if let Some(cp) = std::env::var_os("YOG_MIXIN_CP") {
        return Some(cp);
    }
    let gradle_home = std::env::var_os("GRADLE_USER_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|home| PathBuf::from(home).join(".gradle"))
        })?;
    let cache = gradle_home.join("caches/modules-2/files-2.1");
    let newest = |group: &str, artifact: &str| -> Option<PathBuf> {
        let mut jars: Vec<PathBuf> = std::fs::read_dir(cache.join(group).join(artifact))
            .ok()?
            .flatten()
            .flat_map(|v| std::fs::read_dir(v.path()).into_iter().flatten().flatten())
            .flat_map(|h| std::fs::read_dir(h.path()).into_iter().flatten().flatten())
            .map(|f| f.path())
            .filter(|p| {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                name.starts_with(artifact)
                    && name.ends_with(".jar")
                    && !name.contains("sources")
                    && !name.contains("processor")
            })
            .collect();
        jars.sort();
        jars.pop()
    };
    let jars = [
        newest("org.spongepowered", "mixin")?,
        newest("org.ow2.asm", "asm")?,
        newest("org.ow2.asm", "asm-tree")?,
        newest("io.github.llamalad7", "mixinextras-common")?,
    ];
    std::env::join_paths(jars).ok()
}

#[test]
fn classpath_preserves_native_path_lists_with_spaces() {
    let classes = PathBuf::from("build classes");
    let first = PathBuf::from("first jar.jar");
    let second = PathBuf::from("second.jar");
    let jars = std::env::join_paths([&first, &second]).unwrap();
    assert_eq!(
        std::env::split_paths(&classpath(&classes, Some(&jars))).collect::<Vec<_>>(),
        [classes.clone(), first, second]
    );
    assert_eq!(
        std::env::split_paths(&classpath(&classes, None)).collect::<Vec<_>>(),
        [classes]
    );
}

#[test]
fn jdk_paths_use_the_native_executable_and_library_names() {
    let root = Path::new("test-jdk");
    let javac = javac_path(root);
    assert_eq!(javac.parent().unwrap(), root.join("bin"));
    assert_eq!(
        javac.extension().and_then(|ext| ext.to_str()),
        if cfg!(windows) { Some("exe") } else { None }
    );
    let lib = crate::testing::jvm::jvm_library(root);
    assert!(lib.starts_with(root));
    assert_eq!(lib.extension().unwrap(), std::env::consts::DLL_EXTENSION);
    assert_eq!(
        lib.file_name().unwrap().to_str().unwrap(),
        format!(
            "{}jvm{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        )
    );
}
