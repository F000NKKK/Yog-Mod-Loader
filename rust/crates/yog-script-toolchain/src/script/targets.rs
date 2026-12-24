//! Project defaults and exact overrides for authored Yog Script sources.

use std::{collections::BTreeMap, path::Path};

use yog_formats::manifest::{ScriptSection, ScriptTarget};
use yog_ids::Format;

use crate::project::manifest::YogToml;
use yog_script_analyzer::script::jvm::{authored_sources, generated_sources};
use yog_script_build::native::NativeSource;

/// Exact authored-source routing. Generated `.ys` bindings remain JVM sources.
pub(crate) struct TargetPlan {
    targets: BTreeMap<String, ScriptTarget>,
    sources: Vec<(String, String)>,
}

impl TargetPlan {
    pub(crate) fn read(root: &Path, meta: &YogToml) -> Result<Self, String> {
        Self::resolve(meta.script.as_ref(), authored_sources(root)?)
    }

    fn resolve(
        settings: Option<&ScriptSection>,
        sources: Vec<(String, String)>,
    ) -> Result<Self, String> {
        let default = settings.map_or(ScriptTarget::Jvm, |settings| settings.target);
        let mut resolved: BTreeMap<_, _> = sources
            .iter()
            .map(|(name, _)| (name.clone(), default))
            .collect();
        for (name, target) in settings.into_iter().flat_map(|settings| &settings.files.0) {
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
        Ok(Self {
            targets: resolved,
            sources,
        })
    }

    pub(crate) fn rust_sources(&self) -> impl Iterator<Item = NativeSource<'_>> {
        self.sources
            .iter()
            .filter(|(name, _)| self.is_rust(name))
            .map(|(name, text)| NativeSource { name, text })
    }

    fn is_rust(&self, name: &str) -> bool {
        self.targets.get(name) == Some(&ScriptTarget::Rust)
    }

    pub(crate) fn jvm_sources(&self, root: &Path) -> Result<Vec<(String, String)>, String> {
        let mut sources: Vec<_> = self
            .sources
            .iter()
            .filter(|(name, _)| !self.is_rust(name))
            .cloned()
            .collect();
        sources.extend(generated_sources(root)?);
        Ok(sources)
    }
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

    fn two_files() -> Vec<(String, String)> {
        ["src/Ui.ys", "src/cost/Quote.ys"]
            .into_iter()
            .map(|name| (name.to_owned(), String::new()))
            .collect()
    }

    #[test]
    fn exact_file_target_overrides_project_default() {
        let config = config("[script]\ntarget = 'rust'\n[script.files]\n'src/Ui.ys' = 'jvm'\n");
        assert!(
            TargetPlan::resolve(Some(&config), two_files())
                .unwrap()
                .rust_sources()
                .map(|source| source.name)
                .eq(["src/cost/Quote.ys"])
        );
        assert!(
            TargetPlan::resolve(Some(&config), two_files().into_iter().take(1).collect())
                .unwrap()
                .rust_sources()
                .map(|source| source.name)
                .next()
                .is_none()
        );
    }

    #[test]
    fn native_target_does_not_change_other_files() {
        let config = config("[script.files]\n'src/cost/Quote.ys' = 'rust'\n");
        assert_eq!(config.target, ScriptTarget::Jvm);
        assert!(
            TargetPlan::resolve(Some(&config), two_files())
                .unwrap()
                .rust_sources()
                .map(|source| source.name)
                .eq(["src/cost/Quote.ys"])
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
            let error = TargetPlan::resolve(Some(&config), two_files())
                .err()
                .expect("invalid override");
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
