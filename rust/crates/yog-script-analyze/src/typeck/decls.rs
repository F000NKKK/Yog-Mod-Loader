//! Declarations: fields' values fitting their types, methods' bodies with
//! their side, `this` and result, types' and content's members.

use super::model::Type;
use super::{Checker, generics};
use crate::ast::{
    Accessor, Decl, DeclKind, Method, MethodBody, Modifier, Param, PatchItem, Point, accessor_scope,
};
use crate::index::Side;

impl Checker<'_, '_, '_> {
    pub(super) fn decls(&mut self, decls: &[Decl]) {
        self.check_overloads(decls);
        for d in decls {
            self.decl(d);
        }
    }

    /// Method `m` (declaration `d`): its body, `this` read-only in it when
    /// it's `readonly` — or implements a member that is.
    pub(super) fn method_decl(&mut self, d: &Decl, m: &Method, side: Side) {
        let readonly = d.has(Modifier::Readonly)
            || self.this_readonly()
            || (!d.has(Modifier::Static) && self.implements_readonly(m));
        let outer = std::mem::replace(&mut self.readonly_this, readonly);
        self.method(m, side, d.has(Modifier::Async));
        self.readonly_this = outer;
    }

    pub(super) fn decl(&mut self, d: &Decl) {
        let previous = self.member_probe.as_ref().map(|p| p.static_context);
        if let Some(probe) = &mut self.member_probe {
            probe.static_context =
                probe.static_context || d.has(Modifier::Static) || d.has(Modifier::Const);
        }
        self.decl_inner(d);
        if let (Some(probe), Some(previous)) = (&mut self.member_probe, previous) {
            probe.static_context = previous;
        }
    }

    fn decl_inner(&mut self, d: &Decl) {
        self.attributes(&d.attributes);
        self.extern_has_service(d);
        self.partial_generated(d);
        let side = side_of(d).unwrap_or(self.side);
        self.state_member(d);
        match &d.kind {
            DeclKind::Field(f) => {
                let t = self.type_of(&f.ty);
                self.mark_nominal_type(f.name.span, &f.name.text, &t);
                if let Some(v) = &f.value {
                    self.within(self.this.clone(), side, None, |c| c.fits(v, &t));
                }
            }
            DeclKind::Property {
                name,
                ty,
                accessors,
                value,
                ..
            } => {
                self.validate_accessor_visibility(d, accessors);
                let t = self.accessors(ty, accessors, side);
                self.mark_nominal_type(name.span, &name.text, &t);
                if let Some(v) = value {
                    self.fits(v, &t);
                }
            }
            DeclKind::Indexer(ix) => self.indexer_decl(ix, side),
            DeclKind::Operator(op) => self.method(&op.method, side, false),
            DeclKind::Method(m) => {
                self.saved_task(d, m);
                self.method_decl(d, m, side)
            }
            DeclKind::Ctor(c) => {
                let this = self.this.clone();
                if let Some(Type::Own(owner, args)) = &this
                    && c.name.text == *owner
                    && let Some((target, origin)) = self.own.declaration(owner, args.len())
                {
                    self.types.mark_symbol_definition(
                        c.name.span,
                        target,
                        origin,
                        crate::SemanticKind::Type,
                    );
                }
                self.within(this, side, Some(Type::Void), |ch| {
                    let previous = std::mem::replace(&mut ch.constructing, true);
                    ch.params(&c.params);
                    ch.block(&c.body);
                    ch.constructing = previous;
                });
            }
            DeclKind::Type { .. }
            | DeclKind::Content { .. }
            | DeclKind::Component { .. }
            | DeclKind::Screen { .. } => self.type_body(d, side),
            DeclKind::Extend { ty, body, .. } => {
                let t = self.type_of(ty);
                let outer = self.access_owner.take();
                self.owning(true, |c| c.within(Some(t), side, None, |c| c.decls(body)));
                self.access_owner = outer;
            }
            DeclKind::Mod { name, body } => {
                let this = Some(Type::own(name.text.clone()));
                // A mod owns its state just like a declared type. Use the
                // same lexical key as collection and member resolution.
                let outer = self
                    .access_owner
                    .replace(super::own::TypeKey::new(&name.text, 0));
                self.owning(true, |c| c.within(this, side, None, |c| c.decls(body)));
                self.access_owner = outer;
            }
            DeclKind::Event { ty, .. } => {
                self.type_of(ty);
            }
            DeclKind::Command { body, .. } => self.command(body),
            DeclKind::System { .. } | DeclKind::Test { .. } => {
                self.handler(d, side);
            }
            DeclKind::Patch(p) => {
                let target = self.type_of(&p.target);
                self.within(Some(target), side, None, |c| c.patch(&p.items));
            }
            DeclKind::Using { path, statics, .. } => self.capture_using_completion(path, *statics),
            DeclKind::Namespace { path, body } => {
                let path: Vec<String> = path.iter().map(|n| n.text.clone()).collect();
                match body {
                    None => self.ns = [self.ns.clone(), path].concat(),
                    Some(body) => {
                        let inner = [self.ns.clone(), path].concat();
                        let outer = std::mem::replace(&mut self.ns, inner);
                        self.decls(body);
                        self.ns = outer;
                    }
                }
            }
            // A content's are an error (`content_decl`): its file's.
            DeclKind::Prop(p) if !self.in_content => {
                self.expr(&p.value);
            }
            _ => {}
        }
    }

    /// A type's, a content's, a component's or a screen's members: `this` is it.
    fn type_body(&mut self, d: &Decl, side: Side) {
        // Content and components own state; a plain type doesn't.
        let owner = matches!(
            d.kind,
            DeclKind::Content { .. } | DeclKind::Component { .. }
        );
        self.owning(owner, |c| c.type_body_of(d, side));
    }

    /// `f` with the type being checked owning state or not (`saved.rs`).
    fn owning<R>(&mut self, owner: bool, f: impl FnOnce(&mut Self) -> R) -> R {
        let outer = std::mem::replace(&mut self.state_owner, owner);
        let out = f(self);
        self.state_owner = outer;
        out
    }

    fn type_body_of(&mut self, d: &Decl, side: Side) {
        match &d.kind {
            DeclKind::Type {
                name, body, header, ..
            }
            | DeclKind::Content {
                name, body, header, ..
            }
            | DeclKind::Component { name, body, header }
            | DeclKind::Screen {
                name, body, header, ..
            } => {
                let args: Vec<Type> = header
                    .generics
                    .iter()
                    .filter(|g| !g.lifetime)
                    .map(|g| Type::Param(g.name.text.clone()))
                    .collect();
                let own = (self.own.get(&name.text, args.len()).is_some())
                    .then(|| Type::Own(name.text.clone(), args));
                let lexical = matches!(&d.kind, DeclKind::Type { .. }).then(|| {
                    super::own::TypeKey::new(
                        &name.text,
                        header.generics.iter().filter(|g| !g.lifetime).count(),
                    )
                });
                let previous = std::mem::replace(&mut self.access_owner, lexical);
                let bound = generics::params_of(&header.generics);
                self.with_types(bound, |c| {
                    c.with_constraints(&header.constraints, |c| {
                        c.mark_written_bases(&header.bases);
                        if let Some(this) = &own {
                            c.check_operators(this, body);
                        }
                        let content = match &d.kind {
                            DeclKind::Content { kind, .. } => Some(kind.text.clone()),
                            _ => None,
                        };
                        c.within(own, side, None, |c| {
                            c.params(header.ctor.as_deref().unwrap_or_default());
                            let outer = std::mem::replace(&mut c.in_content, content.is_some());
                            c.decls(body);
                            c.in_content = outer;
                            if let Some(word) = &content {
                                c.content_decl(word, name, body);
                            }
                        });
                    })
                });
                self.access_owner = previous;
            }
            _ => {}
        }
    }

    // The inheritance graph uses cloned types. Editor navigation must also
    // mark the original written AST nodes without duplicating diagnostics.
    fn mark_written_bases(&mut self, bases: &[crate::ast::Type]) {
        // Backend contract lookup needs the identity of written bases even
        // without editor semantic marks. Reuse the normal type resolver.
        self.quietly(|checker| {
            for base in bases {
                checker.type_of(base);
            }
        });
    }

    /// Code run on an event: a system's, a handler's, a test's.
    fn handler(&mut self, d: &Decl, side: Side) {
        match &d.kind {
            DeclKind::System { params, body, .. } => {
                self.within(None, side, Some(Type::Void), |c| {
                    c.params(params);
                    c.block(body);
                })
            }
            DeclKind::Test { body, .. } => {
                self.within(None, side, Some(Type::Void), |c| c.block(body))
            }
            _ => {}
        }
    }

    fn method(&mut self, m: &Method, side: Side, is_async: bool) {
        self.with_types(generics::params_of(&m.generics), |c| {
            c.with_constraints(&m.constraints, |c| {
                let ret = m.ret.as_ref().map_or(Type::Void, |t| c.type_of(t));
                // An iterator: its items checked by `yield`, not its `return`s.
                let item = super::iterators::body_yields(m.body.as_ref())
                    .then(|| super::iterators::item_of(&ret).cloned())
                    .flatten();
                let ret = if is_async && item.is_none() {
                    c.async_returns(&ret, m.name.span)
                } else {
                    ret
                };
                let outer = std::mem::replace(&mut c.yields, item);
                c.body(
                    (m.body.as_ref(), m.requires.as_ref()),
                    &m.params,
                    Some(ret),
                    side,
                );
                c.yields = outer;
            })
        });
    }

    /// A body: its parameters bound, what it `requires` a `bool` of them,
    /// its result expected.
    fn body(
        &mut self,
        (body, requires): (Option<&MethodBody>, Option<&crate::ast::Expr>),
        params: &[Param],
        returns: Option<Type>,
        side: Side,
    ) {
        let this = self.this.clone();
        self.within(this, side, returns.clone(), |c| {
            c.params(params);
            if let Some(r) = requires {
                c.condition(r);
            }
            match body {
                Some(MethodBody::Block(b)) => c.block(b),
                Some(MethodBody::Expr(e)) => match returns {
                    Some(r) if r != Type::Void => c.fits(e, &r),
                    _ => {
                        c.expr(e);
                    }
                },
                None => {}
            }
        });
    }

    fn params(&mut self, params: &[Param]) {
        for p in params {
            let t = self.type_of(&p.ty);
            self.mark_nominal_type(p.name.span, &p.name.text, &t);
            if let Some(d) = &p.default {
                self.fits(d, &t);
            }
            self.bind_named(&p.name, t, p.pass == Some(crate::ast::Pass::In));
        }
    }

    /// A patch's code: `this` the patched class; its methods' parameters bound.
    fn patch(&mut self, items: &[PatchItem]) {
        for item in items {
            match item {
                // A member added to the game's object: it owns its state.
                PatchItem::Add(d) => self.owning(true, |c| c.decl(d)),
                PatchItem::Before { method, body, .. }
                | PatchItem::After { method, body, .. }
                | PatchItem::Replace { method, body } => {
                    self.scoped(|c| {
                        c.params(&method.params);
                        c.block(body);
                    });
                }
                PatchItem::Inside { method, points } => {
                    for point in points {
                        let body = match point {
                            Point::Around { body, .. }
                            | Point::Arg { body, .. }
                            | Point::BeforeCall { body, .. }
                            | Point::AfterCall { body, .. }
                            | Point::Field { body, .. }
                            | Point::New { body, .. } => body,
                            Point::Constant { .. } | Point::Local { .. } => continue,
                        };
                        self.scoped(|c| {
                            c.params(&method.params);
                            c.block(body);
                        });
                    }
                }
                PatchItem::Read { body, .. } | PatchItem::Write { body, .. } => self.block(body),
                PatchItem::AddBases(_) | PatchItem::Priority(..) => {}
            }
        }
    }
}

