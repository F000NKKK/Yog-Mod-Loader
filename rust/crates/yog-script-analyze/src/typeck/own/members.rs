//! A type's body as its members: values by type as written, methods,
//! indexers, which methods are `readonly`.

use super::{Indexer, OwnType, threads};
use crate::ast::{self, Decl, DeclKind};
use crate::semantic::{SemanticKind, SymbolSource};
use yog_script_ids::system::SETS_REQUIRED_MEMBERS;

/// The values, methods and indexers of a body.
pub(super) fn members(t: &mut OwnType, body: &[Decl], origin: Option<SymbolSource>) {
    for d in body {
        if let Some(completion) = &mut t.completion {
            completion.extend(super::super::completion::DeclaredMember::from_decl(
                d, origin,
            ));
        }
        match &d.kind {
            DeclKind::Field(f) => {
                marked(t, d, &f.name.text);
                if d.has(ast::Modifier::Private) {
                    t.private_fields.insert(f.name.text.clone());
                }
                if d.has(ast::Modifier::Readonly) {
                    t.readonly_fields.insert(f.name.text.clone());
                }
                value(
                    t,
                    &f.name,
                    &f.ty,
                    origin,
                    if d.has(ast::Modifier::Const) {
                        SemanticKind::Constant
                    } else {
                        SemanticKind::Property
                    },
                );
                threads::field(t, d, &f.name.text);
                if d.has(ast::Modifier::Private)
                    && d.modifiers
                        .iter()
                        .all(|m| matches!(m, ast::Modifier::Private))
                    && d.attributes.is_empty()
                    && f.bound.is_none()
                    && f.was.is_none()
                {
                    t.exchangeable_fields.insert(f.name.text.clone());
                }
            }
            DeclKind::Property {
                ty,
                name,
                explicit: None,
                accessors,
                ..
            } => {
                if accessors.iter().any(|a| a.name.text == "set") {
                    t.setters.insert(name.text.clone());
                }
                if accessors.iter().any(|a| a.private.is_some()) {
                    t.private_setters.insert(name.text.clone());
                }
                marked(t, d, &name.text);
                value(t, name, ty, origin, SemanticKind::Property);
                if crate::ast::stores_value(d)
                    || accessors.iter().any(|a| a.private.is_some())
                        && crate::ast::keeps_value(accessors)
                {
                    threads::field(t, d, &name.text);
                }
            }
            DeclKind::Event { ty, name } => {
                t.events.insert(name.text.clone());
                value(t, name, ty, origin, SemanticKind::Property);
            }
            DeclKind::Operator(op) => t.operators.push(op.clone()),
            DeclKind::Ctor(c) => {
                t.ctors.push(c.params.clone());
                t.ctor_crossings.push(threads::crossings(d));
                let sets = threads::attributes(d, SETS_REQUIRED_MEMBERS)
                    .next()
                    .is_some();
                t.ctor_sets_required.push(sets);
            }
            DeclKind::Indexer(ix) => {
                if let Some(get) = ix.getter() {
                    t.indexers.push(Indexer {
                        get: get.clone(),
                        settable: ix.setter().is_some(),
                    });
                }
            }
            // An explicit implementation: its interface's, not the type's.
            DeclKind::Method(m) if m.explicit.is_some() => {}
            DeclKind::Method(m) => {
                // A static method has no object to change.
                if d.has(ast::Modifier::Readonly) || d.has(ast::Modifier::Static) {
                    t.readonly.push(m.name.text.clone());
                }
                let methods = t.methods.entry(m.name.text.clone()).or_default();
                if let Some(origin) = origin {
                    let origins = t.method_origins.entry(m.name.text.clone()).or_default();
                    origins.resize(methods.len(), None);
                    origins.push(Some(origin));
                }
                methods.push(m.clone());
                if d.has(ast::Modifier::Static) {
                    t.static_methods.push(m.name.text.clone());
                }
                t.templates
                    .entry(m.name.text.clone())
                    .or_default()
                    .push(super::templates::template(d));
                t.crossings
                    .entry(m.name.text.clone())
                    .or_default()
                    .push(threads::crossings(d));
            }
            _ => {}
        }
    }
}

fn value(
    t: &mut OwnType,
    name: &ast::Name,
    ty: &ast::Type,
    origin: Option<SymbolSource>,
    kind: SemanticKind,
) {
    let repeated = t.values.insert(name.text.clone(), ty.clone()).is_some();
    if let Some(origin) = origin {
        t.value_definitions.insert(
            name.text.clone(),
            (!repeated).then(|| (name.clone(), origin, kind)),
        );
    } else if repeated {
        t.value_definitions.remove(&name.text);
    }
}

/// Member `name` (`d`) noted `required` and `synced` when it's marked so.
fn marked(t: &mut OwnType, d: &Decl, name: &str) {
    if d.has(ast::Modifier::Required) {
        t.required.push(name.to_string());
    }
    if d.has(ast::Modifier::Synced) {
        t.synced.push(name.to_string());
    }
}
