//! The source's own types and the library's as the Java they become needs
//! them: what each is (a class, a struct, a record, an interface, an enum
//! with or without data, a delegate), which members are computed
//! properties (Java methods), and where each is in Java.

mod queries;

use std::collections::{BTreeSet, HashMap, HashSet};

use yog_script_analyze::ast::{Decl, DeclKind, MethodBody};
use yog_script_analyze::words;

use crate::java_names::TypeRef;
use crate::types::RUNTIME;

use yog_script_ids::jvm::HOST_PACKAGE;
use yog_script_ids::system::EVENT;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Class,
    /// A struct: an object copied where it goes (`copy()`).
    Struct,
    /// A Java record: its fields read by accessors (`p.X()`).
    Record,
    Interface,
    /// An enum (`System.Enum`'s): its cases without data its constants,
    /// those with data its subclasses.
    Enum,
    /// A functional interface: its one method `Invoke`.
    Delegate,
}

pub(crate) struct Info {
    pub kind: Kind,
    /// Properties computed on reading: Java methods (`x.Room()`).
    pub computed: HashSet<String>,
    /// The types it inherits and implements, by name and arity.
    pub bases: Vec<TypeRef>,
    /// Whether it's made with arguments (it declares a constructor taking
    /// some): an attribute without one takes what a macro reads (`[Derive(Clone)]`).
    pub takes_args: bool,
    /// An `abstract` class: never made by `new`.
    pub is_abstract: bool,
    /// A record's constructor's parameters, by name, in order: what taking
    /// one apart gives (`let (k, v) = pair`).
    pub record_params: Vec<String>,
    /// A record's own fields, components after its parameters (`with`
    /// makes it of them all).
    pub record_fields: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Index {
    /// Each type by its name and arity: one name, several types (C#'s).
    pub types: HashMap<TypeRef, Info>,
    /// Each enum's cases' fields, by (enum, case).
    pub cases: HashMap<(String, String), Vec<String>>,
    /// The arities each name is declared of (`Action`: 0 to 16).
    arities: HashMap<String, BTreeSet<usize>>,
    /// The library's types' Java packages, by name.
    packages: HashMap<String, String>,
    /// The namespace the declarations being walked are in, and whether
    /// they're the library's.
    namespace: Vec<String>,
    library: bool,
    /// Walking another source of the project: its Java class, which its
    /// types are nested in.
    elsewhere: Option<String>,
    /// The types this compiler writes (a source's, the library's not
    /// written by hand): its generic ones taking their type arguments when made.
    own: HashSet<TypeRef>,
    /// Each type's static methods, by name: a generic own type's take its
    /// type arguments (`$typeT`) as a generic method its own.
    statics: HashSet<(TypeRef, String)>,
    /// Each type's static fields (not its constants), by name: a generic
    /// own type's are one set per list of its arguments.
    static_fields: HashSet<(TypeRef, String)>,
    /// The units the source declares (`unit Energy;`), beside the game's.
    units: HashSet<String>,
    /// Each `event`, by its type's name (the file's or a mod's: none) and
    /// its own: its bus address when it's `[Event("…")]`'s.
    events: HashMap<(String, String), Option<String>>,
    /// The `[Host]` types: built-in types' members' companions.
    hosts: HashSet<String>,
    /// The `[Intrinsic]` types: the runtime's, written by hand.
    intrinsics: HashSet<String>,
    /// Each type's namespace, as written (`System.Collections.Generic`).
    namespaces: HashMap<String, String>,
    /// Each type's constructors written in its body, by their parameters
    /// (what a `new` leaving some out is given their defaults from).
    ctors: HashMap<TypeRef, Vec<Vec<yog_script_analyze::ast::Param>>>,
    /// The source's own methods (outside types), by name.
    file_methods: HashMap<String, Vec<yog_script_analyze::ast::Method>>,
    /// Each type's shape, for its methods' Java names.
    shapes: HashMap<crate::java_names::TypeRef, crate::java_names::Shape>,
    /// The `extend` blocks' classes (`extensions.rs`).
    pub(crate) extensions: Vec<crate::extensions::Extension>,
    /// Each record's constructor's parameters' types, as written, in order
    /// (what saving one needs of its parts: `saved.rs`).
    record_types: HashMap<String, Vec<yog_script_analyze::ast::Type>>,
    /// Each enum's cases' fields' types, by (enum, case), as written.
    case_types: HashMap<(String, String), Vec<yog_script_analyze::ast::Type>>,
}

impl Index {
    /// The types of the library and of `decls`.
    pub fn collect(decls: &[Decl]) -> Self {
        Self::collect_project(decls, &[])
    }