/// The side a declaration's modifiers give it.
fn side_of(d: &Decl) -> Option<Side> {
    d.modifiers.iter().find_map(|m| match m {
        Modifier::Server => Some(Side::Server),
        Modifier::Client => Some(Side::Client),
        Modifier::Shared => Some(Side::Shared),
        _ => None,
    })
}

impl Checker<'_, '_, '_> {
    fn validate_accessor_visibility(&mut self, d: &Decl, accessors: &[Accessor]) {
        if !accessors.iter().any(|a| a.private.is_some()) {
            return;
        }
        let ordinary = self
            .access_owner
            .as_ref()
            .and_then(|owner| self.own.of_key(owner))
            .is_some_and(|ty| ty.heap && !ty.interface && !ty.record);
        let valid = ordinary
            && accessors.len() == 2
            && accessors
                .iter()
                .any(|a| a.private.is_none() && a.name.text == "get")
            && accessors
                .iter()
                .any(|a| a.private.is_some() && a.name.text == "set")
            && !d.modifiers.iter().any(|m| {
                matches!(
                    m,
                    Modifier::Static
                        | Modifier::Abstract
                        | Modifier::Override
                        | Modifier::Virtual
                        | Modifier::Required
                        | Modifier::Saved
                        | Modifier::Synced
                )
            })
            && matches!(&d.kind, DeclKind::Property { explicit: None, .. });
        let inherited_write = match (&self.access_owner, &d.kind) {
            (Some(owner), DeclKind::Property { name, .. }) => {
                self.own.lineage(owner).iter().skip(1).any(|key| {
                    self.own
                        .of_key(key)
                        .is_some_and(|base| base.setters.contains(&name.text))
                })
            }
            _ => false,
        };
        if !valid || inherited_write {
            self.report.error(yog_ids::script_problem::BORROW, d.span, "private set requires an ordinary class instance property with a getter and a single private setter, without an inherited writable contract");
        }
    }

    /// A property's accessors checked, each with what it has in scope; the
    /// property's type.
    fn accessors(&mut self, ty: &crate::ast::Type, accessors: &[Accessor], side: Side) -> Type {
        let t = self.type_of(ty);
        for a in accessors {
            let scope = accessor_scope(ty, a, true);
            self.body(
                (a.body.as_ref(), None),
                &scope,
                Some(accessor_result(a, &t)),
                side,
            );
        }
        t
    }
}

impl Checker<'_, '_, '_> {
    /// An indexer's accessors, as the methods they're compiled as.
    fn indexer_decl(&mut self, ix: &crate::ast::Indexer, side: Side) {
        let t = self.type_of(&ix.ty);
        if let Some(get) = ix.getter() {
            self.body((get.body.as_ref(), None), &get.params, Some(t), side);
        }
        if let Some(set) = ix.setter() {
            self.body(
                (set.body.as_ref(), None),
                &set.params,
                Some(Type::Void),
                side,
            );
        }
    }
}

/// What accessor `a`'s body gives: a `get` the member's type `t`, a `set`
/// or an `init` nothing.
fn accessor_result(a: &Accessor, t: &Type) -> Type {
    if a.name.text == crate::words::get::WORD.text {
        t.clone()
    } else {
        Type::Void
    }
}
