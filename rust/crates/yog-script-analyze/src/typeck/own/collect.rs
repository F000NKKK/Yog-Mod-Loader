//! The library's and a source's declarations collected into [`OwnTypes`].

use std::sync::Arc;

use super::{ExtensionMethod, OwnType, OwnTypes, TypeKey, members::members};
use crate::ast::{self, Decl, DeclKind};
use crate::semantic::SymbolSource;

impl OwnTypes {
    fn files(&mut self, sources: &[&[Decl]]) {
        for decls in sources {
            self.current.clear();
            self.current_directives = Arc::new(super::super::names::Directives::collect(decls));
            self.file(decls);
        }
    }

    /// The library's types, the project's other sources' (`others`: their
    /// types only — a file's own methods and fields are its class's in
    /// Java, not reached by name from another), then `file`'s.
    pub fn collect_project(
        library: &[Decl],
        others: &[&[Decl]],
        file: &[Decl],
        editor: bool,
        collect_completion: bool,
    ) -> Self {
        let mut out = OwnTypes {
            collect_completion,
            collect_documentation: editor || collect_completion,
            ..OwnTypes::default()
        };
        out.collecting_library = true;
        out.files(&[library]);
        out.collecting_library = false;
        for (index, decls) in others.iter().enumerate() {
            out.current_origin =
                (editor || collect_completion).then_some(SymbolSource::Other(index));
            out.current.clear();
            out.current_directives = Arc::new(super::super::names::Directives::collect(decls));
            out.types_only = true;
            out.file(decls);
        }
        out.foreign_file_prefixes = editor.then(|| {
            out.methods
                .iter()
                .map(|(name, set)| (name.clone(), set.len()))
                .collect()
        });
        out.current_origin = (editor || collect_completion).then_some(SymbolSource::Current);
        out.types_only = false;
        out.collecting_current = true;
        out.current.clear();
        out.current_directives = Arc::new(super::super::names::Directives::collect(file));
        out.file(file);
        out.private_setter_names = out
            .types
            .values()
            .flat_map(|ty| ty.private_setters.iter().cloned())
            .collect();
        out
    }

    fn file(&mut self, decls: &[Decl]) {
        for d in decls {
            let file_level = matches!(
                &d.kind,
                DeclKind::Method(_)
                    | DeclKind::Field(_)
                    | DeclKind::Property { .. }
                    | DeclKind::Event { .. }
            );
            if self.types_only && file_level {
                continue;
            }
            match &d.kind {
                DeclKind::Method(m) => {
                    if let Some(side) = side_of(d) {
                        self.sides.insert(m.name.text.clone(), side);
                    }
                    self.methods
                        .entry(m.name.text.clone())
                        .or_default()
                        .push(m.clone());
                }
                DeclKind::Field(f) => {
                    self.values.insert(f.name.text.clone(), f.ty.clone());
                }
                DeclKind::Property { ty, name, .. } | DeclKind::Event { ty, name } => {
                    self.values.insert(name.text.clone(), ty.clone());
                }
                DeclKind::Unit { name, .. } => self.units.push(name.text.clone()),
                DeclKind::Namespace { path, body } => {
                    let path: Vec<String> = path.iter().map(|n| n.text.clone()).collect();
                    match body {
                        None => self.current = path,
                        Some(body) => {
                            let inner = [self.current.clone(), path].concat();
                            let outer = std::mem::replace(&mut self.current, inner);
                            self.file(body);
                            self.current = outer;
                        }
                    }
                }
                _ => {
                    self.extension_methods_of(d);
                    self.type_decl(d);
                }
            }
        }
    }

    /// A type's extension methods: its static methods whose first
    /// parameter is `this`.
    fn extension_methods_of(&mut self, d: &Decl) {
        let DeclKind::Type {
            name, header, body, ..
        } = &d.kind
        else {
            return;
        };
        let key = TypeKey::new(
            name.text.clone(),
            header.generics.iter().filter(|g| !g.lifetime).count(),
        );
        for m in body.iter().filter(|m| m.has(ast::Modifier::Static)) {
            if let DeclKind::Method(method) = &m.kind
                && method.params.first().is_some_and(|p| p.extension)
            {
                self.extension_methods
                    .entry(method.name.text.clone())
                    .or_default()
                    .push(ExtensionMethod {
                        key: key.clone(),
                        method: method.clone(),
                        origin: self.current_origin,
                        library: self.collecting_library,
                    });
            }
        }
    }