    /// The types of the library, of the project's other sources (`others`:
    /// each its Java class, in full, and its declarations) and of `decls`.
    pub fn collect_project(decls: &[Decl], others: &[(String, &[Decl])]) -> Self {
        let mut index = Index {
            library: true,
            ..Index::default()
        };
        index.walk(&yog_script_analyze::system::DECLS);
        index.library = false;
        for (class, other) in others {
            index.elsewhere = Some(class.clone());
            index.namespace.clear();
            index.walk(other);
        }
        index.elsewhere = None;
        index.namespace.clear();
        index.walk(decls);
        index
    }

    fn walk(&mut self, decls: &[Decl]) {
        for d in decls {
            match &d.kind {
                DeclKind::Namespace { path, body: None } => {
                    self.namespace = path.iter().map(|n| n.text.clone()).collect();
                }
                DeclKind::Namespace {
                    path,
                    body: Some(body),
                } => {
                    let outer = self.namespace.clone();
                    self.namespace.extend(path.iter().map(|n| n.text.clone()));
                    self.walk(body);
                    self.namespace = outer;
                }
                DeclKind::Delegate(m) => {
                    self.declared(&m.name.text, arity(&m.generics));
                    let info = Info {
                        kind: Kind::Delegate,
                        computed: HashSet::new(),
                        bases: Vec::new(),
                        takes_args: false,
                        is_abstract: false,
                        record_params: Vec::new(),
                        record_fields: Vec::new(),
                    };
                    self.types
                        .insert((m.name.text.clone(), arity(&m.generics)), info);
                }
                DeclKind::Type { .. } => self.type_decl(d),
                DeclKind::Mod { name, body } => self.mod_decl(&name.text, body),
                DeclKind::Content { .. } => self.content_decl(d),
                DeclKind::Enum { .. } => self.enum_decl(d),
                DeclKind::Unit { name, .. } => {
                    self.units.insert(name.text.clone());
                }
                DeclKind::Method(m) if !self.library && self.elsewhere.is_none() => {
                    self.file_methods
                        .entry(m.name.text.clone())
                        .or_default()
                        .push(m.clone());
                }
                DeclKind::Event { name, .. } => {
                    self.events
                        .insert((String::new(), name.text.clone()), attribute_text(d, EVENT));
                }
                DeclKind::Extend { ty, header, body } => {
                    let elsewhere = self.elsewhere.clone();
                    self.note_extension(ty, header, body, elsewhere.as_deref());
                }
                kind => self.walk(kind.members()),
            }
        }
    }

    /// Class `name` of the source's, of no type parameters, declared.
    pub(crate) fn declared_type(&mut self, name: &str) {
        self.declared(name, 0);
    }

    /// Type `key`'s shape, of its `header` and `body`.
    pub(crate) fn note_shape(
        &mut self,
        key: TypeRef,
        header: &yog_script_analyze::ast::TypeHeader,
        body: &[Decl],
    ) {
        self.shapes
            .insert(key, crate::java_names::shape_of(header, body));
    }

