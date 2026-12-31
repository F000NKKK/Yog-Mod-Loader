//! Navigation to authored method implementation slots, using checked signatures.

mod interface_binding;

use std::collections::{HashMap, HashSet};

use super::Checker;
use super::context::Context;
use super::generics::Bound;
use super::model::Type;
use super::own::TypeKey;
use crate::ast::{Decl, DeclKind, Method, Modifier, Pass, TypeKind};
use crate::semantic::{SemanticKind, SymbolSource, TypeDefinition, written_name};
use crate::token::Span;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct MethodMark {
    at: Span,
    target: Span,
    spelling: String,
    origin: SymbolSource,
    owner: TypeKey,
    args: Vec<Type>,
}

struct Member<'a> {
    owner: TypeKey,
    origin: Option<SymbolSource>,
    decl: &'a Decl,
    method: &'a Method,
    ordinal: usize,
}

type Members<'a> = HashMap<TypeKey, Vec<Member<'a>>>;
type Instance = (TypeKey, Vec<Type>);

impl Member<'_> {
    fn same(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.origin == other.origin
            && self.method.name.span == other.method.name.span
    }

    fn virtual_slot(&self) -> bool {
        !self.decl.has(Modifier::Static)
            && !self.decl.has(Modifier::Private)
            && self.method.explicit.is_none()
            && [Modifier::Abstract, Modifier::Virtual, Modifier::Override]
                .into_iter()
                .any(|modifier| self.decl.has(modifier))
    }

    fn implemented(&self) -> bool {
        self.method.body.is_some() && !self.decl.has(Modifier::Abstract)
    }

    fn location(&self) -> Option<TypeDefinition> {
        Some(TypeDefinition {
            source: match self.origin? {
                SymbolSource::Current => None,
                SymbolSource::Other(index) => Some(index),
            },
            span: self.method.name.span,
            spelling: self.method.name.text.clone(),
        })
    }
}

struct Exact {
    params: Vec<Type>,
    passes: Vec<Option<Pass>>,
    generics: usize,
    result: Type,
}

impl Exact {
    fn same_params(&self, other: &Self) -> bool {
        self.params == other.params
            && self.passes == other.passes
            && self.generics == other.generics
    }

    fn same_signature(&self, other: &Self) -> bool {
        self.same_params(other) && self.result == other.result
    }
}

fn owner_args(key: &TypeKey) -> Vec<Type> {
    (0..key.arity)
        .map(|index| Type::Param(format!("$owner{index}")))
        .collect()
}

fn supported_written(ty: &crate::ast::Type) -> bool {
    match &ty.kind {
        TypeKind::Path { args, .. } => args.iter().all(supported_written),
        TypeKind::Array { item, .. } | TypeKind::Nullable(item) => supported_written(item),
        TypeKind::Tuple(items) => items.iter().all(|(item, _)| supported_written(item)),
        TypeKind::Both(_) | TypeKind::Borrow { .. } | TypeKind::Lifetime(_) => false,
    }
}

fn exact_type(ty: &Type, closed: bool) -> bool {
    match ty {
        Type::Unknown | Type::Namespace(_) | Type::Static(..) | Type::Dynamic => false,
        Type::Param(_) => !closed,
        Type::Own(_, args) | Type::Tuple(args, _) => args.iter().all(|ty| exact_type(ty, closed)),
        Type::Array(inner, _) | Type::Nullable(inner) => exact_type(inner, closed),
        Type::Fn(args, result) => {
            args.iter().all(|ty| exact_type(ty, closed)) && exact_type(result, closed)
        }
        _ => true,
    }
}

