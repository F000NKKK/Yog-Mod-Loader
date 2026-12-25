//! The platforms a mod is built for, the toolchain that builds it, and cargo
//! run for each.

use std::path::{Path, PathBuf};
use std::process::Command;

use yog_codegen::{Header, Regenerate};
use yog_ids::platform::{self, Platform};

use crate::project::toml::Toml;

pub(crate) enum Builder {
    Zig {
        program: Option<PathBuf>,
        linker: Option<PathBuf>,
    },
    Cargo,
}

impl Builder {
    pub(crate) fn detect() -> Result<Self, String> {
        let home = yog_home::Home::locate()?;
        let profile = home.active_profile()?;
        let components = profile.restrict(home.components()?);
        Self::resolve(&profile, &components, has_path_zigbuild)
    }

    fn resolve(
        profile: &yog_home::profile::Profile,
        components: &yog_home::components::Components,
        path_available: impl FnOnce() -> bool,
    ) -> Result<Self, String> {
        let program = zigbuild_program(profile, components)?;
        if program.is_none() && !path_available() {
            return Ok(Self::Cargo);
        }
        let linker = zig_program(profile, components)?;
        Ok(Self::Zig { program, linker })
    }

    pub(crate) fn subcmd(&self) -> &'static str {
        match self {
            Builder::Zig { .. } => "zigbuild",
            Builder::Cargo => "build",
        }
    }

    fn command(&self) -> Result<Command, String> {
        let mut cmd = match self {
            Self::Zig {
                program: Some(program),
                ..
            } => {
                let cargo = cargo_command()?;
                let mut cmd = Command::new(program);
                cmd.env("CARGO", cargo.get_program());
                for (key, value) in cargo.get_envs() {
                    if let Some(value) = value {
                        cmd.env(key, value);
                    }
                }
                cmd
            }
            _ => cargo_command()?,
        };
        cmd.env("RUSTUP_TOOLCHAIN", RUST_TOOLCHAIN)
            .arg(self.subcmd());
        if let Self::Zig {
            linker: Some(linker),
            ..
        } = self
        {
            // cargo-zigbuild 0.25.1 otherwise searches Python and PATH, which
            // can pick a different Zig from the Installer's selected version.
            cmd.env("CARGO_ZIGBUILD_ZIG_COMMAND", linker)
                .env("CARGO_ZIGBUILD_ZIG_PATH", linker)
                .env_remove("CARGO_ZIGBUILD_ZIG_COMMAND_ARGS");
        }
        Ok(cmd)
    }

    pub(crate) fn build(
        &self,
        build_dir: &Path,
        triple: &str,
        root: &Path,
        symbols: super::symbols::Symbols,
    ) -> Result<(), ()> {
        let mut cmd = self.command().map_err(|error| eprintln!("{error}"))?;
        cmd.current_dir(build_dir)
            .env("CARGO_TARGET_DIR", root.join(yog_ids::project::TARGET))
            .args(["--release", "--target", triple]);
        cmd.envs(symbols.profile().iter().copied());
        if symbols == super::symbols::Symbols::Kept
            && let Some(feature) = crate::script::native::debug_feature(build_dir)
        {
            cmd.args(["--features", &feature]);
        }
        match super::cargo_out::run(&mut cmd, build_dir, root) {
            Ok(true) => Ok(()),
            _ => Err(()),
        }
    }
}

/// `YOG_TARGETS` — comma-separated platform tags or triples
/// (e.g. `linux-x86_64`) to restrict `yog build` to. Unset or empty means
/// every installed target. A dev loop only needs the host platform; release
/// builds should leave it unset so the `.yog` stays multi-platform.
pub(crate) fn selected_targets() -> Option<Vec<String>> {
    let raw = std::env::var(yog_ids::env::TARGETS).ok()?;
    let list: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    (!list.is_empty()).then_some(list)
}

/// The Rust toolchain mods are built with: the `rust-version` the yog-*
/// crates themselves declare, so a mod always compiles with the same
/// compiler as the API it links against.
pub(crate) const RUST_TOOLCHAIN: &str = env!("CARGO_PKG_RUST_VERSION");

/// The native ABI compiler is fixed by this CLI, not an arbitrary PATH
/// toolchain. A product can select many versions, including this one.
pub(crate) fn require_profile_toolchain() -> Result<(), String> {
    rust_bin()?;
    Ok(())
}