    /// Type `of`'s events (their addresses) and static methods, from its `body`.
    fn body_members(&mut self, of: &TypeRef, body: &[Decl]) {
        for m in body {
            if let DeclKind::Method(method) = &m.kind
                && m.has(yog_script_analyze::ast::Modifier::Static)
            {
                self.statics.insert((of.clone(), method.name.text.clone()));
            }
            if let DeclKind::Field(f) = &m.kind
                && m.has(yog_script_analyze::ast::Modifier::Static)
            {
                self.static_fields.insert((of.clone(), f.name.text.clone()));
            }
            if let DeclKind::Event { name: e, .. } = &m.kind {
                self.events
                    .insert((of.0.clone(), e.text.clone()), attribute_text(m, EVENT));
            }
        }
    }

    /// Mods are actual authored class owners, not file-level methods.
    /// Index them even in other project files, overriding a same-named
    /// bundled type when the analyzer resolves the authored owner.
    fn mod_decl(&mut self, name: &str, body: &[Decl]) {
        self.declared(name, 0);
        if !self.library {
            self.intrinsics.remove(name);
            self.hosts.remove(name);
        }
        let key = (name.to_owned(), 0);
        self.body_members(&key, body);
        self.note_shape(key.clone(), &Default::default(), body);
        self.nested_types(name, body);
        self.note_ctors(&key, body);
        self.types.insert(
            key,
            Info {
                kind: Kind::Class,
                computed: computed(body),
                bases: Vec::new(),
                takes_args: body.iter().any(
                    |member| matches!(&member.kind, DeclKind::Ctor(c) if !c.params.is_empty()),
                ),
                is_abstract: false,
                record_params: Vec::new(),
                record_fields: own_fields(body),
            },
        );
    }

    /// A class, struct, record or interface.
    fn type_decl(&mut self, d: &Decl) {
        let DeclKind::Type {
            word,
            name,
            value,
            body,
            header,
            ..
        } = &d.kind
        else {
            return;
        };
        self.declared(&name.text, arity(&header.generics));
        self.body_members(&(name.text.clone(), arity(&header.generics)), body);
        self.shapes.insert(
            (name.text.clone(), arity(&header.generics)),
            crate::java_names::shape_of(header, body),
        );
        self.nested_types(&name.text, body);
        self.note_ctors(&(name.text.clone(), arity(&header.generics)), body);
        if self.library && crate::library::is_intrinsic(d) {
            self.intrinsics.insert(name.text.clone());
        } else if self.library && name.text != yog_script_ids::system::VALUE_TUPLE {
            // Written by this compiler too: made with its type arguments as
            // a source's own are (`typeof(T)` in its constructor). A tuple's
            // are its items' own, made by `tuples.rs`.
            self.own
                .insert((name.text.clone(), arity(&header.generics)));
        }
        if self.library && crate::library::is_host(d) {
            // Apart, so it doesn't hide Java's of its name (`String`) in
            // the runtime's package.
            self.packages
                .insert(name.text.clone(), format!("{RUNTIME}.{HOST_PACKAGE}"));
            self.hosts.insert(name.text.clone());
        }
        let kind = if word.text == words::record::WORD.text {
            Kind::Record
        } else if word.text == words::interface::WORD.text {
            Kind::Interface
        } else if *value {
            Kind::Struct
        } else {
            Kind::Class
        };
        // An interface's properties, and a hand-written type's, are its
        // methods in Java.
        let computed = if kind == Kind::Interface || crate::library::is_intrinsic(d) {
            properties(body)
        } else {
            computed(body)
        };
        let bases = header.bases.iter().filter_map(base_name).collect();
        let takes_args = header.ctor.as_ref().is_some_and(|p| !p.is_empty())
            || body
                .iter()
                .any(|m| matches!(&m.kind, DeclKind::Ctor(c) if !c.params.is_empty()));
        if kind == Kind::Record {
            let types = header.ctor.iter().flatten().map(|p| p.ty.clone()).collect();
            self.record_types.insert(name.text.clone(), types);
        }
        let info = Info {
            kind,
            computed,
            bases,
            takes_args,
            is_abstract: d.has(yog_script_analyze::ast::Modifier::Abstract),
            record_params: header
                .ctor
                .iter()
                .flatten()
                .map(|p| p.name.text.clone())
                .collect(),
            record_fields: own_fields(body),
        };
        self.types
            .insert((name.text.clone(), arity(&header.generics)), info);
    }

