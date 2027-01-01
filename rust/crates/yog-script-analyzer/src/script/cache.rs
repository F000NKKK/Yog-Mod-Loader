//! An editor session reuses immutable project snapshots. Disk sources and
//! open overlays are compared by exact contents; macro input files are
//! rechecked before a snapshot can be reused.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use yog_script_analyze::macros::ModFiles;
use yog_script_build::FilesBeside;

use super::{OpenSources, ScriptProject, project_sources};

type Include = (String, String);
type IncludeResult = Result<String, String>;

pub(super) struct ObservedFiles {
    files: FilesBeside,
    reads: Mutex<BTreeMap<Include, IncludeResult>>,
}

impl ObservedFiles {
    pub(super) fn new(root: &Path) -> Self {
        Self {
            files: FilesBeside {
                base: root.to_owned(),
            },
            reads: Mutex::default(),
        }
    }

    pub(super) fn no_reads(&self) -> bool {
        self.reads.lock().is_ok_and(|reads| reads.is_empty())
    }

    pub(super) fn has_reads_from(&self, name: &str) -> bool {
        self.reads
            .lock()
            .map_or(true, |reads| reads.keys().any(|(source, _)| source == name))
    }

    pub(super) fn fresh(&self) -> bool {
        self.reads.lock().is_ok_and(|reads| {
            reads
                .iter()
                .all(|((source, path), old)| self.files.read(source, path) == *old)
        })
    }
}

impl ModFiles for ObservedFiles {
    fn read(&self, source: &str, path: &str) -> IncludeResult {
        let key = (source.to_owned(), path.to_owned());
        let Ok(mut reads) = self.reads.lock() else {
            return self.files.read(source, path);
        };
        reads
            .entry(key)
            .or_insert_with(|| self.files.read(source, path))
            .clone()
    }
}

pub(crate) struct ProjectSnapshot {
    pub(super) sources: Vec<(String, String)>,
    pub(crate) project: ScriptProject,
    manifest: Option<String>,
}

#[derive(Default)]
pub(crate) struct ProjectCache {
    roots: Mutex<HashMap<PathBuf, Arc<ProjectSnapshot>>>,
}

impl ProjectCache {
    pub(crate) fn snapshot(
        &self,
        root: &Path,
        opened: &OpenSources<'_>,
        overlay: Option<(&str, &str)>,
    ) -> Arc<ProjectSnapshot> {
        let mut sources = project_sources(root, opened);
        if let Some((name, text)) = overlay {
            if let Some((_, found)) = sources.iter_mut().find(|(path, _)| path == name) {
                if found != text {
                    *found = text.to_owned();
                }
            } else {
                sources.push((name.to_owned(), text.to_owned()));
            }
        }
        let manifest = std::fs::read_to_string(root.join(yog_ids::file::MANIFEST)).ok();
        // One lock per snapshot construction rather than per semantic request;
        // the cached project itself performs expensive checks outside this lock.
        if let Ok(mut roots) = self.roots.lock() {
            if let Some(previous) = roots.get(root)
                && previous.manifest == manifest
                && previous.sources == sources
                && previous.project.files.fresh()
            {
                return Arc::clone(previous);
            }
            let previous = roots
                .get(root)
                .filter(|previous| previous.manifest == manifest && previous.project.files.fresh());
            let next = Arc::new(ProjectSnapshot {
                project: ScriptProject::from_sources_reusing(
                    root,
                    &sources,
                    previous.map(Arc::as_ref),
                ),
                sources,
                manifest,
            });
            roots.insert(root.to_owned(), Arc::clone(&next));
            next
        } else {
            Arc::new(ProjectSnapshot {
                project: ScriptProject::from_sources(root, &sources),
                sources,
                manifest,
            })
        }
    }
}