fn selected_rust_bin(
    profile: &yog_home::profile::Profile,
    components: &yog_home::components::Components,
) -> Result<Option<PathBuf>, String> {
    let id = yog_home::components::id::RUST_TOOLCHAIN;
    profile.require_version(id, RUST_TOOLCHAIN)?;
    let selected = components
        .installed
        .iter()
        .find(|c| c.id == id && c.version == RUST_TOOLCHAIN);
    let Some(selected) = selected else {
        return if profile.pins(id).is_some() {
            Err(format!(
                "selected Rust {RUST_TOOLCHAIN} is missing; repair its installation"
            ))
        } else {
            Ok(None)
        };
    };
    let bin = &selected.path;
    if !bin.is_absolute()
        || !["cargo", "rustc", "rustup"].iter().all(|tool| {
            bin.join(format!("{tool}{}", std::env::consts::EXE_SUFFIX))
                .is_file()
        })
    {
        return Err(format!(
            "selected Rust {RUST_TOOLCHAIN} tools are missing at {}; repair its installation",
            bin.display()
        ));
    }
    Ok(Some(bin.clone()))
}

fn rust_bin() -> Result<Option<PathBuf>, String> {
    let home = yog_home::Home::locate()?;
    let profile = home.active_profile()?;
    let components = profile.restrict(home.components()?);
    selected_rust_bin(&profile, &components)
}

pub(crate) fn rust_command(tool: &str) -> Result<Command, String> {
    let bin = rust_bin()?;
    let mut command = if let Some(bin) = bin {
        let mut command = Command::new(bin.join(format!("{tool}{}", std::env::consts::EXE_SUFFIX)));
        // Child Cargo/rustc and the linker must inherit the same pinned proxy directory.
        let mut paths = vec![bin];
        if let Some(inherited) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&inherited));
        }
        command.env(
            "PATH",
            std::env::join_paths(paths).map_err(|e| e.to_string())?,
        );
        command
    } else {
        Command::new(tool)
    };
    command.env("RUSTUP_TOOLCHAIN", RUST_TOOLCHAIN);
    Ok(command)
}

pub(crate) fn rustup_command() -> Result<Command, String> {
    rust_command("rustup")
}

pub(crate) fn rustup_line_of(args: &[&str]) -> Option<String> {
    let out = rustup_command().ok()?.args(args).output().ok()?;
    out.status.success().then(|| {
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_owned()
    })
}

/// Resolve an installed tool by the receipt, never by a global Cargo
/// subcommand when the product has selected an exact version.
fn receipt_program(
    profile: &yog_home::profile::Profile,
    components: &yog_home::components::Components,
    id: &str,
    name: &str,
    bin_dir: bool,
    version_argument: &str,
    prefix: &str,
) -> Result<Option<PathBuf>, String> {
    let pinned = profile.pins(id).is_some();
    if profile.has_pins() && !pinned {
        return Ok(None);
    }
    let Some(selected) = components.newest(id) else {
        return if pinned {
            Err(format!(
                "selected {name} version is missing; repair its installation"
            ))
        } else {
            Ok(None)
        };
    };
    let path = if selected.path.is_file() {
        selected.path.clone()
    } else {
        let root = if bin_dir {
            selected.path.join("bin")
        } else {
            selected.path.clone()
        };
        root.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    };
    let expected = format!("{prefix}{}", selected.version);
    if !path.is_absolute() || !path.is_file() {
        return Err(format!(
            "selected {name} {} is missing at {}; repair its installation",
            selected.version,
            path.display()
        ));
    }
    let actual = Command::new(&path)
        .arg(version_argument)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned());
    if actual.as_deref() != Some(expected.as_str()) {
        return Err(format!(
            "selected {name} {} at {} reports {}; repair its installation",
            selected.version,
            path.display(),
            actual.as_deref().unwrap_or("no version")
        ));
    }
    Ok(Some(path))
}

fn zigbuild_program(
    profile: &yog_home::profile::Profile,
    components: &yog_home::components::Components,
) -> Result<Option<PathBuf>, String> {
    receipt_program(
        profile,
        components,
        yog_home::components::id::CARGO_ZIGBUILD,
        "cargo-zigbuild",
        true,
        "--version",
        "cargo-zigbuild ",
    )
}

fn zig_program(
    profile: &yog_home::profile::Profile,
    components: &yog_home::components::Components,
) -> Result<Option<PathBuf>, String> {
    receipt_program(
        profile,
        components,
        yog_home::components::id::ZIG,
        "zig",
        false,
        "version",
        "",
    )
}

pub(crate) fn cargo_command() -> Result<Command, String> {
    rust_command("cargo")
}

/// `obj/rust-toolchain.toml` — pins the toolchain and lists every
/// target so rustup fetches them on its own. Generated, never hand-written.
pub(crate) fn generate_rust_toolchain() -> String {
    let targets: Vec<String> = platform::ALL
        .iter()
        .map(|t| format!("    \"{}\",\n", t.triple))
        .collect();
    format!(
        "{}[toolchain]\n\
         channel = \"{RUST_TOOLCHAIN}\"\n\
         profile = \"minimal\"\n\
         targets = [\n{}]\n",
        Header {
            tool: "`yog build`",
            source: "yog.toml",
            regenerate: Regenerate::EveryBuild,
        }
        .comment::<Toml>(),
        targets.concat()
    )
}