    /// Content of a kind with an object (`block Lamp { … }`): a class of
    /// its kind's object (`BlockObject`), its events among its members.
    fn content_decl(&mut self, d: &Decl) {
        let DeclKind::Content {
            kind,
            name,
            header,
            body,
        } = &d.kind
        else {
            return;
        };
        let Some(base) = yog_script_analyze::content_base(&kind.text) else {
            return;
        };
        self.declared(&name.text, 0);
        for m in body {
            if let DeclKind::Event { name: e, .. } = &m.kind {
                self.events.insert(
                    (name.text.clone(), e.text.clone()),
                    attribute_text(m, EVENT),
                );
            }
        }
        self.shapes.insert(
            (name.text.clone(), 0),
            crate::java_names::shape_of(header, body),
        );
        let info = Info {
            kind: Kind::Class,
            computed: computed(body),
            bases: vec![(base.to_string(), 0)],
            takes_args: false,
            is_abstract: false,
            record_params: Vec::new(),
            record_fields: Vec::new(),
        };
        self.types.insert((name.text.clone(), 0), info);
    }

    /// An enum: its cases' fields, whether any case holds data.
    fn enum_decl(&mut self, d: &Decl) {
        let DeclKind::Enum {
            name,
            variants,
            body,
            generics,
            ..
        } = &d.kind
        else {
            return;
        };
        self.declared(&name.text, arity(generics));
        for v in variants {
            let fields = v.fields.iter().map(|f| f.name.text.clone()).collect();
            let key = (name.text.clone(), v.name.text.clone());
            self.case_types
                .insert(key.clone(), v.fields.iter().map(|f| f.ty.clone()).collect());
            self.cases.insert(key, fields);
        }
        let info = Info {
            kind: Kind::Enum,
            computed: computed(body),
            bases: Vec::new(),
            takes_args: false,
            is_abstract: false,
            record_params: Vec::new(),
            record_fields: Vec::new(),
        };
        self.types
            .insert((name.text.clone(), arity(generics)), info);
    }

    /// Case `case`'s fields' names (of enum `of`, or whichever has it).
    pub fn case_fields(&self, of: Option<&str>, case: &str) -> Vec<String> {
        let of = of
            .map(str::to_string)
            .or_else(|| self.enum_of(case))
            .unwrap_or_default();
        self.cases
            .get(&(of, case.to_string()))
            .cloned()
            .unwrap_or_default()
    }

    /// The enum a case named `case` is of.
    pub fn enum_of(&self, case: &str) -> Option<String> {
        self.cases
            .keys()
            .find(|(_, c)| c == case)
            .map(|(o, _)| o.clone())
    }

    /// Type `name` of `arity` declared here: its arity noted, and its
    /// package when it's the library's.
    fn declared(&mut self, name: &str, arity: usize) {
        if !self.library {
            self.own.insert((name.to_string(), arity));
        }
        self.namespaces.insert(
            name.to_string(),
            self.namespace.join(yog_script_ids::system::NAMESPACE_SEP),
        );
        self.arities
            .entry(name.to_string())
            .or_default()
            .insert(arity);
        if self.library {
            let java_package = if name == yog_script_ids::system::DATA_VALUE
                && self
                    .namespace
                    .iter()
                    .map(String::as_str)
                    .eq(yog_script_ids::system::DATA)
            {
                "dev.yog.data".into()
            } else {
                package(&self.namespace)
            };
            self.packages.insert(name.to_string(), java_package);
        } else if let Some(class) = &self.elsewhere {
            self.packages.insert(name.to_string(), class.clone());
        } else {
            // The source's own type hides the library's of its name, as C#'s.
            self.packages.remove(name);
        }
    }

