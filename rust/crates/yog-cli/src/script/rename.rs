//! Project-wide renames operate on a complete, immutable source snapshot.

mod base_move;
pub(crate) use base_move::{BaseMove, pull_base_member};

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use yog_script_analyze::{
    RenameError, SemanticKind, SemanticToken,
    ast::{Decl, DeclKind, Modifier},
    authored_identifier_spans, authored_rename_spans, remap_rename_span, rename_identifier,
    token::Span,
};

use super::{
    OpenSources, ScriptProject, mod_root,
    references::{Identity, hit_at, target_of},
};

type Sources = Vec<(String, String)>;

pub(crate) struct ProjectEdit {
    pub(crate) path: PathBuf,
    pub(crate) text: String,
    pub(crate) spans: Vec<Span>,
}

struct Snapshot {
    root: PathBuf,
    sources: Sources,
    selected: usize,
}

impl Snapshot {
    fn read(path: &Path, text: &str, opened: &OpenSources<'_>) -> Option<Self> {
        if path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            return None;
        }
        let root = mod_root(path)?.to_path_buf();
        let authored = root.join(super::SOURCES);
        let generated = root.join(yog_ids::project::GENERATED);
        let mut files = BTreeMap::new();
        read_folder(&authored, &root, &mut files).ok()?;
        match std::fs::symlink_metadata(&generated) {
            Ok(_) => read_folder(&generated, &root, &mut files).ok()?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
        for (file, buffer) in opened {
            if yog_ids::Format::of_path(file) == Some(yog_ids::Format::Script)
                && mod_root(file) == Some(root.as_path())
                && (file.starts_with(&authored) || file.starts_with(&generated))
            {
                if file
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir))
                {
                    return None;
                }
                files.insert(crate::shown_path(&root, file), (*buffer).to_owned());
            }
        }
        if !path.starts_with(&authored)
            || yog_ids::Format::of_path(path) != Some(yog_ids::Format::Script)
        {
            return None;
        }
        let current = crate::shown_path(&root, path);
        files.insert(current.clone(), text.to_owned());
        let sources: Sources = files.into_iter().collect();
        let selected = sources.iter().position(|(name, _)| *name == current)?;
        Some(Self {
            root,
            sources,
            selected,
        })
    }
}

