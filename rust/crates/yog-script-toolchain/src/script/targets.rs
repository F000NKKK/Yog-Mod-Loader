//! Project defaults and exact overrides for authored Yog Script sources.

use std::{collections::BTreeMap, path::Path};

use yog_formats::manifest::{ScriptSection, ScriptTarget};
use yog_ids::is_authored_script_path;

use crate::project::manifest::YogToml;
use yog_script_analyze::{
    Env,
    ast::{DeclKind, Modifier},
};
use yog_script_analyzer::script::jvm::{authored_sources, generated_sources};
use yog_script_build::native::{JvmImports, NativeSource, ProjectImports};

/// Exact authored-source routing. Generated `.ys` bindings remain JVM sources.
pub(crate) struct TargetPlan {
    targets: BTreeMap<String, ScriptTarget>,
    sources: Vec<(String, String)>,
    pub(crate) imports: ProjectImports,
    pub(crate) script_entrypoint: bool,
}

impl TargetPlan {
    pub(crate) fn read(root: &Path, meta: &YogToml) -> Result<Self, String> {
        let sources = authored_sources(root)?;
        let script_entrypoint = Self::select_entrypoint(root, meta.script.as_ref(), &sources)?;
        let mut plan = Self::resolve(meta.script.as_ref(), sources, script_entrypoint)?;
        plan.imports = ProjectImports::read(
            root,
            meta.script
                .as_ref()
                .map_or(&[], |script| script.imports.as_slice()),
        )?;
        if !plan.imports.is_empty()
            && plan.rust_sources().next().is_none()
            && plan.imports.jvm_imports()?.sources.is_empty()
        {
            return Err("script.imports contains no JVM-supported value contract".into());
        }
        Ok(plan)
    }