    /// Where type `name` of `arity` is in Java: the library's at its
    /// package, the source's nested in its class, another source's in that
    /// one's; a name several arities
    /// share told apart as the CLR does, by its arity (`Action2`), the
    /// one of none keeping its name.
    pub fn place(&self, name: &str, arity: usize) -> String {
        let shared = self.arities.get(name).is_some_and(|a| a.len() > 1);
        let simple = if shared && arity > 0 {
            format!("{name}{arity}")
        } else {
            name.to_string()
        };
        match self.packages.get(name) {
            Some(package) => format!("{package}.{simple}"),
            None => simple,
        }
    }

    /// Where type `name` is, named without its arguments (`Math.Max`): the
    /// one of the fewest.
    pub fn place_named(&self, name: &str) -> String {
        let (name, arity) = self.named(name);
        self.place(&name, arity)
    }

    /// Where built-in type `t`'s members' companion is (`string`'s), if
    /// the library has one.
    pub fn host(&self, t: &yog_script_analyze::Type) -> Option<String> {
        use yog_script_analyze::Type::{Content, Own, Tag};
        use yog_script_ids::system::{CONTENT_ID, TAG_ID};
        // An `ItemId`, a tag's id, a `ContentId<T>`: `ContentId<TSelf>`'s.
        if matches!(t.non_null(), Content(_) | Tag(_))
            || matches!(t.non_null(), Own(n, _) if n == CONTENT_ID || n == TAG_ID)
        {
            return self
                .hosts
                .contains(CONTENT_ID)
                .then(|| self.place(CONTENT_ID, 1));
        }
        let name = match t.non_null() {
            yog_script_analyze::Type::Array(..) => yog_script_ids::system::ARRAY,
            t => yog_script_analyze::system_name(t)?,
        };
        self.hosts.contains(name).then(|| self.place(name, 0))
    }

    /// Whether `name` of type `of` is read by calling it in what `of`
    /// inherits (an interface's property `of` stores in a field).
    pub fn inherited_call(&self, of: &TypeRef, name: &str) -> bool {
        self.types
            .get(of)
            .is_some_and(|i| i.bases.iter().any(|b| self.called(b, name)))
    }

    /// Type `name`'s shape, if it's one of the library's or the source's.
    /// Type `t`'s body's constructors' parameters noted.
    fn note_ctors(&mut self, t: &TypeRef, body: &[Decl]) {
        let ctors = body
            .iter()
            .filter_map(|m| match &m.kind {
                DeclKind::Ctor(c) => Some(c.params.clone()),
                _ => None,
            })
            .collect();
        self.ctors.insert(t.clone(), ctors);
    }

    /// The types declared in type `outer`'s `body`: placed in its Java class
    /// (`LoggerExternalScopeProvider.Scope`).
    fn nested_types(&mut self, outer: &str, body: &[Decl]) {
        let nested: Vec<&Decl> = body
            .iter()
            .filter(|d| {
                matches!(
                    d.kind,
                    DeclKind::Type { .. } | DeclKind::Enum { .. } | DeclKind::Delegate(_)
                )
            })
            .collect();
        if nested.is_empty() {
            return;
        }
        let place = self.place_named(outer);
        for d in &nested {
            self.walk(std::slice::from_ref(*d));
            if let Some(name) = decl_name(d) {
                self.packages.insert(name, place.clone());
            }
        }
    }

    /// The parameters of method `name` (its `overload`-th of the name) of
    /// type `owner` (none: the source's own).
    pub(crate) fn method_params(
        &self,
        owner: Option<&TypeRef>,
        name: &str,
        overload: usize,
    ) -> Option<&[yog_script_analyze::ast::Param]> {
        let m = match owner {
            Some(o) => self.shape(o)?.method_named(name, overload)?,
            None => self.file_methods.get(name)?.get(overload)?,
        };
        Some(&m.params)
    }

