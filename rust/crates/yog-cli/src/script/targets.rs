//! Project defaults and exact overrides for authored Yog Script sources.

use std::{collections::BTreeMap, path::Path};

use yog_formats::manifest::{ScriptSection, ScriptTarget};
use yog_ids::Format;

use crate::project::manifest::{SOURCES_DIR, YogToml};

/// Validate targets before invoking the compiler or generating build output.
pub fn validate_targets(root: &Path, meta: &YogToml) -> Result<(), String> {
    let Some(settings) = &meta.script else {
        return Ok(());
    };
    let files = crate::files::of(&root.join(SOURCES_DIR), Format::Script);
    validate(
        settings,
        files.iter().map(|file| crate::shown_path(root, file)),
    )
}

fn validate(settings: &ScriptSection, names: impl Iterator<Item = String>) -> Result<(), String> {
    let mut resolved: BTreeMap<_, _> = names.map(|name| (name, settings.target)).collect();
    for (name, target) in &settings.files.0 {
        if !is_source_path(name) {
            return Err(format!(
                "script.files: {name:?} must be a project-relative src/**/*.ys path using '/'"
            ));
        }
        let Some(current) = resolved.get_mut(name) else {
            return Err(format!(
                "script.files: {name:?} is not an authored Yog Script file"
            ));
        };
        *current = *target;
    }
    if let Some((name, _)) = resolved
        .iter()
        .find(|(_, target)| **target == ScriptTarget::Rust)
    {
        return Err(format!(
            "{name}: the Yog Script Rust target is not implemented yet; select jvm to build this file"
        ));
    }
    Ok(())
}

fn is_source_path(path: &str) -> bool {
    path.starts_with("src/")
        && Format::of_path(Path::new(path)) == Some(Format::Script)
        && !path.contains(['\\', ':'])
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::manifest::parse_yog_toml;

    fn config(section: &str) -> ScriptSection {
        parse_yog_toml(&format!("[mod]\nid = 'demo'\n{section}"))
            .unwrap()
            .script
            .unwrap()
    }

    fn two_files() -> impl Iterator<Item = String> {
        ["src/Ui.ys", "src/cost/Quote.ys"]
            .into_iter()
            .map(str::to_owned)
    }

    #[test]
    fn exact_file_target_overrides_project_default() {
        let config = config("[script]\ntarget = 'rust'\n[script.files]\n'src/Ui.ys' = 'jvm'\n");
        assert!(
            validate(&config, two_files())
                .unwrap_err()
                .starts_with("src/cost/Quote.ys:")
        );
        assert!(validate(&config, two_files().take(1)).is_ok());
    }

    #[test]
    fn native_target_requires_a_backend_even_when_other_files_build_for_java() {
        let config = config("[script.files]\n'src/cost/Quote.ys' = 'rust'\n");
        assert_eq!(config.target, ScriptTarget::Jvm);
        assert!(
            validate(&config, two_files())
                .unwrap_err()
                .contains("Rust target is not implemented")
        );
    }

    #[test]
    fn overrides_must_name_an_existing_authored_script_not_nanites_or_generated_code() {
        for name in [
            "src/missing.ys",
            "src/Patch.yns",
            "src/./Ui.ys",
            "src/../Ui.ys",
            "src//Ui.ys",
            "src\\Ui.ys",
            "/src/Ui.ys",
            "obj/generated/content.ys",
        ] {
            let config = config(&format!("[script.files]\n'{name}' = 'jvm'\n"));
            let error = validate(&config, two_files()).unwrap_err();
            assert!(error.starts_with("script.files:"), "{name}: {error}");
        }
    }

    #[test]
    fn unknown_targets_are_manifest_errors_and_old_manifests_are_unchanged() {
        assert!(
            parse_yog_toml("[mod]\nid = 'demo'\n")
                .unwrap()
                .script
                .is_none()
        );
        assert!(parse_yog_toml("[mod]\nid = 'demo'\n[script]\ntarget = 'wasm'\n").is_err());
    }
}