    fn resolve(
        settings: Option<&ScriptSection>,
        sources: Vec<(String, String)>,
        script_entrypoint: bool,
    ) -> Result<Self, String> {
        let default = settings.map_or(ScriptTarget::Jvm, |settings| settings.target);
        let mut resolved: BTreeMap<_, _> = sources
            .iter()
            .map(|(name, _)| (name.clone(), default))
            .collect();
        for (name, target) in settings.into_iter().flat_map(|settings| &settings.files.0) {
            if !is_authored_script_path(name) {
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
        if script_entrypoint {
            resolved.insert(yog_ids::project::SCRIPT_ROOT.to_owned(), ScriptTarget::Rust);
        }
        for (name, text) in &sources {
            if resolved.get(name) == Some(&ScriptTarget::Shared) {
                validate_shared_model(name, text)?;
            }
        }
        Ok(Self {
            targets: resolved,
            sources,
            imports: ProjectImports::default(),
            script_entrypoint,
        })
    }

    fn select_entrypoint(
        root: &Path,
        settings: Option<&ScriptSection>,
        sources: &[(String, String)],
    ) -> Result<bool, String> {
        let path = yog_ids::project::SCRIPT_ROOT;
        if !sources.iter().any(|(name, _)| name == path) {
            return Ok(false);
        }
        if crate::project::script_lib::has_rust(root) {
            return Err(format!(
                "{path} and src/lib.rs cannot both own the mod entry point"
            ));
        }
        // Existing explicit native adapters keep their legacy contract until
        // their authored mod migrates to the independent entry point.
        if crate::project::script_lib::has_native_entrypoint(root) {
            return Ok(false);
        }
        if settings
            .into_iter()
            .flat_map(|s| &s.files.0)
            .any(|(name, target)| name == path && *target != ScriptTarget::Rust)
        {
            return Err(format!(
                "{path} is the native entry point and must target Rust"
            ));
        }
        Ok(true)
    }

    pub(crate) fn rust_sources(&self) -> impl Iterator<Item = NativeSource<'_>> {
        self.sources
            .iter()
            .filter(|(name, _)| self.is_rust(name))
            .map(|(name, text)| NativeSource { name, text })
    }

    fn is_rust(&self, name: &str) -> bool {
        matches!(
            self.targets.get(name),
            Some(ScriptTarget::Rust | ScriptTarget::Shared)
        )
    }

    pub(crate) fn has_sources(&self) -> bool {
        !self.sources.is_empty()
    }

    pub(crate) fn jvm_sources(&self, root: &Path) -> Result<Vec<(String, String)>, String> {
        self.jvm_snapshot(root).map(|snapshot| snapshot.sources)
    }

    pub(crate) fn jvm_snapshot(&self, root: &Path) -> Result<JvmImports, String> {
        let mut sources: Vec<_> = self
            .sources
            .iter()
            .filter(|(name, _)| self.targets.get(name) != Some(&ScriptTarget::Rust))
            .cloned()
            .collect();
        sources.extend(generated_sources(root)?);
        if sources.is_empty() {
            return Ok(JvmImports {
                sources,
                records: Vec::new(),
                enums: Vec::new(),
            });
        }
        let mut imports = self.imports.jvm_imports()?;
        sources.append(&mut imports.sources);
        Ok(JvmImports {
            sources,
            records: imports.records,
            enums: imports.enums,
        })
    }
}

/// Shared declarations are independent models, never a duplicated mod or
/// lifecycle entry point. The ordinary checked lowering still decides
/// whether every body and resolved dependency is supported by each backend.
fn validate_shared_model(name: &str, text: &str) -> Result<(), String> {
    let declarations = yog_script_analyze::declarations(name, text, Env::default());
    let mut types = declarations
        .iter()
        .filter(|decl| !matches!(decl.kind, DeclKind::Using { .. }));
    let valid = types.next().is_some_and(|decl| {
        let DeclKind::Type { word, body, .. } = &decl.kind else {
            return false;
        };
        (matches!(word.text.as_str(), "record" | "struct")
            || (word.text == "class" && decl.has(Modifier::Sealed)))
            && decl.attributes.is_empty()
            && body.iter().all(|member| member.attributes.is_empty())
    }) && types.next().is_none();
    if valid {
        Ok(())
    } else {
        Err(format!(
            "script.files: {name:?}: shared requires one plain record, struct or sealed model class, not a mod, provider or lifecycle declaration"
        ))
    }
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
            TargetPlan::resolve(Some(&config), two_files(), false)
                .unwrap()
                .rust_sources()
                .map(|source| source.name)
                .eq(["src/cost/Quote.ys"])
        );
        assert!(
            TargetPlan::resolve(
                Some(&config),
                two_files().into_iter().take(1).collect(),
                false
            )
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
            TargetPlan::resolve(Some(&config), two_files(), false)
                .unwrap()
                .rust_sources()
                .map(|source| source.name)
                .eq(["src/cost/Quote.ys"])
        );
    }

    #[test]
    fn shared_routes_the_same_model_into_both_partitions() {
        let config = config("[script.files]\n'src/cost/Quote.ys'='shared'\n");
        let files = vec![
            ("src/Ui.ys".into(), "public static class Ui {}".into()),
            (
                "src/cost/Quote.ys".into(),
                "public record Quote(i32 Cost);".into(),
            ),
        ];
        let plan = TargetPlan::resolve(Some(&config), files, false).unwrap();
        assert!(
            plan.rust_sources()
                .map(|source| source.name)
                .eq(["src/cost/Quote.ys"])
        );
        assert_eq!(plan.targets["src/cost/Quote.ys"], ScriptTarget::Shared);
    }

    #[test]
    fn shared_routes_authored_value_structs_into_both_backends() {
        let config = config("[script.files]\n'src/cost/Quote.ys'='shared'\n");
        for text in [
            "public readonly struct Quote(i32 cost) { public readonly i32 Cost = cost; }",
            "public struct Quote(i32 cost) { private i32 _cost = cost; public i32 Cost => _cost; }",
        ] {
            let plan = TargetPlan::resolve(
                Some(&config),
                vec![("src/cost/Quote.ys".into(), text.into())],
                false,
            )
            .unwrap();
            assert!(plan.rust_sources().map(|source| source.text).eq([text]));
            assert_eq!(plan.targets["src/cost/Quote.ys"], ScriptTarget::Shared);
            let dir = std::env::temp_dir().join(format!(
                "yog-shared-struct-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            assert!(!dir.exists());
            assert_eq!(
                plan.jvm_sources(&dir).unwrap(),
                vec![("src/cost/Quote.ys".to_owned(), text.to_owned())]
            );
        }
    }

    #[test]
    fn shared_refuses_duplicate_lifecycle_or_provider_declarations() {
        let config = config("[script.files]\n'src/cost/Quote.ys'='shared'\n");
        for text in [
            "mod Quote { }",
            "[Provide(\"demo:q\")] public sealed class Quote {}",
            "public sealed class Quote { [Provide(\"demo:q\")] public static i32 Run() => 1; }",
            "public class Quote {}",
            "[Provide(\"demo:q\")] public readonly struct Quote(i32 Cost) {}",
            "public struct Quote(i32 x) { [Provide(\"demo:q\")] public static i32 Run() => 1; }",
            "public record Quote(i32 Cost); public record Second(i32 Cost);",
        ] {
            let error = TargetPlan::resolve(
                Some(&config),
                vec![("src/cost/Quote.ys".into(), text.into())],
                false,
            )
            .err()
            .expect("invalid shared entry");
            assert!(error.contains("shared requires"), "{text}: {error}");
        }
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
            let error = TargetPlan::resolve(Some(&config), two_files(), false)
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