    /// The parameters of type `t`'s body's `index`-th constructor.
    pub(crate) fn ctor_params(
        &self,
        t: &TypeRef,
        index: usize,
    ) -> Option<&[yog_script_analyze::ast::Param]> {
        self.ctors.get(t)?.get(index).map(Vec::as_slice)
    }

    pub(crate) fn shape(
        &self,
        name: &crate::java_names::TypeRef,
    ) -> Option<&crate::java_names::Shape> {
        self.shapes.get(name)
    }
}

/// The text attribute `attr` of `d` is given (`[Event("charge:overloaded")]`).
pub(crate) fn attribute_text(d: &Decl, attr: &str) -> Option<String> {
    let a = d
        .attributes
        .iter()
        .find(|a| a.path.last().is_some_and(|n| n.text == attr))?;
    match &a.args.first()?.value.kind {
        yog_script_analyze::ast::ExprKind::Str(segs) => match segs.as_slice() {
            [yog_script_analyze::ast::StrSeg::Text(t)] => Some(t.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// A type's own fields: neither static nor constant.
fn own_fields(body: &[Decl]) -> Vec<String> {
    use yog_script_analyze::ast::Modifier;
    body.iter()
        .filter(|m| !m.has(Modifier::Static) && !m.has(Modifier::Const))
        .filter_map(|m| match &m.kind {
            DeclKind::Field(f) => Some(f.name.text.clone()),
            _ => None,
        })
        .collect()
}

/// A base as written: its name and arity (`ICollection<T>` is `("ICollection", 1)`).
fn base_name(t: &yog_script_analyze::ast::Type) -> Option<TypeRef> {
    match &t.kind {
        yog_script_analyze::ast::TypeKind::Path { path, args } => {
            path.last().map(|n| (n.text.clone(), args.len()))
        }
        _ => None,
    }
}

/// Every property of a body.
fn properties(body: &[Decl]) -> HashSet<String> {
    body.iter()
        .filter_map(|d| match &d.kind {
            DeclKind::Property { name, .. } => Some(name.text.clone()),
            _ => None,
        })
        .collect()
}

/// A body's computed properties (`T X => …;`, `T X { get => …; }`, an
/// abstract one's overrides').
pub(crate) fn computed(body: &[Decl]) -> HashSet<String> {
    body.iter()
        .filter_map(|d| match &d.kind {
            DeclKind::Property {
                name, accessors, ..
            } if d.has(yog_script_analyze::ast::Modifier::Abstract)
                || accessors.iter().any(|a| {
                    a.private.is_some()
                        || matches!(a.body, Some(MethodBody::Block(_) | MethodBody::Expr(_)))
                }) =>
            {
                Some(name.text.clone())
            }
            _ => None,
        })
        .collect()
}

/// How many type parameters `generics` declare (lifetimes aside).
fn arity(generics: &[yog_script_analyze::ast::Generic]) -> usize {
    generics.iter().filter(|g| !g.lifetime).count()
}

/// The runtime's package a library namespace is at: `System` the
/// runtime's own, each namespace under it a package of its lowercased name
/// (`System.Collections.Generic` → `dev.yog.script.collections.generic`),
/// a Java word escaped as an identifier would be.
fn package(namespace: &[String]) -> String {
    // `System.X` is the runtime's `x`; `Yog.X` its `yog.x`.
    let skip = usize::from(
        namespace
            .first()
            .is_some_and(|n| n == yog_script_ids::system::ROOT),
    );
    std::iter::once(RUNTIME.to_string())
        .chain(namespace.iter().skip(skip).map(|n| {
            <yog_codegen_java::Java as yog_codegen::Identifiers>::ident(&n.to_lowercase())
        }))
        .collect::<Vec<_>>()
        .join(".")
}

/// A type declaration's name.
fn decl_name(d: &Decl) -> Option<String> {
    match &d.kind {
        DeclKind::Type { name, .. } | DeclKind::Enum { name, .. } => Some(name.text.clone()),
        DeclKind::Delegate(m) => Some(m.name.text.clone()),
        _ => None,
    }
}
