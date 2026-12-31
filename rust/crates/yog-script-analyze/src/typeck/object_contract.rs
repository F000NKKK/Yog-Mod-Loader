//! Member identities for the live-object bus, extracted by the same checker
//! which resolves authored declarations. This is the language contract;
//! actual value/reference codecs are selected separately by the generator.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    Allowed, Checker, Editor, InterfaceMethodSlot, Type, builtin, check_with_editor, own::TypeKey,
};
use crate::ast::{self, Decl, DeclKind, Modifier};

pub use yog_event::bus::{
    ObjectInterface, ObjectInterfaceTemplate, ObjectMember, ObjectMemberKind,
    ObjectMethodDeclaration, ObjectPass, ObjectTypeParameter, ObjectVariance,
};

enum Query {
    Closed(Type),
    Identity(ast::Type),
    MethodSlots(ast::Type),
    ClassSlots(String),
    Template { name: String, arity: usize },
}

enum Checked {
    Closed(ObjectInterface),
    MethodSlots(ObjectInterfaceSlots),
    ClassSlots(ObjectClassSlots),
    Template(ObjectInterfaceTemplate),
}

pub(super) struct Probe {
    query: Query,
    result: Option<Result<Checked>>,
}

impl Probe {
    pub(super) fn finish(
        &mut self,
        checker: &mut Checker<'_, '_, '_>,
        file: &[Decl],
        others: &[&[Decl]],
    ) {
        self.result = Some(match &self.query {
            Query::Closed(interface) => checker
                .object_interface(interface, file, others)
                .map(Checked::Closed),
            Query::Identity(written) => {
                let interface = checker.type_of(written);
                checker
                    .object_interface(&interface, file, others)
                    .map(Checked::Closed)
            }
            Query::MethodSlots(written) => {
                let interface = checker.type_of(written);
                checker
                    .object_interface_slots(&interface, file, others)
                    .map(Checked::MethodSlots)
            }
            Query::ClassSlots(name) => checker
                .object_class_slots(name, file, others)
                .map(Checked::ClassSlots),
            Query::Template { name, arity } => checker
                .object_template(name, *arity, file, others)
                .map(Checked::Template),
        });
    }
}

/// Read a closed interface using the existing project type checker, not
/// the display spellings of source types. No effect on regular checking.
/// Unresolved, ambiguous or currently unsupported declarations are refused
/// rather than emitting an incorrect member address.
pub fn describe_object_interface(
    name: &str,
    source: &str,
    file: &ast::File,
    others: &[&[Decl]],
    interface: &Type,
) -> Result<ObjectInterface, String> {
    match describe(name, source, file, others, Query::Closed(interface.clone()))? {
        Checked::Closed(value) => Ok(value),
        _ => Err("expected closed object contract".into()),
    }
}

/// Resolve a canonical closed identity supplied by a dependency, using the
/// language's parser and checker (including generic constraints). A short
/// alias, a non-interface, or a different spelling is not a wire identity.
pub fn describe_object_interface_identity(
    identity: &str,
    others: &[&[Decl]],
) -> Result<ObjectInterface, String> {
    let (written, file) = parse_identity(identity)?;
    let Checked::Closed(value) = describe(
        "<object-contract>",
        identity,
        &file,
        others,
        Query::Identity(written),
    )?
    else {
        return Err("expected closed object contract".into());
    };
    if value.identity != identity {
        return Err(format!(
            "non-canonical object interface identity: {identity}"
        ));
    }
    Ok(value)
}

/// The exact compiler declaration and its closed implementation slot.
/// The canonical wire member remains alongside both, so a generator cannot
/// accidentally pair a sorted metadata member with a source-order ordinal.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectMethodSlot {
    pub member: ObjectMember,
    pub declaration: InterfaceMethodSlot,
    pub closed: InterfaceMethodSlot,
    pub readonly: bool,
}