pub(super) fn snapshot(
    root: &Path,
    opened: &OpenSources<'_>,
    overlay: Option<(&str, &str)>,
    cache: Option<&ProjectCache>,
) -> Arc<ProjectSnapshot> {
    match cache {
        Some(cache) => cache.snapshot(root, opened, overlay),
        None => ProjectCache::default().snapshot(root, opened, overlay),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    #[cfg(feature = "lsp")]
    fn import_free_source_cleanup_does_not_load_the_project() {
        let root =
            std::env::temp_dir().join(format!("yog-import-free-cache-{}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join(yog_ids::file::MANIFEST),
            "[mod]\nid=\"cleanup\"\nversion=\"0.1.0\"\n",
        )
        .unwrap();
        let source = root.join("src/Reader.ys");
        let text = "public class Reader {}";
        fs::write(&source, text).unwrap();
        let path = source.to_str().unwrap();
        let cache = ProjectCache::default();
        assert!(super::super::unused_usings(path, text, &[], &cache).is_empty());
        assert!(cache.roots.lock().unwrap().is_empty());

        // The literal keyword still runs the exact compiler proof and uses
        // the current overlay, rather than blindly classifying an import.
        let with_import = "using System;\npublic class Reader {}";
        let edits = super::super::unused_usings(path, with_import, &[], &cache);
        assert_eq!(edits.len(), 1);
        assert_eq!(
            &with_import[edits[0].start as usize..edits[0].end as usize],
            "using System;"
        );
        assert!(cache.roots.lock().unwrap().contains_key(&root));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exact_source_snapshots_reuse_declarations_and_completed_analysis() {
        let root = std::env::temp_dir().join(format!("yog-project-cache-{}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join(yog_ids::file::MANIFEST),
            "[mod]\nid=\"cache\"\nversion=\"0.1.0\"\n",
        )
        .unwrap();
        let a = root.join("src/A.ys");
        let b = root.join("src/B.ys");
        let text = "class A {}";
        fs::write(&a, text).unwrap();
        fs::write(&b, "class B {}").unwrap();
        let cache = ProjectCache::default();
        let first = cache.snapshot(&root, &[], None);
        first
            .project
            .editor_analysis(a.to_str().unwrap(), "src/A.ys", text);
        let same = cache.snapshot(&root, &[], None);
        assert!(Arc::ptr_eq(&first, &same));
        let changed = cache.snapshot(&root, &[], Some(("src/B.ys", "class B {}\n// revision")));
        assert!(!Arc::ptr_eq(&first, &changed));
        assert!(Arc::ptr_eq(
            &first.project.decls[0].1,
            &changed.project.decls[0].1
        ));
        assert!(Arc::ptr_eq(
            &first.project.analyses.lock().unwrap()["src/A.ys"].value,
            &changed.project.analyses.lock().unwrap()["src/A.ys"].value,
        ));
        let renamed = cache.snapshot(&root, &[], Some(("src/B.ys", "class Renamed {}")));
        assert!(
            !renamed
                .project
                .analyses
                .lock()
                .unwrap()
                .contains_key("src/A.ys")
        );
        fs::write(&a, "class A {}\nclass C {}").unwrap();
        let disk = cache.snapshot(&root, &[], None);
        assert!(!Arc::ptr_eq(&renamed, &disk));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_native_exports_regenerate_the_editor_contract_after_source_changes() {
        let root = std::env::temp_dir().join(format!("yog-local-editor-{}", std::process::id()));
        fs::create_dir_all(root.join("src/native")).unwrap();
        fs::write(
            root.join(yog_ids::file::MANIFEST),
            "[mod]\nid='localeditor'\n",
        )
        .unwrap();
        let script = "using Yog; using System.DependencyInjection; public sealed class Mod { public static void ConfigureServices(ref ContainerBuilder builder) {} public static void Register(ref Registry registry, in Scope services) {} }";
        fs::write(root.join(yog_ids::project::SCRIPT_ROOT), script).unwrap();
        let exports = root.join(yog_ids::project::SCRIPT_LOCAL_EXPORTS);
        fs::write(&exports, "pub(crate) fn read_value() -> i32 { 3 }").unwrap();
        let cache = ProjectCache::default();
        let first = cache.snapshot(&root, &[], None);
        let contract = |snapshot: &ProjectSnapshot| {
            snapshot
                .sources
                .iter()
                .find(|(name, _)| name.ends_with("NativeExports.g.ys"))
                .map(|(_, text)| text.clone())
        };
        assert!(contract(&first).unwrap().contains("i32 ReadValue()"));
        fs::write(&exports, "pub(crate) fn read_value() -> i64 { 3 }").unwrap();
        let second = cache.snapshot(&root, &[], None);
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(contract(&second).unwrap().contains("i64 ReadValue()"));
        fs::remove_file(exports).unwrap();
        assert!(contract(&cache.snapshot(&root, &[], None)).is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn included_file_contents_and_unsaved_overlays_invalidate_cache() {
        let root =
            std::env::temp_dir().join(format!("yog-project-includes-{}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join(yog_ids::file::MANIFEST),
            "[mod]\nid=\"includes\"\nversion=\"0.1.0\"\n",
        )
        .unwrap();
        let a = root.join("src/A.ys");
        let included = root.join("src/readme.txt");
        let source = "string Read() => include_str!(\"readme.txt\");";
        fs::write(&a, source).unwrap();
        fs::write(&included, "one").unwrap();
        let cache = ProjectCache::default();
        let first = cache.snapshot(&root, &[], None);
        first
            .project
            .editor_analysis(a.to_str().unwrap(), "src/A.ys", source);
        assert!(!first.project.files.no_reads());
        fs::write(&included, "two").unwrap();
        let second = cache.snapshot(&root, &[], None);
        assert!(!Arc::ptr_eq(&first, &second));
        let overlay = [(a.clone(), "string Read() => \"unsaved\";")];
        let edited = cache.snapshot(&root, &overlay, None);
        assert_ne!(second.sources, edited.sources);
        let closed = cache.snapshot(&root, &[], None);
        assert_eq!(closed.sources, second.sources);
        fs::remove_dir_all(root).unwrap();
    }
}
