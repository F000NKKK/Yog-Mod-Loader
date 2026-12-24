//! `yog setup` and `yog doctor`: the build's dependencies checked, and
//! (setup) installed.

use std::io::Write as _;
use std::process::Command;

use yog_ids::platform::{self, Platform};

use crate::cli::pipeline::targets::{
    RUST_TOOLCHAIN, has_zigbuild, install_targets, installed_targets, rustup_command,
    rustup_line_of, zig_version,
};

pub(crate) fn setup() -> Result<(), String> {
    crate::cli::pipeline::targets::require_profile_toolchain()?;
    eprintln!("==> yog setup — checking build dependencies\n");

    let rust_ok = check_rust();
    let zig_build_ok = if rust_ok { check_zigbuild() } else { false };
    let _zig_ok = check_zig();
    if rust_ok && zig_build_ok {
        check_targets();
    }

    eprintln!();
    if rust_ok && zig_build_ok {
        eprintln!("==> all good — `yog build` should produce all 5 platforms.");
    } else if rust_ok {
        eprintln!(
            "==> Rust OK but cross-compilation incomplete. Fix the above, then re-run `yog setup`."
        );
    } else {
        eprintln!("==> Install Rust first, then re-run `yog setup`.");
    }
    Ok(())
}

/// Probe the exact compiler Cargo will use for generated mod projects.
/// No default-toolchain mutation and no implicit download during detection.
fn tool_version(tool: &str) -> Option<String> {
    rustup_line_of(&["run", RUST_TOOLCHAIN, tool, "--version"])
}

fn installer_selected(id: &str) -> bool {
    yog_home::Home::locate()
        .and_then(|home| home.active_profile())
        .is_ok_and(|profile| profile.pins(id).is_some())
}

pub(crate) fn check_rust() -> bool {
    eprint!("  [?] Rust {RUST_TOOLCHAIN} / cargo ... ");
    if let Some(ver) = tool_version("cargo") {
        eprintln!("OK  ({ver})");
        return true;
    }
    if installer_selected(yog_home::components::id::RUST_TOOLCHAIN) {
        eprintln!("NOT FOUND — repair the selected Rust toolchain in Yog Installer.");
        return false;
    }
    if rustup_line_of(&["--version"]).is_none() {
        eprintln!("NOT FOUND");
        eprintln!("       Install Rust via rustup:");
        eprintln!("         curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh");
        return false;
    }
    eprintln!("NOT INSTALLED");
    // Setup is explicitly requested; doctor uses only read-only probes.
    let Ok(mut rustup) = rustup_command() else {
        return false;
    };
    let installed = rustup
        .args([
            "toolchain",
            "install",
            RUST_TOOLCHAIN,
            "--profile",
            "minimal",
            "--no-self-update",
        ])
        .status()
        .is_ok_and(|status| status.success());
    installed && tool_version("cargo").is_some()
}

pub(crate) fn check_zigbuild() -> bool {
    eprint!("  [?] cargo-zigbuild ... ");
    if has_zigbuild() {
        eprintln!("OK");
        true
    } else {
        eprintln!("NOT FOUND");
        if installer_selected(yog_home::components::id::CARGO_ZIGBUILD) {
            eprintln!("       Repair the selected cargo-zigbuild version in Yog Installer.");
            return false;
        }
        eprint!("       Install cargo-zigbuild? [Y/n]: ");
        std::io::stdout().flush().ok();
        let mut input = String::new();
        std::io::stdin().read_line(&mut input).ok();
        let input = input.trim().to_lowercase();
        if input.is_empty() || input == "y" {
            eprintln!("       Running: cargo +{RUST_TOOLCHAIN} install cargo-zigbuild");
            let Ok(mut rustup) = rustup_command() else {
                return false;
            };
            let status = rustup
                .args([
                    "run",
                    RUST_TOOLCHAIN,
                    "cargo",
                    "install",
                    "--locked",
                    "cargo-zigbuild",
                ])
                .status();
            match status {
                Ok(s) if s.success() => {
                    eprintln!("       cargo-zigbuild installed.");
                    return true;
                }
                _ => eprintln!(
                    "       Installation failed. Install manually: cargo install cargo-zigbuild"
                ),
            }
        } else {
            eprintln!("       Skipped. Cross-compilation will only work for the host platform.");
        }
        false
    }
}