/// Method-only binding information for a checked closed authored interface.
/// Accessors and library interfaces still have metadata, but cannot yet be
/// emitted as native method bindings through this projection.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectInterfaceSlots {
    pub identity: String,
    /// Checked closed receiver, including marker interfaces without methods.
    pub receiver: Type,
    /// The exact closed receiver and its complete inherited interface lineage.
    pub lineage: BTreeSet<String>,
    pub methods: Vec<ObjectMethodSlot>,
}

/// Project a canonical closed interface into its checked method slots.
/// This uses the same canonicalization and inheritance walk as metadata.
pub fn describe_object_interface_slots(
    identity: &str,
    others: &[&[Decl]],
) -> Result<ObjectInterfaceSlots, String> {
    let (written, file) = parse_identity(identity)?;
    let Checked::MethodSlots(value) = describe(
        "<object-contract>",
        identity,
        &file,
        others,
        Query::MethodSlots(written),
    )?
    else {
        return Err("expected checked object slots".into());
    };
    if value.identity != identity {
        return Err(format!(
            "non-canonical object interface identity: {identity}"
        ));
    }
    Ok(value)
}

/// A concrete implementation's complete closed method views. Each module
/// can generate one binding table for the instance, not one object per view.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectClassSlots {
    pub identity: String,
    pub views: Vec<ObjectInterfaceSlots>,
    /// Implemented interfaces and the transitive declaration dependencies
    /// mentioned by their signatures. Only `views` grants receiver authority.
    pub templates: Vec<ObjectInterfaceTemplate>,
}

/// Project all implemented views of a checked authored class. The class
/// must be in the current source, not a declaration supplied by a package.
/// Class inheritance is not yet a supported native implementation shape.
pub fn describe_object_class_slots(
    name: &str,
    source: &str,
    file: &ast::File,
    others: &[&[Decl]],
    class_name: &str,
) -> Result<ObjectClassSlots, String> {
    match describe(
        name,
        source,
        file,
        others,
        Query::ClassSlots(class_name.to_owned()),
    )? {
        Checked::ClassSlots(value) => Ok(value),
        _ => Err("expected checked object class".into()),
    }
}

fn parse_identity(identity: &str) -> Result<(ast::Type, ast::File)> {
    let name = "<object-contract>";
    let mut report = yog_analysis::Report::new(name, identity);
    let tokens = crate::lexer::lex(identity, &mut report);
    let mut parser = crate::parser::Parser::new(&tokens, &mut report, false);
    let written = parser
        .ty()
        .map_err(|_| "invalid object interface identity")?;
    if *parser.tok() != crate::token::Tok::Eof
        || !report.out.is_empty()
        || !exact_written_type(&written)
    {
        return Err("invalid object interface identity".into());
    }
    Ok((written, crate::parse(name, "").file))
}

/// Read the actual open interface declaration, not a reconstruction from
/// closed dispatch signatures. Generic arguments in the template are represented
/// by positional tokens `$0`, `$1`, etc.; they never form a wire address.
pub fn describe_object_interface_template(
    name: &str,
    source: &str,
    file: &ast::File,
    others: &[&[Decl]],
    interface_name: &str,
    generic_arity: usize,
) -> Result<ObjectInterfaceTemplate, String> {
    match describe(
        name,
        source,
        file,
        others,
        Query::Template {
            name: interface_name.to_owned(),
            arity: generic_arity,
        },
    )? {
        Checked::Template(value) => Ok(value),
        _ => Err("expected open object contract".into()),
    }
}

fn describe(
    name: &str,
    source: &str,
    file: &ast::File,
    others: &[&[Decl]],
    query: Query,
) -> Result<Checked> {
    // Alias expansion must not erase a passing mode before canonicalization.
    if std::iter::once(file.decls.as_slice())
        .chain(others.iter().copied())
        .any(|decls| {
            super::names::Directives::collect(decls)
                .aliases
                .values()
                .any(|ty| !exact_written_type(ty))
        })
    {
        return Err("object contract contains unsupported alias passing modes".into());
    }
    let mut report = yog_analysis::Report::new(name, source);
    let mut probe = Probe {
        query,
        result: None,
    };
    check_with_editor(
        file,
        Allowed {
            nanites: false,
            to_server: false,
            content: None,
        },
        (None, others),
        &mut report,
        Editor::ObjectContract(&mut probe),
    );
    if let Some(error) = report
        .out
        .iter()
        .find(|d| d.severity == substrate_data::Severity::Error)
    {
        return Err(format!("invalid interface source: {}", error.message));
    }
    probe
        .result
        .ok_or_else(|| "interface was not checked".to_owned())?
}

