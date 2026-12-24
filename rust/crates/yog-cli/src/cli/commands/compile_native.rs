//! Compile an already generated native unit; never invoke the generator.
use crate::cli::pipeline::targets::RUST_TOOLCHAIN;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) const WORDS: &[&str] = &["compile-native"];
const USAGE: &str =
    "usage: yog compile native <file.g.rs> --out <libname.rlib> --crate-name <name>";

struct Compilation<'a> {
    input: &'a Path,
    output: &'a Path,
    name: &'a str,
}

impl<'a> Compilation<'a> {
    fn parse(args: &'a [String]) -> Result<Self, String> {
        let [input, out_flag, output, name_flag, name] = args else {
            return Err(USAGE.into());
        };
        let input = Path::new(input);
        let output = Path::new(output);
        if out_flag != "--out"
            || name_flag != "--crate-name"
            || !input
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".g.rs"))
            || output.file_name().and_then(|n| n.to_str()) != Some(&format!("lib{name}.rlib"))
            || !name
                .bytes()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return Err(USAGE.into());
        }
        Ok(Self {
            input,
            output,
            name,
        })
    }

    fn compile(&self) -> Result<(), String> {
        let mut rustc = rustc();
        let version = rustc
            .arg("--version")
            .output()
            .map_err(|e| format!("rustc: {e}"))?;
        let text = String::from_utf8_lossy(&version.stdout);
        if !version.status.success() || text.split_whitespace().nth(1) != Some(RUST_TOOLCHAIN) {
            return Err(format!(
                "native compilation requires Rust {RUST_TOOLCHAIN}; found {text}"
            ));
        }
        let stage = Stage::new(self.output)?;
        let input = self
            .input
            .canonicalize()
            .map_err(|e| format!("{}: {e}", self.input.display()))?;
        let status = self
            .command(&input, &stage.artifact)
            .status()
            .map_err(|e| format!("rustc: {e}"))?;
        if !status.success() {
            return Err(format!("native compilation failed: {status}"));
        }
        fs::rename(&stage.artifact, self.output)
            .map_err(|e| format!("{}: {e}", self.output.display()))
    }

    fn command(&self, input: &Path, artifact: &Path) -> Command {
        let mut command = rustc();
        command
            .args([
                "--edition=2024",
                "--crate-type=rlib",
                "--crate-name",
                self.name,
                "-O",
            ])
            .arg("-o")
            .arg(artifact)
            .arg(input);
        command
    }
}

fn rustc() -> Command {
    let mut command = Command::new("rustc");
    command.env("RUSTUP_TOOLCHAIN", RUST_TOOLCHAIN);
    command
}

// Exclusive sibling directory keeps the old artifact untouched on any
// compiler failure. Only the completed rlib is renamed into place.
struct Stage {
    directory: PathBuf,
    artifact: PathBuf,
}

impl Stage {
    fn new(output: &Path) -> Result<Self, String> {
        let parent = output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let directory = parent.join(format!(".yog-native-{}", std::process::id()));
        fs::create_dir(&directory).map_err(|e| format!("{}: {e}", directory.display()))?;
        let artifact = directory.join("compiled.rlib");
        Ok(Self {
            directory,
            artifact,
        })
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

pub(super) fn run(rest: &[String]) -> Result<(), String> {
    Compilation::parse(rest)?.compile()
}
