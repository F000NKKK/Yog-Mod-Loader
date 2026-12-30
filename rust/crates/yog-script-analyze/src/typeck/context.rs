//! Where a declaration's written types are read: in its own type's
//! namespace, the type's parameters bound — never from the code using it
//! (a `Vector3` member is a `System.Numerics` type wherever it's reached).

use std::sync::Arc;

use super::Checker;
use super::generics::{Bound, params_of_names};
use super::model::Type;
use super::names::Directives;
use super::own::TypeKey;

/// A declaration's context: its type (none: the file's), its type's
/// parameters bound, its namespace, its file's directives (none: the code's).
#[derive(Debug, Clone, Default)]
pub(super) struct Context {
    pub owner: Option<TypeKey>,
    pub bound: Bound,
    pub ns: Vec<String>,
    pub directives: Option<Arc<Directives>>,
    pub method_origin: Option<crate::semantic::SymbolSource>,
    pub library_linq_extension: bool,
}

impl Checker<'_, '_, '_> {
    /// Own type `name<args>`'s context.
    pub(super) fn context_of(&self, name: &str, args: &[Type]) -> Context {
        let key = TypeKey::new(name, args.len());
        Context {
            method_origin: None,
            library_linq_extension: false,
            owner: Some(key.clone()),
            bound: self.bound_of(name, args),
            ns: self.ns_of(name),
            directives: self.own.directives.get(&key).cloned(),
        }
    }

    /// The code's own context here, nothing bound (the file's methods, an
    /// extension's).
    pub(super) fn here(&self) -> Context {
        Context {
            owner: None,
            bound: Bound::new(),
            ns: self.ns.clone(),
            directives: None,
            method_origin: None,
            library_linq_extension: false,
        }
    }

    /// The namespace own type `name` is declared in.
    pub(super) fn ns_of(&self, name: &str) -> Vec<String> {
        self.own.namespaces.get(name).cloned().unwrap_or_default()
    }

    /// Runs `f` in `context`.
    pub(super) fn in_context<R>(&mut self, context: &Context, f: impl FnOnce(&mut Self) -> R) -> R {
        let outer = std::mem::replace(&mut self.ns, context.ns.clone());
        let directives = context
            .directives
            .clone()
            .map(|d| std::mem::replace(&mut self.directives, d));
        let out = self.with_types(context.bound.clone(), f);
        self.ns = outer;
        if let Some(d) = directives {
            self.directives = d;
        }
        out
    }

    /// Runs `f` as in own type `name`'s declaration, its type parameters
    /// (`generics`) standing for themselves.
    pub(super) fn as_declared<R>(
        &mut self,
        name: &str,
        generics: &[String],
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let key = TypeKey::new(name, generics.len());
        let context = Context {
            owner: Some(key.clone()),
            method_origin: None,
            library_linq_extension: false,
            bound: params_of_names(generics),
            ns: self.ns_of(name),
            directives: self.own.directives.get(&key).cloned(),
        };
        self.in_context(&context, f)
    }
}