/// A refactor must not silently skip an unreadable source or follow a
/// symlink outside the mod, unlike best-effort highlighting.
fn read_folder(
    folder: &Path,
    root: &Path,
    files: &mut BTreeMap<String, String>,
) -> std::io::Result<()> {
    if std::fs::symlink_metadata(folder)?.file_type().is_symlink() {
        return Err(std::io::Error::other("Symlink in refactoring scope"));
    }
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let ty = entry.file_type()?;
        if ty.is_symlink() {
            return Err(std::io::Error::other("Symlink in refactoring scope"));
        }
        if ty.is_dir() {
            read_folder(&path, root, files)?;
        } else if ty.is_file() && yog_ids::Format::of_path(&path) == Some(yog_ids::Format::Script) {
            if mod_root(&path) != Some(root) {
                return Err(std::io::Error::other("Nested mod in refactoring scope"));
            }
            files.insert(
                crate::shown_path(root, &path),
                std::fs::read_to_string(path)?,
            );
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Edge {
    span: Span,
    kind: SemanticKind,
    declaration: bool,
    target: Option<Identity>,
}

fn graph(
    root: &Path,
    sources: &Sources,
    project: &ScriptProject,
) -> Option<Vec<Vec<SemanticToken>>> {
    sources
        .iter()
        .map(|(name, text)| {
            let path = root.join(name);
            let (diagnostics, tokens) = project.highlight(path.to_str()?, name, text);
            (!diagnostics.iter().any(yog_data::Diagnostic::is_error)).then_some(tokens)
        })
        .collect()
}

fn edges(source: usize, tokens: &[SemanticToken], sources: &Sources) -> Vec<Edge> {
    tokens
        .iter()
        .map(|token| Edge {
            span: token.span,
            kind: token.kind,
            declaration: token.is_declaration,
            target: target_of(source, token, sources),
        })
        .collect()
}

#[derive(Clone, Copy)]
enum MemberScope {
    Static,
    PrivateInstance,
    ClosedClass,
    Ordinary,
}

impl MemberScope {
    fn allows(self, decl: &Decl) -> bool {
        decl.has(Modifier::Static)
            || match self {
                Self::Static => false,
                Self::PrivateInstance => decl.has(Modifier::Private),
                Self::ClosedClass | Self::Ordinary => true,
            }
    }

    fn class(decl: &Decl, word: &str, header: &yog_script_analyze::ast::TypeHeader) -> Self {
        if word != "class"
            || decl.has(Modifier::Partial)
            || !header.bases.is_empty()
            || !decl.attributes.is_empty()
        {
            return Self::Static;
        }
        if decl.has(Modifier::Sealed) {
            Self::ClosedClass
        } else {
            // Explicitly private methods cannot participate in virtual or
            // interface dispatch of valid programs.
            Self::PrivateInstance
        }
    }
}

fn eligible_member(decls: &[Decl], span: Span, kind: SemanticKind, scope: MemberScope) -> bool {
    decls.iter().any(|decl| match &decl.kind {
        DeclKind::Namespace {
            body: Some(body), ..
        } => eligible_member(body, span, kind, MemberScope::Ordinary),
        DeclKind::Type {
            word,
            name,
            header,
            body,
            ..
        } => {
            (kind == SemanticKind::Type
                && name.span == span
                && matches!(word.text.as_str(), "class" | "struct")
                && decl.attributes.is_empty()
                && !decl.has(Modifier::Partial))
                || eligible_member(
                    body,
                    span,
                    kind,
                    MemberScope::class(decl, &word.text, header),
                )
        }
        DeclKind::Mod { body, .. } => eligible_member(body, span, kind, MemberScope::Static),
        DeclKind::Enum {
            name,
            generics,
            variants,
            ..
        } => {
            generics.is_empty()
                && decl.attributes.is_empty()
                && !decl.has(Modifier::Partial)
                && ((kind == SemanticKind::Enum && name.span == span)
                    || (kind == SemanticKind::EnumVariant
                        && variants.iter().any(|variant| variant.name.span == span)))
        }
        DeclKind::Field(field) => {
            kind == SemanticKind::Property
                && field.name.span == span
                && eligible_field(decl, field, scope)
        }
        DeclKind::Property { name, explicit, .. } => {
            kind == SemanticKind::Property
                && name.span == span
                && explicit.is_none()
                && eligible_property(decl, scope)
        }
        DeclKind::Method(method) => eligible_method(decl, method, span, kind, scope),
        _ => false,
    })
}

fn eligible_method(
    decl: &Decl,
    method: &yog_script_analyze::ast::Method,
    span: Span,
    kind: SemanticKind,
    scope: MemberScope,
) -> bool {
    (match kind {
        SemanticKind::Method => method.name.span == span,
        SemanticKind::Parameter => method.params.iter().any(|param| param.name.span == span),
        _ => false,
    }) && method.body.is_some()
        && method.explicit.is_none()
        && scope.allows(decl)
        && decl.attributes.is_empty()
        && ![
            Modifier::Extern,
            Modifier::Partial,
            Modifier::Virtual,
            Modifier::Override,
            Modifier::Abstract,
            Modifier::New,
        ]
        .iter()
        .any(|modifier| decl.has(*modifier))
}

fn ordinary_value(decl: &Decl, scope: MemberScope) -> bool {
    matches!(
        scope,
        MemberScope::ClosedClass | MemberScope::PrivateInstance
    ) && scope.allows(decl)
        && decl.attributes.is_empty()
}

fn eligible_property(decl: &Decl, scope: MemberScope) -> bool {
    ordinary_value(decl, scope)
        && decl.modifiers.iter().all(|modifier| {
            matches!(
                modifier,
                Modifier::Public
                    | Modifier::Private
                    | Modifier::Internal
                    | Modifier::Static
                    | Modifier::Required
            )
        })
}

fn eligible_field(decl: &Decl, field: &yog_script_analyze::ast::Field, scope: MemberScope) -> bool {
    ordinary_value(decl, scope)
        && field.bound.is_none()
        && field.was.is_none()
        && decl.modifiers.iter().all(|modifier| {
            matches!(
                modifier,
                Modifier::Public
                    | Modifier::Private
                    | Modifier::Internal
                    | Modifier::Static
                    | Modifier::Readonly
                    | Modifier::Const
            )
        })
}

/// All contract slots must be authored and within the immutable project snapshot.
fn family(snapshot: &Snapshot, project: &ScriptProject, target: Identity) -> Option<Vec<Identity>> {
    if snapshot.sources.iter().any(|(name, text)| {
        !snapshot
            .root
            .join(name)
            .starts_with(snapshot.root.join(super::SOURCES))
            || !yog_script_analyze::method_family_source_safe(name, text)
    }) {
        return None;
    }
    let (name, text) = snapshot.sources.get(target.source)?;
    let others = project.other_declarations(name);
    let result = yog_script_analyze::method_rename_family(
        name,
        text,
        target.span.start as usize,
        yog_script_analyze::Env {
            files: Some(&project.files),
            to_server: project.to_server,
            others: &others,
            ..Default::default()
        },
    )?;
    let mut members = Vec::new();
    for item in result {
        let source = item
            .source
            .map_or(target.source, |i| i + usize::from(i >= target.source));
        let (path, text) = snapshot.sources.get(source)?;
        if !authored_rename_spans(path, text, &item.spelling, &[item.span]) {
            return None;
        }
        members.push(Identity {
            source,
            span: item.span,
        });
    }
    members.sort_by_key(|i| (i.source, i.span.start, i.span.end));
    members.dedup();
    members.contains(&target).then_some(members)
}

struct Candidate {
    hit: Span,
    target: Identity,
    spelling: String,
    family: Option<Vec<Identity>>,
}

fn candidate(snapshot: &Snapshot, project: &ScriptProject, cursor: usize) -> Option<Candidate> {
    let (name, text) = &snapshot.sources[snapshot.selected];
    let (diagnostics, tokens) = project.highlight(snapshot.root.join(name).to_str()?, name, text);
    if diagnostics.iter().any(yog_data::Diagnostic::is_error) {
        return None;
    }
    let hit = hit_at(&tokens, cursor)?;
    if !matches!(
        hit.kind,
        SemanticKind::Method
            | SemanticKind::Parameter
            | SemanticKind::Property
            | SemanticKind::EnumVariant
            | SemanticKind::Type
            | SemanticKind::Enum
    ) {
        return None;
    }
    let target = target_of(snapshot.selected, hit, &snapshot.sources).or_else(|| {
        hit.is_declaration.then_some(Identity {
            source: snapshot.selected,
            span: hit.span,
        })
    })?;
    let family = (hit.kind == SemanticKind::Method)
        .then(|| family(snapshot, project, target))
        .flatten();
    if family.is_none()
        && !eligible_member(
            &project.decls[target.source].1,
            target.span,
            hit.kind,
            MemberScope::Ordinary,
        )
    {
        return None;
    }
    let (target_name, target_text) = &snapshot.sources[target.source];
    if !snapshot
        .root
        .join(target_name)
        .starts_with(snapshot.root.join(super::SOURCES))
    {
        return None;
    }
    let spelling =
        rename_identifier(target_text.get(target.span.start as usize..target.span.end as usize)?)?;
    if !authored_rename_spans(name, text, &spelling, &[hit.span])
        || !authored_rename_spans(target_name, target_text, &spelling, &[target.span])
    {
        return None;
    }
    Some(Candidate {
        hit: hit.span,
        target,
        spelling,
        family,
    })
}

struct Plan {
    snapshot: Snapshot,
    graph: Vec<Vec<Edge>>,
    edits: Vec<Vec<Span>>,
    strict_names: bool,
    family: Option<(Identity, Vec<Identity>)>,
}

impl Plan {
    fn prepare(
        path: &str,
        text: &str,
        cursor: usize,
        opened: &OpenSources<'_>,
    ) -> Option<(Self, Span)> {
        let snapshot = Snapshot::read(Path::new(path), text, opened)?;
        let project = ScriptProject::from_sources(&snapshot.root, &snapshot.sources);
        let Candidate {
            hit,
            target,
            spelling,
            family,
        } = candidate(&snapshot, &project, cursor)?;
        let tokens = graph(&snapshot.root, &snapshot.sources, &project)?;
        let graph: Vec<_> = tokens
            .iter()
            .enumerate()
            .map(|(i, tokens)| edges(i, tokens, &snapshot.sources))
            .collect();
        let strict_names = family.is_some()
            || tokens[target.source].iter().any(|token| {
                token.span == target.span
                    && matches!(
                        token.kind,
                        SemanticKind::EnumVariant | SemanticKind::Type | SemanticKind::Enum
                    )
            });
        if strict_names && !all_names_resolved(&snapshot.sources, &graph, &spelling) {
            return None;
        }
        let targets = family.as_deref().unwrap_or(std::slice::from_ref(&target));
        let edits = edit_ranges(&snapshot, &graph, targets, &spelling)?;
        Some((
            Self {
                snapshot,
                graph,
                edits,
                strict_names,
                family: family.map(|members| (target, members)),
            },
            hit,
        ))
    }

    fn rename(self, new_name: &str) -> Result<Vec<ProjectEdit>, RenameError> {
        if self.strict_names
            && !all_names_resolved(
                &self.snapshot.sources,
                &self.graph,
                &rename_identifier(new_name).ok_or(RenameError::InvalidName)?,
            )
        {
            return Err(RenameError::ChangesResolution);
        }
        let mut changed = self.snapshot.sources.clone();
        let mut result = Vec::new();
        for ((name, text), spans) in changed.iter_mut().zip(&self.edits) {
            if spans.is_empty() {
                continue;
            }
            result.push(ProjectEdit {
                path: self.snapshot.root.join(name),
                text: text.clone(),
                spans: spans.clone(),
            });
            for span in spans.iter().rev() {
                text.replace_range(span.start as usize..span.end as usize, new_name);
            }
        }
        let rebuilt = ScriptProject::from_sources(&self.snapshot.root, &changed);
        let tokens =
            graph(&self.snapshot.root, &changed, &rebuilt).ok_or(RenameError::ChangesResolution)?;
        if !self.same_graph(&changed, &tokens, new_name.len())
            || !self.same_family(&changed, &rebuilt, new_name.len())
        {
            return Err(RenameError::ChangesResolution);
        }
        Ok(result)
    }

    fn same_family(&self, changed: &Sources, project: &ScriptProject, width: usize) -> bool {
        let Some((target, members)) = &self.family else {
            return true;
        };
        let mapped = |id: &Identity| -> Option<Identity> {
            Some(Identity {
                source: id.source,
                span: remap_rename_span(id.span, &self.edits[id.source], width)?,
            })
        };
        let Some(target) = mapped(target) else {
            return false;
        };
        let Some(expected): Option<Vec<_>> = members.iter().map(mapped).collect() else {
            return false;
        };
        let snapshot = Snapshot {
            root: self.snapshot.root.clone(),
            selected: self.snapshot.selected,
            sources: changed.clone(),
        };
        family(&snapshot, project, target) == Some(expected)
    }

    fn same_graph(&self, changed: &Sources, tokens: &[Vec<SemanticToken>], width: usize) -> bool {
        self.graph.iter().enumerate().all(|(i, before)| {
            let after = edges(i, &tokens[i], changed);
            before.len() == after.len()
                && before.iter().zip(after).all(|(old, new)| {
                    let target = match old.target {
                        Some(target) => {
                            let Some(span) =
                                remap_rename_span(target.span, &self.edits[target.source], width)
                            else {
                                return false;
                            };
                            Some(Identity {
                                source: target.source,
                                span,
                            })
                        }
                        None => None,
                    };
                    remap_rename_span(old.span, &self.edits[i], width) == Some(new.span)
                        && old.kind == new.kind
                        && old.declaration == new.declaration
                        && target == new.target
                })
        })
    }
}

/// Types and enum cases can also occur in patterns whose scrutinee is not known.
/// Refuse to leave any same-spelled, unresolved authored identifier behind.
fn all_names_resolved(sources: &Sources, graph: &[Vec<Edge>], spelling: &str) -> bool {
    sources.iter().zip(graph).all(|((name, text), edges)| {
        authored_identifier_spans(name, text, spelling)
            .into_iter()
            .all(|span| {
                edges
                    .iter()
                    .any(|edge| edge.span == span && (edge.declaration || edge.target.is_some()))
            })
    })
}

fn edit_ranges(
    snapshot: &Snapshot,
    graph: &[Vec<Edge>],
    targets: &[Identity],
    spelling: &str,
) -> Option<Vec<Vec<Span>>> {
    graph
        .iter()
        .enumerate()
        .map(|(i, edges)| {
            let (name, text) = &snapshot.sources[i];
            let mut spans: Vec<_> = edges
                .iter()
                .filter(|edge| {
                    targets.iter().any(|target| {
                        edge.target == Some(*target)
                            || (i == target.source && edge.declaration && edge.span == target.span)
                    })
                })
                .map(|edge| edge.span)
                .collect();
            spans.sort_by_key(|span| (span.start, span.end));
            spans.dedup();
            if targets
                .iter()
                .any(|target| i == target.source && !spans.contains(&target.span))
            {
                return None;
            }
            if spans.is_empty() {
                return Some(spans);
            }
            if !snapshot
                .root
                .join(name)
                .starts_with(snapshot.root.join(super::SOURCES))
                || spans.windows(2).any(|pair| pair[0].end > pair[1].start)
                || !authored_rename_spans(name, text, spelling, &spans)
            {
                return None;
            }
            Some(spans)
        })
        .collect()
}

/// Implement a contract only while all other source bindings stay unchanged.
pub(super) fn project_interface_fix(
    path: &str,
    text: &str,
    diagnostic: Span,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::InterfaceFix> {
    project_interface_insert(
        path,
        text,
        diagnostic,
        opened,
        yog_script_analyze::generate_interface,
    )
}

/// Extend a contract using the same project-wide before/after validation.
pub(super) fn project_pull_member_up(
    path: &str,
    text: &str,
    selection: Span,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::InterfaceFix> {
    project_interface_insert(
        path,
        text,
        selection,
        opened,
        yog_script_analyze::pull_member_up,
    )
}

fn project_interface_insert(
    path: &str,
    text: &str,
    selection: Span,
    opened: &OpenSources<'_>,
    plan: impl FnOnce(
        &str,
        &str,
        Span,
        yog_script_analyze::Env<'_>,
        &[&str],
    ) -> Option<yog_script_analyze::InterfaceFix>,
) -> Option<yog_script_analyze::InterfaceFix> {
    let snapshot = Snapshot::read(Path::new(path), text, opened)?;
    if snapshot.sources.iter().any(|(name, _)| {
        !snapshot
            .root
            .join(name)
            .starts_with(snapshot.root.join(super::SOURCES))
    }) {
        return None;
    }
    let project = ScriptProject::from_sources(&snapshot.root, &snapshot.sources);
    let name = &snapshot.sources[snapshot.selected].0;
    let others = project.other_declarations(name);
    let siblings: Vec<_> = snapshot
        .sources
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != snapshot.selected)
        .map(|(_, (_, text))| text.as_str())
        .collect();
    let env = yog_script_analyze::Env {
        files: Some(&project.files),
        to_server: project.to_server,
        others: &others,
        ..Default::default()
    };
    let fix = plan(name, text, selection, env, &siblings)?;
    let mut changed = snapshot.sources.clone();
    changed[snapshot.selected]
        .1
        .insert_str(fix.at as usize, &fix.insertion);
    let rebuilt = ScriptProject::from_sources(&snapshot.root, &changed);
    let width = u32::try_from(fix.insertion.len()).ok()?;
    if !unchanged_siblings(&snapshot, &project, &changed, &rebuilt, |span| {
        shifted_insertion(span, fix.at, width)
    }) {
        return None;
    }
    Some(fix)
}

/// Extract an interface only while all other project bindings stay unchanged.
pub(super) fn project_extract_interface(
    path: &str,
    text: &str,
    selection: Span,
    opened: &OpenSources<'_>,
) -> Option<yog_script_analyze::ExtractInterface> {
    let snapshot = Snapshot::read(Path::new(path), text, opened)?;
    if snapshot.sources.iter().any(|(name, _)| {
        !snapshot
            .root
            .join(name)
            .starts_with(snapshot.root.join(super::SOURCES))
    }) {
        return None;
    }
    let project = ScriptProject::from_sources(&snapshot.root, &snapshot.sources);
    let name = &snapshot.sources[snapshot.selected].0;
    let others = project.other_declarations(name);
    let siblings: Vec<_> = snapshot
        .sources
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != snapshot.selected)
        .map(|(_, (_, text))| text.as_str())
        .collect();
    let env = yog_script_analyze::Env {
        files: Some(&project.files),
        to_server: project.to_server,
        others: &others,
        ..Default::default()
    };
    let fix = yog_script_analyze::extract_interface(name, text, selection, env, &siblings)?;
    let mut changed = snapshot.sources.clone();
    for edit in fix.edits.iter().rev() {
        changed[snapshot.selected]
            .1
            .insert_str(edit.at as usize, &edit.text);
    }
    let rebuilt = ScriptProject::from_sources(&snapshot.root, &changed);
    if !unchanged_siblings(&snapshot, &project, &changed, &rebuilt, |span| {
        yog_script_analyze::remap_interface_span(span, &fix.edits)
    }) {
        return None;
    }
    Some(fix)
}

pub(crate) struct FileRefactor {
    pub(crate) path: PathBuf,
    pub(crate) content: String,
    pub(crate) span: Span,
    pub(crate) replacement: String,
}

struct Relocation {
    source: usize,
    destination: usize,
    removed: Span,
    prefix: u32,
}

impl Relocation {
    fn map(&self, id: Identity) -> Option<Identity> {
        if id.source != self.source || id.span.end <= self.removed.start {
            return Some(id);
        }
        if id.span.start >= self.removed.end {
            let width = self.removed.end - self.removed.start;
            return Some(Identity {
                source: id.source,
                span: Span {
                    start: id.span.start - width,
                    end: id.span.end - width,
                },
            });
        }
        let start = self.removed.start.checked_add(self.prefix)?;
        if id.span.start < start || id.span.end > self.removed.end {
            return None;
        }
        Some(Identity {
            source: self.destination,
            span: Span {
                start: id.span.start - start,
                end: id.span.end - start,
            },
        })
    }

    fn verify(&self, root: &Path, before: &Sources, after: &Sources) -> Option<()> {
        verify_mapped(root, before, after, |id| self.map(id))
    }
}

fn verify_mapped(
    root: &Path,
    before: &Sources,
    after: &Sources,
    map: impl Fn(Identity) -> Option<Identity>,
) -> Option<()> {
    let old_project = ScriptProject::from_sources(root, before);
    let new_project = ScriptProject::from_sources(root, after);
    let old = graph(root, before, &old_project)?;
    let new = graph(root, after, &new_project)?;
    let mut expected = vec![Vec::new(); after.len()];
    for (i, tokens) in old.iter().enumerate() {
        for mut edge in edges(i, tokens, before) {
            let mapped = map(Identity {
                source: i,
                span: edge.span,
            })?;
            edge.span = mapped.span;
            if let Some(target) = edge.target {
                edge.target = Some(map(target)?);
            }
            expected.get_mut(mapped.source)?.push(edge);
        }
    }
    for (i, tokens) in new.iter().enumerate() {
        let mut actual = edges(i, tokens, after);
        actual.sort_by_key(|e| (e.span.start, e.span.end));
        expected[i].sort_by_key(|e| (e.span.start, e.span.end));
        if actual != expected[i] {
            return None;
        }
    }
    Some(())
}

/// Move the already compiler-verified interface to its own sibling file.
/// Only top-level types qualify; the complete binding graph must survive.
pub(super) fn project_extract_interface_file(
    path: &str,
    text: &str,
    opened: &OpenSources<'_>,
    fix: &yog_script_analyze::ExtractInterface,
) -> Option<FileRefactor> {
    let snapshot = Snapshot::read(Path::new(path), text, opened)?;
    let [base, declaration] = fix.edits.as_slice() else {
        return None;
    };
    if !top_level_class(&snapshot, declaration.at) {
        return None;
    }
    let interface = base.text.strip_prefix(" : ")?;
    let target = vacant_sibling(path, interface, opened)?;
    let mut before = snapshot.sources.clone();
    for edit in fix.edits.iter().rev() {
        before[snapshot.selected]
            .1
            .insert_str(edit.at as usize, &edit.text);
    }
    let start = declaration
        .at
        .checked_add(u32::try_from(base.text.len()).ok()?)?;
    let end = start.checked_add(u32::try_from(declaration.text.len()).ok()?)?;
    let declaration_text = declaration.text.trim_start_matches(['\r', '\n']);
    let prefix = u32::try_from(declaration.text.len() - declaration_text.len()).ok()?;
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let content = format!("{declaration_text}{newline}");
    let relocation = Relocation {
        source: snapshot.selected,
        destination: before.len(),
        removed: Span { start, end },
        prefix,
    };
    let mut after = snapshot.sources.clone();
    after[snapshot.selected]
        .1
        .insert_str(base.at as usize, &base.text);
    after.push((crate::shown_path(&snapshot.root, &target), content.clone()));
    relocation.verify(&snapshot.root, &before, &after)?;
    Some(FileRefactor {
        path: target,
        content,
        span: Span {
            start: base.at,
            end: base.at,
        },
        replacement: base.text.clone(),
    })
}

fn top_level_class(snapshot: &Snapshot, end: u32) -> bool {
    let project = ScriptProject::from_sources(&snapshot.root, &snapshot.sources);
    let name = &snapshot.sources[snapshot.selected].0;
    let Some((_, decls)) = project.decls.iter().find(|(p, _)| p == name) else {
        return false;
    };
    !decls
        .iter()
        .any(|d| matches!(&d.kind, DeclKind::Namespace { .. }))
        && decls.iter().any(|d| {
            d.span.end == end
                && matches!(&d.kind, DeclKind::Type { word, .. } if word.text == "class")
        })
}

fn plain_nominal(decl: &Decl) -> Option<&str> {
    let DeclKind::Type {
        word, name, header, ..
    } = &decl.kind
    else {
        return None;
    };
    (matches!(
        word.text.as_str(),
        "class" | "struct" | "record" | "interface"
    ) && decl.attributes.is_empty()
        && !decl.has(Modifier::Partial)
        && header.has.is_empty())
    .then_some(name.text.as_str())
}

// Include contiguous documentation, but never silently detach a comment.
fn declaration_line_span(text: &str, decl: &Decl) -> Option<Span> {
    let start = decl.span.start as usize;
    let end = decl.span.end as usize;
    let line = text.get(..start)?.rfind('\n').map_or(0, |i| i + 1);
    if !text.get(line..start)?.trim().is_empty() {
        return None;
    }
    let mut first = line;
    while first > 0 {
        let previous = text.get(..first - 1)?.rfind('\n').map_or(0, |i| i + 1);
        let prefix = text.get(previous..first)?.trim();
        if prefix.starts_with("///") {
            first = previous;
        } else if prefix.starts_with("//") || prefix.ends_with("*/") {
            return None;
        } else {
            break;
        }
    }
    let last = text
        .get(end..)?
        .find('\n')
        .map_or(text.len(), |i| end + i + 1);
    if !text.get(end..last)?.trim().is_empty() {
        return None;
    }
    Some(Span::new(first, last))
}

/// Move an authored top-level nominal declaration without changing any
/// resolved source edge. No imports, namespaces, partial or generated types.
pub(super) fn project_move_type_file(
    path: &str,
    text: &str,
    selection: Span,
    opened: &OpenSources<'_>,
) -> Option<FileRefactor> {
    let snapshot = Snapshot::read(Path::new(path), text, opened)?;
    if snapshot.sources.iter().any(|(name, source)| {
        !snapshot
            .root
            .join(name)
            .starts_with(snapshot.root.join(super::SOURCES))
            || !yog_script_analyze::method_family_source_safe(name, source)
    }) {
        return None;
    }
    let project = ScriptProject::from_sources(&snapshot.root, &snapshot.sources);
    let name = &snapshot.sources[snapshot.selected].0;
    let (_, decls) = project.decls.iter().find(|(p, _)| p == name)?;
    if decls.iter().any(|d| {
        matches!(
            &d.kind,
            DeclKind::Namespace { .. } | DeclKind::Using { .. } | DeclKind::Alias { .. }
        )
    }) {
        return None;
    }
    let decl = decls
        .iter()
        .find(|d| d.span.start <= selection.start && selection.end <= d.span.end)?;
    let target = vacant_sibling(path, plain_nominal(decl)?, opened)?;
    let span = declaration_line_span(text, decl)?;
    let content = text.get(span.start as usize..span.end as usize)?.to_owned();
    let mut after = snapshot.sources.clone();
    after[snapshot.selected]
        .1
        .replace_range(span.start as usize..span.end as usize, "");
    after.push((crate::shown_path(&snapshot.root, &target), content.clone()));
    let relocation = Relocation {
        source: snapshot.selected,
        destination: snapshot.sources.len(),
        removed: span,
        prefix: 0,
    };
    relocation.verify(&snapshot.root, &snapshot.sources, &after)?;
    Some(FileRefactor {
        path: target,
        content,
        span,
        replacement: String::new(),
    })
}

fn vacant_sibling(path: &str, name: &str, opened: &OpenSources<'_>) -> Option<PathBuf> {
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let target = Path::new(path).parent()?.join(format!("{name}.ys"));
    if !matches!(std::fs::symlink_metadata(&target), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        || opened.iter().any(|(file, _)| file == &target)
    {
        return None;
    }
    Some(target)
}

fn shifted_insertion(span: Span, at: u32, width: u32) -> Option<Span> {
    if span.end <= at {
        Some(span)
    } else if span.start >= at {
        Some(Span {
            start: span.start.checked_add(width)?,
            end: span.end.checked_add(width)?,
        })
    } else {
        None
    }
}

fn unchanged_siblings(
    snapshot: &Snapshot,
    before: &ScriptProject,
    changed: &Sources,
    after: &ScriptProject,
    map: impl Fn(Span) -> Option<Span>,
) -> bool {
    snapshot
        .sources
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != snapshot.selected)
        .all(|(i, (name, text))| {
            let path = snapshot.root.join(name);
            let Some(path) = path.to_str() else {
                return false;
            };
            let (old_problems, old_tokens) = before.highlight(path, name, text);
            let (new_problems, new_tokens) = after.highlight(path, name, text);
            if old_problems
                .iter()
                .chain(&new_problems)
                .any(yog_data::Diagnostic::is_error)
            {
                return false;
            }
            let old = edges(i, &old_tokens, &snapshot.sources);
            let new = edges(i, &new_tokens, changed);
            old.len() == new.len()
                && old.into_iter().zip(new).all(|(mut a, b)| {
                    if let Some(target) = a.target.as_mut()
                        && target.source == snapshot.selected
                    {
                        let Some(span) = map(target.span) else {
                            return false;
                        };
                        target.span = span;
                    }
                    a == b
                })
        })
}

pub(crate) fn prepare_project_rename(
    path: &str,
    text: &str,
    cursor: usize,
    opened: &OpenSources<'_>,
) -> Option<Span> {
    Some(Plan::prepare(path, text, cursor, opened)?.1)
}

pub(crate) fn rename_project(
    path: &str,
    text: &str,
    cursor: usize,
    name: &str,
    opened: &OpenSources<'_>,
) -> Result<Vec<ProjectEdit>, RenameError> {
    rename_identifier(name).ok_or(RenameError::InvalidName)?;
    Plan::prepare(path, text, cursor, opened)
        .ok_or(RenameError::Unsupported)?
        .0
        .rename(name)
}
