//! Member identities for the live-object bus, extracted by the same checker
//! which resolves authored declarations. This is the language contract;
//! actual value/reference codecs are selected separately by the generator.

use std::collections::{BTreeMap, BTreeSet};

use super::{Allowed, Checker, Editor, Type, builtin, check_with_editor, own::TypeKey};
use crate::ast::{self, Decl, DeclKind, Modifier};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectMemberKind {
    Method,
    PropertyGet,
    PropertySet,
    IndexGet,
    IndexSet,
}

/// One callable member of a closed interface, in declared parameter order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectMember {
    /// Closed interface that actually declares this slot, not the receiver view.
    pub declared_by: String,
    pub kind: ObjectMemberKind,
    pub name: String,
    pub parameters: Vec<(String, String)>,
    pub result: String,
}

impl ObjectMember {
    /// A property accessor cannot collide with an authored method.
    pub fn signature(&self) -> String {
        let prefix = match self.kind {
            ObjectMemberKind::Method => "",
            ObjectMemberKind::PropertyGet => "get:",
            ObjectMemberKind::PropertySet => "set:",
            ObjectMemberKind::IndexGet => "index:get:",
            ObjectMemberKind::IndexSet => "index:set:",
        };
        let args = self
            .parameters
            .iter()
            .map(|(_, ty)| ty.as_str())
            .collect::<Vec<_>>();
        format!("{prefix}{}({}):{}", self.name, args.join(","), self.result)
    }

    /// Interface-qualified dispatch identity, independent of inheritance order.
    pub fn dispatch_signature(&self) -> String {
        format!("{}::{}", self.declared_by, self.signature())
    }
}

/// A checked, fully closed interface view, including its inherited members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectInterface {
    pub identity: String,
    pub members: Vec<ObjectMember>,
}

impl ObjectInterface {
    pub fn address(&self, provider: &str, member: &ObjectMember) -> Option<String> {
        if !self.members.contains(member) {
            return None;
        }
        yog_ids::object_method_address(provider, &self.identity, &member.dispatch_signature())
    }
}

pub(super) struct Probe {
    pub interface: Type,
    pub result: Option<Result<ObjectInterface, String>>,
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
        interface: interface.clone(),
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

impl Checker<'_, '_, '_> {
    pub(super) fn object_interface(
        &mut self,
        interface: &Type,
        file: &[Decl],
        others: &[&[Decl]],
    ) -> Result<ObjectInterface> {
        let mut definitions = Declarations::new();
        for decls in std::iter::once(crate::system::DECLS.as_slice())
            .chain(others.iter().copied())
            .chain(std::iter::once(file))
        {
            declarations(decls, Vec::new(), &mut definitions);
        }
        let identity = self.contract_type(interface, &definitions)?;
        let mut members = BTreeMap::new();
        self.collect_object_members(
            interface,
            &definitions,
            &mut members,
            &mut BTreeSet::new(),
            &mut Vec::new(),
        )?;
        Ok(ObjectInterface {
            identity,
            members: members.into_values().collect(),
        })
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
        match ty {
            Type::Own(name, args) => {
                let decl = self.contract_decl(name, args.len(), defs)?;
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
                        .map(|t| self.contract_type(t, defs))
                        .collect::<Result<Vec<_>>>()?;
                    id.push('<');
                    id.push_str(&args.join(","));
                    id.push('>');
                }
                Ok(id)
            }
            Type::Nullable(inner) => Ok(format!("{}?", self.contract_type(inner, defs)?)),
            Type::Array(inner, rank) if *rank > 0 => Ok(format!(
                "{}[{}]",
                self.contract_type(inner, defs)?,
                ",".repeat(rank - 1)
            )),
            Type::Tuple(items, _) => {
                let items = items
                    .iter()
                    .map(|t| self.contract_type(t, defs))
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
        members: &mut BTreeMap<(String, String), ObjectMember>,
        seen: &mut BTreeSet<String>,
        active: &mut Vec<TypeKey>,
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
        for declaration in body {
            let entries = self.in_context(&context, |c| {
                c.object_members_of(declaration, &identity, defs)
            })?;
            for member in entries {
                let slot = (member.signature(), member.declared_by.clone());
                if members.insert(slot, member).is_some() {
                    return Err(format!("duplicate member slot in {identity}"));
                }
            }
        }
        let bound = self.bound_of(name, args);
        let bases = self.bases.get(&key).cloned().unwrap_or_default();
        for base in bases {
            self.collect_object_members(&base.substitute(&bound), defs, members, seen, active)?;
        }
        active.pop();
        Ok(())
    }

    fn object_members_of(
        &mut self,
        decl: &Decl,
        declared_by: &str,
        defs: &Declarations<'_>,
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
                let ty = self.contract_type(&ty, defs)?;
                let mut members = Vec::new();
                if value.is_some() && accessors.is_empty() {
                    members.push(ObjectMember {
                        declared_by: declared_by.to_owned(),
                        kind: ObjectMemberKind::PropertyGet,
                        name: name.text.clone(),
                        parameters: Vec::new(),
                        result: ty.clone(),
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
                        members.push(self.object_method(m, kind, declared_by, defs)?);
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
    ) -> Result<ObjectMember> {
        if !m.generics.is_empty()
            || m.params
                .iter()
                .any(|p| p.pass.is_some() || p.params || p.extension || !exact_written_type(&p.ty))
            || m.ret.as_ref().is_some_and(|ty| !exact_written_type(ty))
        {
            return Err(format!("open generic or non-value member {}", m.name.text));
        }
        let (params, result) = self.signature_types(m);
        let parameters = m
            .params
            .iter()
            .zip(params)
            .map(|(p, ty)| Ok((p.name.text.clone(), self.contract_type(&ty, defs)?)))
            .collect::<Result<Vec<_>>>()?;
        let result = self.contract_type(&result, defs)?;
        Ok(ObjectMember {
            declared_by: declared_by.to_owned(),
            kind,
            name: m.name.text.clone(),
            parameters,
            result,
        })
    }
}

#[cfg(test)]
mod tests;