    /// Type `name` of `generics`, made if it isn't yet, its namespace noted.
    fn declared(&mut self, name: &ast::Name, generics: &[ast::Generic]) -> &mut OwnType {
        let previous_namespace = self
            .namespaces
            .insert(name.text.clone(), self.current.clone());
        let params = type_params(generics);
        let key = TypeKey::new(&name.text, params.len());
        self.directives
            .insert(key.clone(), self.current_directives.clone());
        if self.collecting_current {
            let root = self.current_nesting.clone().unwrap_or_else(|| key.clone());
            self.current_lexical_roots
                .entry(key.clone())
                .and_modify(|previous| *previous = None)
                .or_insert(Some(root));
        }
        let t = match self.types.entry(key) {
            std::collections::hash_map::Entry::Vacant(entry) => entry.insert(OwnType {
                library: self.collecting_library,
                declaration_count: 1,
                declaration: self
                    .current_origin
                    .map(|origin| (name.clone(), origin, self.current.clone())),
                ..Default::default()
            }),
            std::collections::hash_map::Entry::Occupied(entry) => {
                let t = entry.into_mut();
                // The flat lookup already gives a project type precedence over a
                // library homonym. Its members must not be merged with that
                // inaccessible library declaration from a different namespace.
                if t.library
                    && !self.collecting_library
                    && previous_namespace
                        .as_ref()
                        .is_some_and(|ns| *ns != self.current)
                {
                    *t = OwnType {
                        declaration: self
                            .current_origin
                            .map(|origin| (name.clone(), origin, self.current.clone())),
                        declaration_count: 1,
                        ..Default::default()
                    };
                } else {
                    t.declaration = None;
                    t.declaration_count += 1;
                    t.library &= self.collecting_library;
                }
                t
            }
        };
        if self.collect_completion && t.completion.is_none() {
            t.completion = Some(Vec::new());
        }
        t.generics = params;
        t.variance = generics
            .iter()
            .filter(|g| !g.lifetime)
            .map(|g| g.variance)
            .collect();
        t
    }

    fn type_decl(&mut self, d: &Decl) {
        let origin = self.current_origin;
        let collect_documentation = self.collect_documentation;
        let (t, body, has) = match &d.kind {
            DeclKind::Type {
                name,
                header,
                body,
                word,
                value,
            } => {
                let record = word.text == crate::words::record::WORD.text;
                let t = self.declared(name, &header.generics);
                if collect_documentation {
                    t.documentation = crate::semantic::markdown(&d.doc);
                }
                t.bases = header.bases.clone();
                t.interface = word.text == crate::words::interface::WORD.text;
                t.is_abstract = d.has(ast::Modifier::Abstract);
                t.heap = !value;
                t.record = record;
                t.readonly_all = d.has(ast::Modifier::Readonly) || record;
                t.threads = super::threads::threads(d);
                t.wheres = header.constraints.clone();
                t.ctor = header.ctor.clone().unwrap_or_default();
                // A record's constructor parameters are its properties.
                if record {
                    for p in header.ctor.iter().flatten() {
                        t.values.insert(p.name.text.clone(), p.ty.clone());
                        t.stored.push(p.name.text.clone());
                        if let Some(completion) = &mut t.completion {
                            completion.push(
                                super::super::completion::DeclaredMember::record_property(
                                    &p.name.text,
                                ),
                            );
                        }
                    }
                }
                (t, body.as_slice(), header.has.as_slice())
            }
            DeclKind::Content {
                name,
                header,
                body,
                kind,
            } if kind.text != yog_ids::kind::RECIPE => {
                let t = self.declared(name, &header.generics);
                t.content = Some(kind.text.clone());
                t.heap = true;
                (t, body.as_slice(), header.has.as_slice())
            }
            DeclKind::Component { name, header, body }
            | DeclKind::Screen {
                name, header, body, ..
            } => {
                let t = self.declared(name, &header.generics);
                (t, body.as_slice(), header.has.as_slice())
            }
            DeclKind::Delegate(m) => {
                let t = self.declared(&m.name, &m.generics);
                t.delegate = Some(m.clone());
                t.heap = true;
                return;
            }
            // The mod is an object too: its members, its constructor.
            DeclKind::Mod { name, body } => (self.declared(name, &[]), body.as_slice(), &[][..]),
            DeclKind::Enum {
                name,
                generics,
                variants,
                body,
                ..
            } => {
                let t = self.declared(name, generics);
                t.cases = variants.iter().map(|v| v.name.text.clone()).collect();
                t.is_enum = true;
                if t.declaration.is_some() {
                    let mut cases = std::collections::HashMap::new();
                    for case in variants {
                        cases
                            .entry(case.name.text.clone())
                            .and_modify(|previous| *previous = None)
                            .or_insert_with(|| Some(case.name.clone()));
                    }
                    t.case_definitions = Some(
                        cases
                            .into_iter()
                            .filter_map(|(name, declaration)| {
                                declaration.map(|declaration| (name, declaration))
                            })
                            .collect(),
                    );
                } else {
                    t.case_definitions = None;
                }
                t.variants = variants
                    .iter()
                    .filter(|v| !v.fields.is_empty())
                    .map(|v| (v.name.text.clone(), v.fields.clone()))
                    .collect();
                (t, body.as_slice(), &[][..])
            }
            _ => return,
        };
        t.components.extend(has.iter().filter_map(component_name));
        t.nested_public.extend(body.iter().filter_map(|inner| {
            if !inner.has(ast::Modifier::Public) {
                return None;
            }
            match &inner.kind {
                DeclKind::Type { name, header, .. } if header.generics.is_empty() => {
                    Some(name.text.clone())
                }
                DeclKind::Enum { name, generics, .. } if generics.is_empty() => {
                    Some(name.text.clone())
                }
                DeclKind::Delegate(m) if m.generics.is_empty() => Some(m.name.text.clone()),
                _ => None,
            }
        }));
        members(t, body, origin);
        let own_key = match &d.kind {
            DeclKind::Type { name, header, .. }
            | DeclKind::Content { name, header, .. }
            | DeclKind::Component { name, header, .. }
            | DeclKind::Screen { name, header, .. } => {
                TypeKey::new(&name.text, type_params(&header.generics).len())
            }
            DeclKind::Mod { name, .. } => TypeKey::new(&name.text, 0),
            DeclKind::Enum { name, generics, .. } => {
                TypeKey::new(&name.text, type_params(generics).len())
            }
            _ => unreachable!("only types with bodies reach this point"),
        };
        let root = self.current_nesting.clone().unwrap_or(own_key);
        let outer = self.current_nesting.replace(root);
        self.nested(body);
        self.current_nesting = outer;
    }