type Result<T, E = String> = std::result::Result<T, E>;

/// Unlike the checker's historic flat name index, validate the original
/// namespace and ambiguity before assigning a public stable identity.
struct Declaration<'a> {
    namespace: Vec<String>,
    decl: &'a Decl,
}

type Declarations<'a> = BTreeMap<(String, usize), Vec<Declaration<'a>>>;

type TemplateKeys = BTreeSet<(String, usize)>;

/// Collect dependencies from the same checked types used to write the
/// contract. Only interfaces become templates; a reference is not a view.
struct ContractScope<'a> {
    open: BTreeSet<String>,
    references: &'a mut TemplateKeys,
}

impl<'a> ContractScope<'a> {
    fn closed(references: &'a mut TemplateKeys) -> Self {
        Self {
            open: BTreeSet::new(),
            references,
        }
    }
}
type CollectedMembers = BTreeMap<(String, String), CollectedMember>;

struct CollectedMember {
    member: ObjectMember,
    slots: Option<(InterfaceMethodSlot, InterfaceMethodSlot)>,
    readonly: bool,
}

fn nominal_segment(name: &str) -> String {
    if crate::spelling::is_keyword(name) {
        format!("@{name}")
    } else {
        name.to_owned()
    }
}

fn exact_written_type(ty: &ast::Type) -> bool {
    match &ty.kind {
        ast::TypeKind::Path { args, .. } => args.iter().all(exact_written_type),
        ast::TypeKind::Array { item, .. } | ast::TypeKind::Nullable(item) => {
            exact_written_type(item)
        }
        ast::TypeKind::Tuple(items) => items.iter().all(|(item, _)| exact_written_type(item)),
        ast::TypeKind::Both(_) | ast::TypeKind::Borrow { .. } | ast::TypeKind::Lifetime(_) => false,
    }
}

fn declarations<'a>(source: &'a [Decl], namespace: Vec<String>, out: &mut Declarations<'a>) {
    let mut ns = namespace;
    for decl in source {
        let (name, generics) = match &decl.kind {
            DeclKind::Namespace { path, body } => {
                let path = path.iter().map(|n| n.text.clone()).collect::<Vec<_>>();
                if let Some(body) = body {
                    declarations(body, [ns.clone(), path].concat(), out);
                } else {
                    ns = path;
                }
                continue;
            }
            DeclKind::Type { name, header, .. } => (name, &header.generics),
            DeclKind::Enum { name, generics, .. } => (name, generics),
            _ => continue,
        };
        let arity = generics.iter().filter(|g| !g.lifetime).count();
        out.entry((name.text.clone(), arity))
            .or_default()
            .push(Declaration {
                namespace: ns.clone(),
                decl,
            });
    }
}

fn current_declaration(source: &[Decl], expected: &Decl) -> bool {
    source.iter().any(|decl| {
        std::ptr::eq(decl, expected) || current_declaration(decl.kind.members(), expected)
    })
}

