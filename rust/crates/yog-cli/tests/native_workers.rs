//! Exercise the actual independent executables and link their result from Rust.
mod support;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "yog-native-workers-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn run(&self, executable: &str, args: &[&str]) -> Output {
        Command::new(executable)
            .current_dir(&self.0)
            .env_remove("YOG_PRODUCT_ID")
            .args(args)
            .output()
            .unwrap()
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn success(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

const DRIVER: &str = r#"
use cell::YsCellState;
fn main() {
    let before = YsCellState::new(1,2,3,4,5,6,7,8);
    let after = before.ys_WithCode(10);
    assert_eq!(before.ys_Code(), 1);
    assert_eq!(after.ys_Code(), 10);
    assert_eq!(after.ys_Power(), 2);
}
"#;

fn link_and_run(work: &Workspace, artifact: &Path) {
    fs::write(work.path("client.rs"), DRIVER).unwrap();
    let exe = work.path(&format!("client{}", std::env::consts::EXE_SUFFIX));
    success(
        Command::new("rustc")
            .env("RUSTUP_TOOLCHAIN", env!("CARGO_PKG_RUST_VERSION"))
            .args(["--edition=2024", "--extern"])
            .arg(format!("cell={}", artifact.display()))
            .arg(work.path("client.rs"))
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap(),
    );
    assert!(Command::new(exe).status().unwrap().success());
}

#[test]
fn separate_workers_generate_compile_and_link_without_regeneration() {
    let work = Workspace::new();
    let generator = support::worker("yog-script-generator");
    let compiler = support::worker("yog-script-compiler");
    fs::write(
        work.path("CellState.ys"),
        include_str!("fixtures/CellState.ys"),
    )
    .unwrap();
    let generated = success(work.run(generator, &["script", "CellState.ys"]));
    assert!(String::from_utf8_lossy(&generated).contains("pub struct YsCellState"));
    fs::write(work.path("CellState.g.rs"), &generated).unwrap();
    // Compilation consumes only the generated unit, not the authored source.
    fs::remove_file(work.path("CellState.ys")).unwrap();
    let args = [
        "native",
        "CellState.g.rs",
        "--out",
        "libcell.rlib",
        "--crate-name",
        "cell",
    ];
    success(work.run(compiler, &args));
    let artifact = work.path("libcell.rlib");
    link_and_run(&work, &artifact);
    let old = fs::read(&artifact).unwrap();
    fs::write(work.path("CellState.g.rs"), "this is not Rust").unwrap();
    let failure = work.run(compiler, &args);
    assert!(!failure.status.success());
    assert_eq!(fs::read(&artifact).unwrap(), old);
    let failed_generation = work.run(generator, &["script", "CellState.ys"]);
    assert!(!failed_generation.status.success());
    assert!(failed_generation.stdout.is_empty());
    fs::write(work.path("CellState.g.rs"), &generated).unwrap();
    success(work.run(compiler, &args));
    link_and_run(&work, &artifact);
    assert!(!work.0.read_dir().unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".yog-native-")
    }));
}

#[test]
fn clean_preserves_the_project_lease_and_refuses_concurrent_builds() {
    let work = Workspace::new();
    fs::write(
        work.path("yog.toml"),
        "[mod]\nid = \"clean-probe\"\nname = \"Clean probe\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::create_dir(work.path("obj")).unwrap();
    fs::create_dir(work.path("bin")).unwrap();
    fs::create_dir(work.path("obj/target")).unwrap();
    fs::write(work.path("obj/generated.rs"), "generated").unwrap();
    fs::write(work.path("src.ys"), "source").unwrap();
    let lease = fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(work.path("obj/worker.lock"))
        .unwrap();
    lease.try_lock().unwrap();
    let compiler = support::worker("yog-script-compiler");
    assert!(!work.run(compiler, &["clean"]).status.success());
    assert!(work.path("obj/generated.rs").is_file());
    drop(lease);
    success(work.run(compiler, &["clean"]));
    assert!(work.path("obj/worker.lock").is_file());
    assert!(!work.path("obj/generated.rs").exists());
    assert!(!work.path("bin").exists());
    assert!(!work.path("obj/target").exists());
    assert_eq!(fs::read_to_string(work.path("src.ys")).unwrap(), "source");
    success(work.run(compiler, &["clean"]));
}