    /// The types declared in a type's `body`: types of their own (C#'s
    /// `Outer.Inner`), by their names.
    fn nested(&mut self, body: &[Decl]) {
        for inner in body {
            if !matches!(
                inner.kind,
                DeclKind::Method(_)
                    | DeclKind::Field(_)
                    | DeclKind::Property { .. }
                    | DeclKind::Event { .. }
            ) {
                self.type_decl(inner);
            }
        }
    }

    /// `extend T { … }`'s members and components: added to `T` when it's
    /// the source's own, kept beside the game's members when it's the game's.
    pub fn extensions(&mut self, decls: &[Decl], origin: Option<SymbolSource>) {
        for d in decls {
            if let DeclKind::Extend { ty, header, body } = &d.kind
                && let Some(key) = TypeKey::of_written(ty)
            {
                let t = match self.types.get_mut(&key) {
                    Some(own) => own,
                    None => self.extended.entry(key.name).or_default(),
                };
                t.components
                    .extend(header.has.iter().filter_map(component_name));
                members(t, body, origin);
            }
        }
    }
}

/// The names of a declaration's type parameters (lifetimes aside).
fn type_params(generics: &[ast::Generic]) -> Vec<String> {
    generics
        .iter()
        .filter(|g| !g.lifetime)
        .map(|g| g.name.text.clone())
        .collect()
}

/// `Charge(1000)` or `Charge`: the component's name.
fn component_name(e: &ast::Expr) -> Option<String> {
    use ast::ExprKind;
    match &e.kind {
        ExprKind::Ident(n) => Some(n.clone()),
        ExprKind::Call { callee, .. } => component_name(callee),
        ExprKind::Member { name, .. } => Some(name.text.clone()),
        _ => None,
    }
}

/// The side declaration `d` says it runs on (`client`, `server`), if any.
fn side_of(d: &ast::Decl) -> Option<crate::index::Side> {
    use crate::index::Side;
    d.modifiers.iter().find_map(|m| match m {
        ast::Modifier::Server => Some(Side::Server),
        ast::Modifier::Client => Some(Side::Client),
        _ => None,
    })
}
