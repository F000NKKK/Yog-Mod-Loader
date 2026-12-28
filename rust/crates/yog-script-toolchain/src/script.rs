//! Yog Script build commands. Editor analysis and project snapshots belong to
//! `yog-script-analyzer`, shared by the standalone language server and this CLI.

mod artifacts;
pub(crate) mod dependency_exports;
pub mod jvm;
pub(crate) mod native;
mod native_map;
mod native_services;
pub(crate) mod targets;

use crate::diagnostics;
use crate::project::manifest::SOURCES_DIR as SOURCES;
use std::path::Path;
use yog_ids::Format;
use yog_script_analyzer::script::ScriptProject;
pub(crate) use yog_script_analyzer::script::{
    ScriptLocation, check_text, complete, highlight_text, mod_root,
};

/// Checks every script of the mod at `root` (a `.yns` on each game version
/// it targets), its content files' (kind, id) `content`; an error when one
/// has errors.
pub fn check(root: &Path, content: &[(String, String)]) -> Result<(), String> {
    check_sources(root, content, None)
}

pub(crate) fn check_project(
    root: &Path,
    content: &[(String, String)],
    targets: &targets::TargetPlan,
) -> Result<(), String> {
    check_sources(root, content, Some(targets))
}

fn check_sources(
    root: &Path,
    content: &[(String, String)],
    targets: Option<&targets::TargetPlan>,
) -> Result<(), String> {
    let scripts = match targets {
        Some(plan) => plan.jvm_sources(root)?,
        None => yog_script_analyzer::script::jvm::sources(root)?,
    };
    let project = ScriptProject::from_sources(root, &scripts);
    let generated = format!("{}/", yog_ids::project::GENERATED);
    let mut files: Vec<_> = scripts
        .into_iter()
        .filter(|(name, _)| {
            !name.starts_with(&generated) || name.ends_with(crate::ui::yui::SCRIPT_EXT)
        })
        .collect();
    for file in crate::files::of(&root.join(SOURCES), Format::Nanites) {
        let text = std::fs::read_to_string(&file)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        files.push((crate::shown_path(root, &file), text));
    }
    let mut errors = 0;
    for (name, text) in files {
        let problems = project.check(&name, &text, Some(content));
        errors += problems.iter().filter(|d| d.is_error()).count();
        diagnostics::report_all(&problems);
        for d in &problems {
            match d.is_error() {
                true => yog_logging::error!("{d}"),
                false => yog_logging::warn!("{d}"),
            }
        }
    }
    match errors {
        0 => Ok(()),
        n => Err(format!("{n} error(s) in the mod's Yog Script")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mods_scripts_are_checked() {
        let root = std::env::temp_dir().join(format!("yog-script-check-{}", std::process::id()));
        let src = root.join(SOURCES).join("power");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("Ok.ys"), "i32 Area(i32 w, i32 h) => w * h;\n").unwrap();
        assert_eq!(check(&root, &[]), Ok(()));
        // One source reaches another's types.
        std::fs::write(src.join("Size.ys"), "public record Size(i32 W, i32 H);\n").unwrap();
        std::fs::write(src.join("Use.ys"), "i32 W(Size s) => s.W;\n").unwrap();
        assert_eq!(check(&root, &[]), Ok(()));
        std::fs::write(src.join("Bad.ys"), "void F() {\n    break;\n}\n").unwrap();
        assert!(check(&root, &[]).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