pub(crate) fn check_zig() -> bool {
    eprint!("  [?] zig ... ");
    if let Some(ver) = zig_version() {
        eprintln!("OK  ({ver})");
        true
    } else {
        eprintln!("NOT FOUND");
        if installer_selected(yog_home::components::id::ZIG) {
            eprintln!("       Repair the selected Zig version in Yog Installer.");
            return false;
        }
        // Try to install via package manager
        eprint!("       Install zig? [Y/n]: ");
        std::io::stdout().flush().ok();
        let mut input = String::new();
        std::io::stdin().read_line(&mut input).ok();
        let input = input.trim().to_lowercase();
        if (input.is_empty() || input == "y") && try_install_zig() {
            return true;
        }
        eprintln!("       Download zig from: https://ziglang.org/download/");
        eprintln!("       Extract, add to PATH, then re-run `yog setup`.");
        false
    }
}

pub(crate) fn try_install_zig() -> bool {
    // snap
    if Command::new("snap")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        eprintln!("       Running: snap install zig --classic --beta");
        if Command::new("snap")
            .args(["install", "zig", "--classic", "--beta"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            eprintln!("       zig installed via snap.");
            return true;
        }
    }
    // brew
    if Command::new("brew")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        eprintln!("       Running: brew install zig");
        if Command::new("brew")
            .args(["install", "zig"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            eprintln!("       zig installed via brew.");
            return true;
        }
    }
    eprintln!("       Could not auto-install zig (no snap or brew found).");
    false
}

pub(crate) fn check_targets() {
    eprintln!("  [?] rustup cross-compile targets ...");
    let installed = installed_targets();
    let needed: Vec<&str> = platform::ALL
        .iter()
        .map(|t| t.triple)
        .filter(|triple| !installed.iter().any(|s| s == triple))
        .collect();
    if needed.is_empty() {
        eprintln!("       all 5 targets installed.");
        return;
    }
    eprintln!(
        "       installing Rust {RUST_TOOLCHAIN}: {} ...",
        needed.join(", ")
    );
    let all: Vec<&Platform> = platform::ALL.iter().collect();
    install_targets(&all);
    let installed = installed_targets();
    let missing = needed
        .iter()
        .filter(|triple| !installed.iter().any(|s| s == *triple))
        .count();
    eprintln!("       {}", if missing == 0 { "done" } else { "FAILED" });
}

/// What `yog doctor` found — the same checks as `yog setup`, but read-only
/// and non-interactive, so IDEs (Yog-IDLE) can show it and install what's
/// missing themselves. `--json` is the machine-readable form; its keys are
/// a stable contract.
#[derive(serde::Serialize)]
pub(crate) struct DoctorReport {
    pub(super) cli_version: &'static str,
    pub(super) rust_toolchain: &'static str,
    pub(super) cargo: Option<String>,
    pub(super) rustc: Option<String>,
    pub(super) rustup: Option<String>,
    pub(super) cargo_zigbuild: bool,
    pub(super) zig: Option<String>,
    /// `(tag, triple, installed)` for every platform a `.yog` bundles.
    pub(super) targets: Vec<(&'static str, &'static str, bool)>,
}

pub(crate) fn doctor() -> DoctorReport {
    let installed = installed_targets();
    DoctorReport {
        cli_version: env!("CARGO_PKG_VERSION"),
        rust_toolchain: RUST_TOOLCHAIN,
        cargo: tool_version("cargo"),
        rustc: tool_version("rustc"),
        rustup: rustup_line_of(&["--version"]),
        cargo_zigbuild: has_zigbuild(),
        zig: zig_version(),
        targets: platform::ALL
            .iter()
            .map(|t| (t.tag, t.triple, installed.iter().any(|s| s == t.triple)))
            .collect(),
    }
}

impl DoctorReport {
    fn print(&self) {
        let show = |name: &str, v: &Option<String>| match v {
            Some(v) => println!("  [ok] {name:<16} {v}"),
            None => println!("  [--] {name:<16} not found"),
        };
        println!(
            "yog {} (mods build with Rust {})",
            self.cli_version, self.rust_toolchain
        );
        show("rustc", &self.rustc);
        show("cargo", &self.cargo);
        show("rustup", &self.rustup);
        println!(
            "  [{}] {:<16} {}",
            if self.cargo_zigbuild { "ok" } else { "--" },
            "cargo-zigbuild",
            if self.cargo_zigbuild {
                "installed"
            } else {
                "not found"
            }
        );
        show("zig", &self.zig);
        for (tag, triple, installed) in &self.targets {
            println!(
                "  [{}] {tag:<16} {triple}",
                if *installed { "ok" } else { "--" }
            );
        }
        println!("Run `yog setup` to install what's missing.");
    }
}

/// `yog doctor [--json]`: the report, for people or (`json`) for tools.
pub(crate) fn doctor_cmd(json: bool) -> Result<(), String> {
    let report = doctor();
    if json {
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|e| e.to_string())?
        );
    } else {
        report.print();
    }
    Ok(())
}