/// Installs the mod toolchain plus `targets` that aren't there, so a build
/// never silently drops a platform for lack of setup. Nothing is updated
/// (`rustup toolchain install` would update a channel like `1.99` to its
/// newest patch, every build); and one `yog` installs at a time — builds
/// running side by side would break each other's downloads.
pub(crate) fn install_targets(targets: &[&Platform]) {
    if targets.is_empty() {
        return;
    }
    let lock = std::env::temp_dir().join("yog-rustup.lock");
    let _lock = std::fs::File::create(&lock)
        .ok()
        .filter(|f| f.lock().is_ok());
    let rustup = |args: &[&str]| {
        let Ok(mut command) = rustup_command() else {
            return false;
        };
        command
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    let ok = match toolchain_sysroot() {
        // The toolchain is there: add the targets it lacks (their files, not
        // just rustup's word: an interrupted install leaves them listed).
        Some(sysroot) => {
            let missing: Vec<&str> = targets
                .iter()
                .map(|t| t.triple)
                .filter(|t| !has_std(&sysroot, t))
                .collect();
            missing.is_empty() || {
                // Listed but broken: rustup only re-adds what it doesn't list.
                rustup(
                    &[
                        &["target", "remove", "--toolchain", RUST_TOOLCHAIN][..],
                        &missing,
                    ]
                    .concat(),
                );
                rustup(
                    &[
                        &["target", "add", "--toolchain", RUST_TOOLCHAIN][..],
                        &missing,
                    ]
                    .concat(),
                )
            }
        }
        None => {
            let list: Vec<&str> = targets.iter().map(|t| t.triple).collect();
            rustup(&[
                "toolchain",
                "install",
                RUST_TOOLCHAIN,
                "--profile",
                "minimal",
                "--no-self-update",
                "--target",
                &list.join(","),
            ])
        }
    };
    if !ok {
        eprintln!("    warning: could not install Rust {RUST_TOOLCHAIN} targets via rustup");
    }
}

/// The mod toolchain's sysroot, if it's installed.
pub(crate) fn toolchain_sysroot() -> Option<PathBuf> {
    let out = rustup_command()
        .ok()?
        .args(["run", RUST_TOOLCHAIN, "rustc", "--print", "sysroot"])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
}

/// Whether `sysroot` has the standard library for `triple`.
pub(crate) fn has_std(sysroot: &Path, triple: &str) -> bool {
    std::fs::read_dir(sysroot.join("lib/rustlib").join(triple).join("lib")).is_ok_and(|d| {
        d.flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("libstd-"))
    })
}

pub(crate) fn installed_targets() -> Vec<String> {
    let Ok(mut command) = rustup_command() else {
        return Vec::new();
    };
    command
        .args([
            "target",
            "list",
            "--installed",
            "--toolchain",
            RUST_TOOLCHAIN,
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn lib_filename(name: &str, os: &str) -> String {
    // Must match the `[lib] name` pinned in the generated wrapper Cargo.toml
    // (see yog_ids::mod_lib_name) — that's what cargo actually names the artifact.
    let stem = yog_ids::mod_lib_name(name);
    match os {
        "windows" => format!("{stem}.dll"),
        "macos" => format!("lib{stem}.dylib"),
        _ => format!("lib{stem}.so"),
    }
}

/// Whether `cargo zigbuild` is installed.
pub(crate) fn has_zigbuild() -> bool {
    let selected = (|| {
        let home = yog_home::Home::locate()?;
        let profile = home.active_profile()?;
        let components = profile.restrict(home.components()?);
        zigbuild_program(&profile, &components)
    })();
    match selected {
        Ok(Some(_)) => true,
        Ok(None) => has_path_zigbuild(),
        Err(_) => false,
    }
}

/// The same Zig selected for builds is reported by setup and doctor.
pub(crate) fn zig_version() -> Option<String> {
    let home = yog_home::Home::locate().ok()?;
    let profile = home.active_profile().ok()?;
    let components = profile.restrict(home.components().ok()?);
    match zig_program(&profile, &components) {
        Ok(Some(_)) => components
            .newest(yog_home::components::id::ZIG)
            .map(|c| c.version.clone()),
        Ok(None) => first_line_of("zig", &["version"]),
        Err(_) => None,
    }
}

fn has_path_zigbuild() -> bool {
    let Ok(mut command) = rustup_command() else {
        return false;
    };
    command
        .args(["run", RUST_TOOLCHAIN, "cargo", "zigbuild", "--help"])
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The first line `program args` prints, if it runs and succeeds.
pub(crate) fn first_line_of(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Some(text.lines().next().unwrap_or("").trim().to_string())
}

#[cfg(test)]
#[path = "targets_tests.rs"]
mod profile_tests;