// OwnTypes still keys by simple name/arity rather than a full namespace key.
fn distinct_types(decls: &[Decl], seen: &mut HashSet<TypeKey>) -> bool {
    let mut distinct = true;
    for decl in decls {
        let written = match &decl.kind {
            DeclKind::Type { name, header, .. }
            | DeclKind::Content { name, header, .. }
            | DeclKind::Component { name, header, .. }
            | DeclKind::Screen { name, header, .. } => Some((name, header.generics.as_slice())),
            DeclKind::Enum { name, generics, .. } => Some((name, generics.as_slice())),
            DeclKind::Delegate(method) => Some((&method.name, method.generics.as_slice())),
            DeclKind::Mod { name, .. } => Some((name, &[][..])),
            _ => None,
        };
        if let Some((name, params)) = written {
            let arity = params.iter().filter(|param| !param.lifetime).count();
            distinct &= seen.insert(TypeKey::new(name.text.clone(), arity));
        }
        distinct &= distinct_types(decl.kind.members(), seen);
    }
    distinct
}

impl Checker<'_, '_, '_> {
    pub(super) fn capture_implementation_call(
        &mut self,
        method: &Method,
        context: &Context,
        at: Span,
        given: &[Type],
    ) {
        if self.types.method_implementation_marks.is_none()
            || !given.iter().all(|ty| exact_type(ty, false))
        {
            return;
        }
        let Some(owner) = &context.owner else { return };
        let Some(origin) = context.method_origin else {
            return;
        };
        let Some((_, declared_origin)) = self.own.declaration(&owner.name, owner.arity) else {
            return;
        };
        if origin != declared_origin {
            return;
        }
        let Some(own) = self.own.of_key(owner) else {
            return;
        };
        let Some(args): Option<Vec<_>> = own
            .generics
            .iter()
            .map(|name| context.bound.get(name).cloned())
            .collect()
        else {
            return;
        };
        if !args.iter().all(|ty| exact_type(ty, true)) {
            return;
        }
        if let Some(marks) = &mut self.types.method_implementation_marks {
            marks.push(MethodMark {
                at,
                target: method.name.span,
                spelling: method.name.text.clone(),
                origin,
                owner: owner.clone(),
                args,
            });
        }
    }

    fn collect_implementation_members<'a>(
        &self,
        decls: &'a [Decl],
        origin: Option<SymbolSource>,
        out: &mut Members<'a>,
    ) {
        for decl in decls {
            if let DeclKind::Type {
                name, header, body, ..
            } = &decl.kind
            {
                let arity = header
                    .generics
                    .iter()
                    .filter(|param| !param.lifetime)
                    .count();
                let owner = TypeKey::new(name.text.clone(), arity);
                let unique = self.own.of_key(&owner).is_some_and(|own| {
                    own.declaration_count == 1 && own.library == origin.is_none()
                });
                if unique
                    && self
                        .own
                        .declaration(&owner.name, owner.arity)
                        .is_none_or(|(target, at)| target.span == name.span && Some(at) == origin)
                {
                    let members = body
                        .iter()
                        .filter_map(|decl| {
                            let DeclKind::Method(method) = &decl.kind else {
                                return None;
                            };
                            Some((decl, method))
                        })
                        .enumerate()
                        .map(|(ordinal, (decl, method))| Member {
                            owner: owner.clone(),
                            origin,
                            decl,
                            method,
                            ordinal,
                        })
                        .collect();
                    out.insert(owner, members);
                }
            }
            self.collect_implementation_members(decl.kind.members(), origin, out);
        }
    }

    fn implementation_signature(&mut self, member: &Member<'_>, args: &[Type]) -> Option<Exact> {
        let method = member.method;
        if !method.constraints.is_empty()
            || method.requires.is_some()
            || method.generics.iter().any(|param| param.lifetime)
            || method
                .params
                .iter()
                .any(|param| param.lifetime.is_some() || !supported_written(&param.ty))
            || !method.ret.as_ref().is_none_or(supported_written)
        {
            return None;
        }
        let context = self.context_of(&member.owner.name, args);
        let sig = self.quietly(|checker| {
            let checked = checker.in_context(&context, |checker| checker.signature(method));
            checker.report.out.is_empty().then_some(checked)
        })?;
        // Owner parameters already use separate synthetic names, so generic
        // method parameters can be compared by position rather than spelling.
        let bound: Bound = sig
            .generics
            .iter()
            .enumerate()
            .map(|(index, name)| (name.clone(), Type::Param(format!("$method{index}"))))
            .collect();
        let params: Vec<_> = sig.params.iter().map(|ty| ty.substitute(&bound)).collect();
        let result = sig.ret.substitute(&bound);
        if !params.iter().all(|ty| exact_type(ty, false)) || !exact_type(&result, false) {
            return None;
        }
        Some(Exact {
            params,
            passes: sig.passes,
            generics: sig.generics.len(),
            result,
        })
    }

    fn implementation_bases(&self, instance: &Instance) -> Option<Vec<Instance>> {
        let (key, args) = instance;
        let bound = self.bound_of(&key.name, args);
        let mut result = Vec::new();
        for base in self.bases.get(key).into_iter().flatten() {
            let typed = base.substitute(&bound);
            if typed == Type::Object {
                continue;
            }
            let Type::Own(name, args) = typed else {
                return None;
            };
            if !args.iter().all(|ty| exact_type(ty, false)) {
                return None;
            }
            let key = TypeKey::new(name, args.len());
            self.own.of_key(&key)?;
            result.push((key, args));
        }
        Some(result)
    }

    fn implementation_interface(&self, key: &TypeKey) -> bool {
        self.own.of_key(key).is_some_and(|own| own.interface)
    }

    pub(in crate::typeck) fn implementation_class_chain(
        &self,
        start: Instance,
    ) -> Option<Vec<Instance>> {
        let mut chain = Vec::new();
        let mut seen = HashSet::new();
        let mut at = start;
        loop {
            if !seen.insert(at.0.clone()) {
                return None;
            }
            let mut bases = self
                .implementation_bases(&at)?
                .into_iter()
                .filter(|(key, _)| !self.implementation_interface(key));
            chain.push(at);
            let Some(base) = bases.next() else {
                return Some(chain);
            };
            if bases.next().is_some() {
                return None;
            }
            at = base;
        }
    }

    // Only interfaces introduced here, including inherited interface edges,
    // not contracts inherited through the class base.
    fn introduced_interfaces(&self, start: &Instance, wanted: &TypeKey) -> Option<Vec<Vec<Type>>> {
        Some(
            self.introduced_interface_instances(start)?
                .into_iter()
                .filter_map(|(key, args)| (key == *wanted).then_some(args))
                .collect(),
        )
    }

    pub(in crate::typeck) fn introduced_interface_instances(
        &self,
        start: &Instance,
    ) -> Option<Vec<Instance>> {
        let mut pending = self
            .implementation_bases(start)?
            .into_iter()
            .filter(|(key, _)| self.implementation_interface(key))
            .map(|instance| (instance, vec![start.0.clone()]))
            .collect::<Vec<_>>();
        let mut visited = Vec::new();
        while let Some((instance, mut path)) = pending.pop() {
            if path.contains(&instance.0) {
                return None;
            }
            if visited.contains(&instance) {
                continue;
            }
            path.push(instance.0.clone());
            pending.extend(
                self.implementation_bases(&instance)?
                    .into_iter()
                    .filter(|(key, _)| self.implementation_interface(key))
                    .map(|base| (base, path.clone())),
            );
            visited.push(instance);
        }
        Some(visited)
    }

    fn explicit_interface(&mut self, member: &Member<'_>, args: &[Type]) -> Option<Type> {
        let written = member.method.explicit.as_ref()?;
        if !supported_written(written) {
            return None;
        }
        let context = self.context_of(&member.owner.name, args);
        self.quietly(|checker| {
            let typed = checker.in_context(&context, |checker| checker.type_of(written));
            (checker.report.out.is_empty() && exact_type(&typed, false)).then_some(typed)
        })
    }

    fn interface_slot<'a, 'b>(
        &mut self,
        index: &'b Members<'a>,
        chain: &[Instance],
        wanted: &Member<'_>,
        instance: &[Type],
    ) -> Option<&'b Member<'a>> {
        self.interface_binding(index, chain)?
            .slots
            .into_iter()
            .find(|slot| slot.declaration.same(wanted) && slot.args == instance)?
            .implementation
    }

    fn overrides_slot(
        &mut self,
        index: &Members<'_>,
        candidate: &Member<'_>,
        roots: &[&Member<'_>],
        closed: Option<&[Type]>,
    ) -> bool {
        if !candidate.decl.has(Modifier::Override)
            || candidate.decl.has(Modifier::New)
            || !candidate.virtual_slot()
        {
            return false;
        }
        let args = owner_args(&candidate.owner);
        let Some(signature) = self.implementation_signature(candidate, &args) else {
            return false;
        };
        let Some(chain) = self.implementation_class_chain((candidate.owner.clone(), args)) else {
            return false;
        };
        for (key, args) in chain.iter().skip(1) {
            let Some(members) = index.get(key) else {
                return false;
            };
            let mut nearest = None;
            for member in members.iter().filter(|member| {
                member.method.explicit.is_none()
                    && member.method.name.text == candidate.method.name.text
            }) {
                let Some(other) = self.implementation_signature(member, args) else {
                    return false;
                };
                if !signature.same_params(&other) {
                    continue;
                }
                if !signature.same_signature(&other) || nearest.replace(member).is_some() {
                    return false;
                }
            }
            let Some(nearest) = nearest else { continue };
            // A new virtual, nonvirtual, or sealed method is another slot.
            if !nearest.virtual_slot() || nearest.decl.has(Modifier::Sealed) {
                return false;
            }
            if roots.iter().any(|root| nearest.same(root)) {
                return closed.is_none_or(|wanted| wanted == args.as_slice());
            }
            if !nearest.decl.has(Modifier::Override) || nearest.decl.has(Modifier::New) {
                return false;
            }
        }
        false
    }

    fn interface_slots<'a, 'b>(
        &mut self,
        index: &'b Members<'a>,
        owner: &TypeKey,
        wanted: &Member<'_>,
        closed: Option<&[Type]>,
    ) -> Option<Vec<&'b Member<'a>>> {
        let chain = self.implementation_class_chain((owner.clone(), owner_args(owner)))?;
        let mut seen = Vec::new();
        let mut slots = Vec::new();
        for (index_in_chain, introduced) in chain.iter().enumerate() {
            for args in self.introduced_interfaces(introduced, &wanted.owner)? {
                if seen.contains(&args) || closed.is_some_and(|closed| closed != args.as_slice()) {
                    continue;
                }
                // Nearest explicit introduction wins for each specialization.
                let slot = self.interface_slot(index, &chain[index_in_chain..], wanted, &args);
                seen.push(args);
                if let Some(slot) = slot
                    && !slots.iter().any(|old: &&Member<'_>| old.same(slot))
                {
                    slots.push(slot);
                }
            }
        }
        Some(slots)
    }

    fn interface_implementations(
        &mut self,
        index: &Members<'_>,
        wanted: &Member<'_>,
        closed: Option<&[Type]>,
    ) -> Vec<TypeDefinition> {
        let mut out = Vec::new();
        for (owner, members) in index {
            if self.implementation_interface(owner) {
                continue;
            }
            let Some(slots) = self.interface_slots(index, owner, wanted, closed) else {
                continue;
            };
            out.extend(
                slots
                    .iter()
                    .filter(|slot| slot.implemented())
                    .filter_map(|slot| slot.location()),
            );
            for member in members.iter().filter(|member| {
                member.method.name.text == wanted.method.name.text && member.implemented()
            }) {
                if self.overrides_slot(index, member, &slots, None) {
                    out.extend(member.location());
                }
            }
        }
        out
    }

    pub(super) fn method_implementations(
        &mut self,
        source: &str,
        offset: usize,
        current: &[Decl],
        others: &[&[Decl]],
    ) -> Option<Vec<TypeDefinition>> {
        let mut index = Members::new();
        self.collect_implementation_members(&crate::system::DECLS, None, &mut index);
        self.collect_implementation_members(current, Some(SymbolSource::Current), &mut index);
        for (source, decls) in others.iter().enumerate() {
            self.collect_implementation_members(
                decls,
                Some(SymbolSource::Other(source)),
                &mut index,
            );
        }
        let contains = |span: Span, spelling: &str| {
            (span.start as usize..span.end as usize).contains(&offset)
                && written_name(source, span, spelling)
        };
        let mut marks = self
            .types
            .method_implementation_marks
            .iter()
            .flatten()
            .filter(|mark| contains(mark.at, &mark.spelling));
        let mark = marks.next().cloned();
        if let Some(first) = &mark
            && marks.any(|other| other != first)
        {
            return Some(Vec::new());
        }
        let mut selected = index.values().flatten().filter(|member| {
            let name = &member.method.name;
            (member.origin == Some(SymbolSource::Current) && contains(name.span, &name.text))
                || mark.as_ref().is_some_and(|mark| {
                    mark.owner == member.owner
                        && mark.target == name.span
                        && Some(mark.origin) == member.origin
                        && mark.spelling == name.text
                })
        });
        let Some(wanted) = selected.next() else {
            let rejected_call =
                self.types
                    .symbol_definitions()
                    .iter()
                    .any(|(at, _, spelling, _, kind)| {
                        *kind == SemanticKind::Method && contains(*at, spelling)
                    });
            return (mark.is_some() || rejected_call).then(Vec::new);
        };
        let closed = mark.as_ref().map(|mark| mark.args.as_slice());
        let mut seen = HashSet::new();
        // Library overloads may share names; only an authored collision is unsafe.
        let _ = distinct_types(&crate::system::DECLS, &mut seen);
        if selected.next().is_some()
            || std::iter::once(current)
                .chain(others.iter().copied())
                .any(|decls| {
                    // The checker does not retain sibling aliases in declaration context.
                    !super::names::Directives::collect(decls).aliases.is_empty()
                        || !distinct_types(decls, &mut seen)
                })
        {
            return Some(Vec::new());
        }
        let mut out = if wanted.decl.has(Modifier::Static) || wanted.method.explicit.is_some() {
            Vec::new()
        } else if self.implementation_interface(&wanted.owner) {
            self.interface_implementations(&index, wanted, closed)
        } else if wanted.virtual_slot() && !wanted.decl.has(Modifier::Sealed) {
            let mut found = Vec::new();
            for member in index.values().flatten().filter(|member| {
                member.method.name.text == wanted.method.name.text && member.implemented()
            }) {
                if self.overrides_slot(&index, member, &[wanted], closed) {
                    found.extend(member.location());
                }
            }
            found
        } else {
            Vec::new()
        };
        out.sort_by_key(|target| (target.source, target.span.start, target.span.end));
        out.dedup();
        Some(out)
    }

    pub(super) fn method_family(
        &mut self,
        source: &str,
        offset: usize,
        current: &[Decl],
        others: &[&[Decl]],
    ) -> Option<Vec<TypeDefinition>> {
        let mut index = Members::new();
        self.collect_implementation_members(&crate::system::DECLS, None, &mut index);
        self.collect_implementation_members(current, Some(SymbolSource::Current), &mut index);
        for (i, decls) in others.iter().enumerate() {
            self.collect_implementation_members(decls, Some(SymbolSource::Other(i)), &mut index);
        }
        let mut seen = HashSet::new();
        let _ = distinct_types(&crate::system::DECLS, &mut seen);
        if std::iter::once(current)
            .chain(others.iter().copied())
            .any(|decls| {
                !super::names::Directives::collect(decls).aliases.is_empty()
                    || !distinct_types(decls, &mut seen)
            })
        {
            return None;
        }
        let mut selected = index.values().flatten().filter(|member| {
            let name = &member.method.name;
            member.origin == Some(SymbolSource::Current)
                && (name.span.start as usize..name.span.end as usize).contains(&offset)
                && written_name(source, name.span, &name.text)
        });
        let wanted = selected.next()?;
        if selected.next().is_some() {
            return None;
        }
        let members: Vec<_> = index
            .values()
            .flatten()
            .filter(|member| {
                // A rename family contains editable authored declarations.
                // Library members still participate in slot binding, but an
                // unrelated library overload must not veto an authored rename.
                member.origin.is_some()
                    && member.method.name.text == wanted.method.name.text
                    && !member.decl.has(Modifier::Static)
            })
            .collect();
        let start = members.iter().position(|m| m.same(wanted))?;
        let links = self.family_links(&index, &members)?;
        self.family_component(&index, &members, &links, start)
    }

    fn family_links(
        &mut self,
        index: &Members<'_>,
        members: &[&Member<'_>],
    ) -> Option<Vec<Vec<usize>>> {
        let mut links = vec![Vec::new(); members.len()];
        for (a, member) in members.iter().enumerate() {
            if member.owner.arity != 0
                || !member.method.generics.is_empty()
                || !member.decl.attributes.is_empty()
                || member.decl.has(Modifier::Extern)
                || member.decl.has(Modifier::Partial)
                || self.implementation_signature(member, &[]).is_none()
            {
                return None;
            }
            if member.decl.has(Modifier::Override) {
                let mut linked = false;
                for (b, base) in members.iter().enumerate() {
                    if a != b && self.overrides_slot(index, member, &[*base], None) {
                        links[a].push(b);
                        links[b].push(a);
                        linked = true;
                    }
                }
                if !linked {
                    return None;
                }
            }
            if self.implementation_interface(&member.owner) {
                for b in self.family_interface_links(index, members, member)? {
                    links[a].push(b);
                    links[b].push(a);
                }
            }
        }
        Some(links)
    }

    fn family_interface_links(
        &mut self,
        index: &Members<'_>,
        members: &[&Member<'_>],
        member: &Member<'_>,
    ) -> Option<Vec<usize>> {
        let mut out = Vec::new();
        for owner in index.keys() {
            if self.implementation_interface(owner)
                || self.own.of_key(owner).is_some_and(|own| own.library)
            {
                continue;
            }
            let chain = self.implementation_class_chain((owner.clone(), owner_args(owner)))?;
            for (i, introduced) in chain.iter().enumerate() {
                let slots = self.introduced_interfaces(introduced, &member.owner)?;
                for args in slots {
                    if !args.is_empty() {
                        return None;
                    }
                    let slot = self.interface_slot(index, &chain[i..], member, &args)?;
                    out.push(members.iter().position(|m| m.same(slot))?);
                }
            }
        }
        Some(out)
    }

    fn family_safe_ancestry(&self, index: &Members<'_>, owner: &TypeKey) -> Option<()> {
        let mut bases = vec![(owner.clone(), Vec::new())];
        let mut seen = HashSet::new();
        while let Some(instance) = bases.pop() {
            if !seen.insert(instance.0.clone()) {
                continue;
            }
            if !index.contains_key(&instance.0)
                || instance.0.arity != 0
                || self.own.of_key(&instance.0).is_some_and(|own| own.library)
            {
                return None;
            }
            bases.extend(self.implementation_bases(&instance)?);
        }
        Some(())
    }

    fn family_component(
        &self,
        index: &Members<'_>,
        members: &[&Member<'_>],
        links: &[Vec<usize>],
        start: usize,
    ) -> Option<Vec<TypeDefinition>> {
        let mut pending = vec![start];
        let mut visited = HashSet::new();
        let mut out = Vec::new();
        while let Some(at) = pending.pop() {
            if !visited.insert(at) {
                continue;
            }
            let member = members[at];
            self.family_safe_ancestry(index, &member.owner)?;
            out.push(member.location()?);
            pending.extend(links[at].iter().copied());
        }
        let m = members[start];
        if out.len() == 1 && !m.virtual_slot() && !self.implementation_interface(&m.owner) {
            return None;
        }
        let owners: HashSet<_> = visited.iter().map(|at| &members[*at].owner).collect();
        // Non-class authored declarations are not indexed as method slots.
        for (key, _) in self.own.all() {
            if !index.contains_key(key)
                && self.own.declaration(&key.name, key.arity).is_some()
                && self
                    .lineage_of(&key.name, &owner_args(key))
                    .iter()
                    .any(|(base, _)| owners.contains(base))
            {
                return None;
            }
        }
        out.sort_by_key(|target| (target.source, target.span.start, target.span.end));
        Some(out)
    }
}