fn contract_definitions<'a>(file: &'a [Decl], others: &[&'a [Decl]]) -> Declarations<'a> {
    let mut definitions = Declarations::new();
    for decls in std::iter::once(crate::system::DECLS.as_slice())
        .chain(others.iter().copied())
        .chain(std::iter::once(file))
    {
        declarations(decls, Vec::new(), &mut definitions);
    }
    definitions
}

impl Checker<'_, '_, '_> {
    fn object_interface(
        &mut self,
        interface: &Type,
        file: &[Decl],
        others: &[&[Decl]],
    ) -> Result<ObjectInterface> {
        let definitions = contract_definitions(file, others);
        let identity = self.contract_type(interface, &definitions)?;
        let mut members = BTreeMap::new();
        self.collect_object_members(
            interface,
            &definitions,
            &mut members,
            &mut BTreeSet::new(),
            &mut Vec::new(),
            false,
        )?;
        Ok(ObjectInterface {
            identity,
            members: members.into_values().map(|m| m.member).collect(),
        })
    }

    fn object_interface_slots(
        &mut self,
        interface: &Type,
        file: &[Decl],
        others: &[&[Decl]],
    ) -> Result<ObjectInterfaceSlots> {
        let definitions = contract_definitions(file, others);
        let identity = self.contract_type(interface, &definitions)?;
        let mut members = BTreeMap::new();
        let mut lineage = BTreeSet::new();
        self.collect_object_members(
            interface,
            &definitions,
            &mut members,
            &mut lineage,
            &mut Vec::new(),
            true,
        )?;
        let methods = members
            .into_values()
            .map(|entry| {
                let (declaration, closed) = entry.slots.ok_or_else(|| {
                    format!(
                        "no checked method binding for {}",
                        entry.member.dispatch_signature()
                    )
                })?;
                Ok(ObjectMethodSlot {
                    member: entry.member,
                    declaration,
                    closed,
                    readonly: entry.readonly,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(ObjectInterfaceSlots {
            identity,
            receiver: self.qualified_slot_type(interface),
            lineage,
            methods,
        })
    }

    fn object_class_slots(
        &mut self,
        class: &str,
        file: &[Decl],
        others: &[&[Decl]],
    ) -> Result<ObjectClassSlots> {
        let definitions = contract_definitions(file, others);
        let declaration = self.contract_decl(class, 0, &definitions)?;
        let DeclKind::Type { word, body, .. } = &declaration.decl.kind else {
            return Err("object implementation must be an authored class".into());
        };
        if word.text != crate::words::class::WORD.text
            || declaration.decl.has(Modifier::Abstract)
            || !current_declaration(file, declaration.decl)
        {
            return Err(
                "object implementation must be a concrete class in the current source".into(),
            );
        }
        let instance = (TypeKey::new(class, 0), Vec::new());
        if self
            .implementation_class_chain(instance.clone())
            .is_none_or(|chain| chain.len() != 1)
        {
            return Err("object binding does not yet support class inheritance".into());
        }
        let interfaces = self
            .introduced_interface_instances(&instance)
            .ok_or("missing checked class interface lineage")?;
        let method_count = body
            .iter()
            .filter(|d| matches!(d.kind, DeclKind::Method(_)))
            .count();
        let mut views = Vec::new();
        let mut pending = TemplateKeys::new();
        for (key, arguments) in interfaces {
            let receiver = Type::Own(key.name, arguments);
            self.contract_type_in(
                &receiver,
                &definitions,
                &mut ContractScope::closed(&mut pending),
            )?;
            let view = self.object_interface_slots(&receiver, file, others)?;
            for method in &view.methods {
                if !(0..method_count).any(|index| {
                    self.types.interface_method(class, 0, index) == Some(&method.closed)
                }) {
                    return Err(format!(
                        "missing checked implementation of {}",
                        method.member.dispatch_signature()
                    ));
                }
            }
            views.push(view);
        }
        views.sort_by(|a, b| a.identity.cmp(&b.identity));
        // Traverse open declarations by nominal key, not expanded closed
        // substitutions. Recursive INode<T[]> references therefore terminate.
        let mut visited = TemplateKeys::new();
        let mut templates = Vec::new();
        while let Some((name, arity)) = pending.pop_first() {
            if visited.insert((name.clone(), arity)) {
                templates.push(self.object_template_recording(
                    &name,
                    arity,
                    file,
                    others,
                    &mut pending,
                )?);
            }
        }
        templates.sort_by(|a, b| a.identity.cmp(&b.identity));
        Ok(ObjectClassSlots {
            identity: self.contract_type(&Type::own(class), &definitions)?,
            views,
            templates,
        })
    }

    fn object_template(
        &mut self,
        name: &str,
        arity: usize,
        file: &[Decl],
        others: &[&[Decl]],
    ) -> Result<ObjectInterfaceTemplate> {
        self.object_template_recording(name, arity, file, others, &mut TemplateKeys::new())
    }

    fn object_template_recording(
        &mut self,
        name: &str,
        arity: usize,
        file: &[Decl],
        others: &[&[Decl]],
        references: &mut TemplateKeys,
    ) -> Result<ObjectInterfaceTemplate> {
        let definitions = contract_definitions(file, others);
        let decl = self.contract_decl(name, arity, &definitions)?;
        let DeclKind::Type {
            word, header, body, ..
        } = &decl.decl.kind
        else {
            return Err(format!("{name} is not an interface"));
        };
        if word.text != crate::words::interface::WORD.text {
            return Err(format!("{name} is not an interface"));
        }
        if header.generics.iter().any(|g| g.lifetime)
            || !header.bases.iter().all(exact_written_type)
        {
            return Err("unsupported lifetime or borrowed interface base".into());
        }
        let parameters = (0..arity).map(|i| format!("${i}")).collect::<BTreeSet<_>>();
        let arguments = (0..arity)
            .map(|i| Type::Param(format!("${i}")))
            .collect::<Vec<_>>();
        let interface = Type::Own(name.to_owned(), arguments.clone());
        let mut scope = ContractScope {
            open: parameters,
            references,
        };
        let identity = self.contract_type_in(&interface, &definitions, &mut scope)?;
        let context = self.context_of(name, &arguments);
        let generics = self.in_context(&context, |c| {
            c.object_type_parameters(
                &header.generics,
                &header.constraints,
                &definitions,
                &mut scope,
            )
        })?;
        let key = TypeKey::new(name, arity);
        let bound = self.bound_of(name, &arguments);
        let bases = self
            .bases
            .get(&key)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|base| self.contract_type_in(&base.substitute(&bound), &definitions, &mut scope))
            .collect::<Result<Vec<_>>>()?;
        let mut members = Vec::new();
        let mut signatures = BTreeSet::new();
        for declaration in body {
            let entries = self.in_context(&context, |c| {
                c.object_members_of(declaration, &identity, &definitions, &mut scope, true)
            })?;
            for member in entries {
                if !signatures.insert(member.signature()) {
                    return Err(format!("duplicate member slot in {identity}"));
                }
                members.push(member);
            }
        }
        Ok(ObjectInterfaceTemplate {
            namespace: decl.namespace.clone(),
            name: name.to_owned(),
            identity,
            generics,
            bases,
            members,
        })
    }

    /// Canonicalize bounds in the owning declaration's checked type context.
    /// Both interface and method generics use this path.
    fn object_type_parameters(
        &mut self,
        generics: &[ast::Generic],
        constraints: &[ast::Where],
        defs: &Declarations<'_>,
        scope: &mut ContractScope<'_>,
    ) -> Result<Vec<ObjectTypeParameter>> {
        let mut parameters = generics
            .iter()
            .map(|g| ObjectTypeParameter {
                name: g.name.text.clone(),
                variance: g.variance.map(|v| match v {
                    ast::Variance::In => ObjectVariance::In,
                    ast::Variance::Out => ObjectVariance::Out,
                }),
                constraints: Vec::new(),
            })
            .collect::<Vec<_>>();
        for where_clause in constraints {
            let param = parameters
                .iter_mut()
                .find(|g| g.name == where_clause.name.text)
                .ok_or_else(|| format!("unknown contract generic {}", where_clause.name.text))?;
            for constraint in &where_clause.bounds {
                let bound = match constraint {
                    ast::Constraint::Class => "class".to_owned(),
                    ast::Constraint::Struct => "struct".to_owned(),
                    ast::Constraint::New => "new()".to_owned(),
                    ast::Constraint::Type(ty) if exact_written_type(ty) => {
                        let ty = self.type_of(ty);
                        self.contract_type_in(&ty, defs, scope)?
                    }
                    ast::Constraint::Type(_) => {
                        return Err("unsupported contract constraint".into());
                    }
                };
                param.constraints.push(bound);
            }
        }
        Ok(parameters)
    }

    fn contract_decl<'a>(
        &self,
        name: &str,
        arity: usize,
        defs: &'a Declarations<'a>,
    ) -> Result<&'a Declaration<'a>> {
        let declarations = defs
            .get(&(name.to_owned(), arity))
            .ok_or_else(|| format!("unresolved contract type {name}"))?;
        let [decl] = declarations.as_slice() else {
            return Err(format!("ambiguous contract type {name}"));
        };
        if self
            .own
            .get(name, arity)
            .is_none_or(|o| o.declaration_count != 1)
            || self.ns_of(name) != decl.namespace
        {
            return Err(format!("ambiguous contract namespace {name}"));
        }
        Ok(decl)
    }

    fn contract_type(&self, ty: &Type, defs: &Declarations<'_>) -> Result<String> {
        self.contract_type_in(
            ty,
            defs,
            &mut ContractScope::closed(&mut TemplateKeys::new()),
        )
    }

    fn contract_type_in(
        &self,
        ty: &Type,
        defs: &Declarations<'_>,
        scope: &mut ContractScope<'_>,
    ) -> Result<String> {
        match ty {
            Type::Param(name) if scope.open.contains(name) => Ok(name.clone()),
            Type::Own(name, args) => {
                let decl = self.contract_decl(name, args.len(), defs)?;
                if matches!(&decl.decl.kind, DeclKind::Type { word, .. } if word.text == crate::words::interface::WORD.text)
                {
                    scope.references.insert((name.clone(), args.len()));
                }
                let mut id = decl
                    .namespace
                    .iter()
                    .map(|n| nominal_segment(n))
                    .collect::<Vec<_>>()
                    .join(".");
                if !id.is_empty() {
                    id.push('.');
                }
                id.push_str(&nominal_segment(name));
                if !args.is_empty() {
                    let args = args
                        .iter()
                        .map(|t| self.contract_type_in(t, defs, scope))
                        .collect::<Result<Vec<_>>>()?;
                    id.push('<');
                    id.push_str(&args.join(","));
                    id.push('>');
                }
                Ok(id)
            }
            Type::Nullable(inner) => Ok(format!("{}?", self.contract_type_in(inner, defs, scope)?)),
            // The language writes array ranks outermost first. Writing
            // inner-first would reconstruct a different mixed-rank type in
            // generated declarations and select the wrong closed view.
            Type::Array(..) => {
                let mut item = ty;
                let mut ranks = String::new();
                while let Type::Array(inner, rank) = item {
                    if *rank == 0 {
                        return Err("invalid contract array rank".into());
                    }
                    ranks.push_str(&format!("[{}]", ",".repeat(rank - 1)));
                    item = inner;
                }
                Ok(format!(
                    "{}{ranks}",
                    self.contract_type_in(item, defs, scope)?
                ))
            }
            Type::Tuple(items, _) => {
                let items = items
                    .iter()
                    .map(|t| self.contract_type_in(t, defs, scope))
                    .collect::<Result<Vec<_>>>()?;
                Ok(format!("({})", items.join(",")))
            }
            Type::Object | Type::Dynamic | Type::Null => Err(format!("open contract type {ty}")),
            _ => builtin::word(ty)
                .map(str::to_owned)
                .ok_or_else(|| format!("unsupported or open contract type {ty}")),
        }
    }

    fn collect_object_members(
        &mut self,
        ty: &Type,
        defs: &Declarations<'_>,
        members: &mut CollectedMembers,
        seen: &mut BTreeSet<String>,
        active: &mut Vec<TypeKey>,
        project_slots: bool,
    ) -> Result<()> {
        let Type::Own(name, args) = ty else {
            return Err("an object view must be an interface".into());
        };
        let key = TypeKey::new(name, args.len());
        let identity = self.contract_type(ty, defs)?;
        if active.contains(&key) {
            return Err(format!("recursive interface inheritance {identity}"));
        }
        if !seen.insert(identity.clone()) {
            return Ok(());
        }
        let decl = self.contract_decl(name, args.len(), defs)?;
        let DeclKind::Type {
            word, body, header, ..
        } = &decl.decl.kind
        else {
            return Err(format!("{name} is not an interface"));
        };
        if word.text != crate::words::interface::WORD.text {
            return Err(format!("{name} is not an interface"));
        }
        if !header.bases.iter().all(exact_written_type) {
            return Err("unsupported borrowed interface base".into());
        }
        active.push(key.clone());
        let context = self.context_of(name, args);
        let mut method_index = 0;
        for declaration in body {
            let entries = self.in_context(&context, |c| {
                c.object_members_of(
                    declaration,
                    &identity,
                    defs,
                    &mut ContractScope::closed(&mut TemplateKeys::new()),
                    false,
                )
            })?;
            let slots = if matches!(declaration.kind, DeclKind::Method(_)) {
                let index = method_index;
                method_index += 1;
                if project_slots && !entries.is_empty() {
                    let qualified = args
                        .iter()
                        .map(|arg| self.qualified_slot_type(arg))
                        .collect::<Vec<_>>();
                    let declaration = self
                        .types
                        .interface_method(name, args.len(), index)
                        .ok_or("missing checked interface method slot")?
                        .clone();
                    let closed = declaration
                        .specialize_owner(&qualified)
                        .ok_or("cannot close checked interface method slot")?;
                    Some((declaration, closed))
                } else {
                    None
                }
            } else {
                None
            };
            for member in entries {
                let slot = (member.signature(), member.declared_by.clone());
                if members
                    .insert(
                        slot,
                        CollectedMember {
                            member,
                            slots: slots.clone(),
                            readonly: declaration.has(Modifier::Readonly),
                        },
                    )
                    .is_some()
                {
                    return Err(format!("duplicate member slot in {identity}"));
                }
            }
        }
        let bound = self.bound_of(name, args);
        let bases = self.bases.get(&key).cloned().unwrap_or_default();
        for base in bases {
            self.collect_object_members(
                &base.substitute(&bound),
                defs,
                members,
                seen,
                active,
                project_slots,
            )?;
        }
        active.pop();
        Ok(())
    }

    fn object_members_of(
        &mut self,
        decl: &Decl,
        declared_by: &str,
        defs: &Declarations<'_>,
        scope: &mut ContractScope<'_>,
        template: bool,
    ) -> Result<Vec<ObjectMember>> {
        if decl.has(Modifier::Private) {
            return Ok(Vec::new());
        }
        if decl.has(Modifier::Static) {
            return Err("static interface members are not live-object calls".into());
        }
        match &decl.kind {
            DeclKind::Method(m) => Ok(vec![self.object_method(
                m,
                ObjectMemberKind::Method,
                declared_by,
                defs,
                scope,
                (decl, template),
            )?]),
            DeclKind::Property {
                ty,
                name,
                accessors,
                explicit: None,
                value,
            } => {
                if !exact_written_type(ty) {
                    return Err("unsupported borrowed property type".into());
                }
                let ty = self.type_of(ty);
                let ty = self.contract_type_in(&ty, defs, scope)?;
                let mut members = Vec::new();
                if value.is_some() && accessors.is_empty() {
                    members.push(ObjectMember {
                        declared_by: declared_by.to_owned(),
                        kind: ObjectMemberKind::PropertyGet,
                        name: name.text.clone(),
                        parameters: Vec::new(),
                        result: ty.clone(),
                        declaration: None,
                    });
                }
                for a in accessors {
                    if a.private.is_some() {
                        continue;
                    }
                    let (kind, parameters, result) = match a.name.text.as_str() {
                        "get" => (ObjectMemberKind::PropertyGet, Vec::new(), ty.clone()),
                        "set" => (
                            ObjectMemberKind::PropertySet,
                            vec![("value".into(), ty.clone())],
                            "void".into(),
                        ),
                        _ => return Err(format!("unsupported accessor {}", a.name.text)),
                    };
                    members.push(ObjectMember {
                        declared_by: declared_by.to_owned(),
                        kind,
                        name: name.text.clone(),
                        parameters,
                        result,
                        declaration: None,
                    });
                }
                Ok(members)
            }
            DeclKind::Indexer(ix) => {
                if ix.accessors.iter().any(|a| a.private.is_some()) {
                    return Err("restricted indexer accessor is not a public contract".into());
                }
                let mut members = Vec::new();
                for (method, kind) in [
                    (ix.getter(), ObjectMemberKind::IndexGet),
                    (ix.setter(), ObjectMemberKind::IndexSet),
                ] {
                    if let Some(m) = method {
                        members.push(self.object_method(
                            m,
                            kind,
                            declared_by,
                            defs,
                            scope,
                            (decl, template),
                        )?);
                    }
                }
                Ok(members)
            }
            _ => Err("unsupported live interface declaration".into()),
        }
    }

    fn object_method(
        &mut self,
        m: &ast::Method,
        kind: ObjectMemberKind,
        declared_by: &str,
        defs: &Declarations<'_>,
        scope: &mut ContractScope<'_>,
        source: (&Decl, bool),
    ) -> Result<ObjectMember> {
        let (decl, template) = source;
        let borrowed = m.params.iter().any(|p| p.pass == Some(ast::Pass::In));
        if m.generics
            .iter()
            .any(|g| g.lifetime || g.variance.is_some())
            || m.params.iter().any(|p| {
                p.extension
                    || p.lifetime.is_some()
                    || !exact_written_type(&p.ty)
                    || (!template && (p.params || p.pass.is_some_and(|pass| pass != ast::Pass::In)))
                    || ((template || borrowed) && p.default.is_some())
            })
            || (!template && !m.generics.is_empty())
            || ((template || borrowed) && m.requires.is_some())
            || (!template
                && borrowed
                && (kind != ObjectMemberKind::Method || decl.has(Modifier::Async)))
            || m.ret.as_ref().is_some_and(|ty| !exact_written_type(ty))
        {
            return Err(format!("open generic or non-value member {}", m.name.text));
        }
        let mut open = scope.open.clone();
        let method_bound = m
            .generics
            .iter()
            .enumerate()
            .map(|(index, g)| {
                let placeholder = format!("${}", scope.open.len() + index);
                open.insert(placeholder.clone());
                (g.name.text.clone(), Type::Param(placeholder))
            })
            .collect::<super::generics::Bound>();
        let mut method_scope = ContractScope {
            open,
            references: scope.references,
        };
        let generics = self.with_types(method_bound.clone(), |c| {
            c.object_type_parameters(&m.generics, &m.constraints, defs, &mut method_scope)
        })?;
        let (params, result) = self.signature_types(m);
        let params = params
            .iter()
            .map(|ty| ty.substitute(&method_bound))
            .collect::<Vec<_>>();
        let result = result.substitute(&method_bound);
        let parameters = m
            .params
            .iter()
            .zip(params)
            .map(|(p, ty)| {
                Ok((
                    p.name.text.clone(),
                    self.contract_type_in(&ty, defs, &mut method_scope)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let result = self.contract_type_in(&result, defs, &mut method_scope)?;
        let declaration = (template || borrowed)
            .then(|| {
                let passes = m
                    .params
                    .iter()
                    .map(|p| {
                        p.pass.map(|pass| match pass {
                            ast::Pass::In => ObjectPass::In,
                            ast::Pass::Ref => ObjectPass::Ref,
                            ast::Pass::Out => ObjectPass::Out,
                            ast::Pass::Move => ObjectPass::Move,
                        })
                    })
                    .collect::<Vec<_>>();
                ObjectMethodDeclaration {
                    generics,
                    passes,
                    variadic: m.params.last().is_some_and(|p| p.params),
                    readonly: decl.has(Modifier::Readonly),
                    asynchronous: decl.has(Modifier::Async),
                }
            })
            .filter(|shape| {
                !shape.generics.is_empty()
                    || shape.passes.iter().any(Option::is_some)
                    || shape.variadic
                    || shape.readonly
                    || shape.asynchronous
            });
        Ok(ObjectMember {
            declared_by: declared_by.to_owned(),
            kind,
            name: m.name.text.clone(),
            parameters,
            result,
            declaration,
        })
    }
}

#[cfg(test)]
mod tests;
