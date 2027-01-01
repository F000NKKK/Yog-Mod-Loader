//! Which values are copied and which are handed on (`ys.md` §3, Values
//! and objects): a `Copy` value (numbers, handles, records — which never
//! change) goes anywhere by itself; any other is moved (`move a`), lent
//! (`in a`) or cloned — a plain `b = a` of one, or one passed by value
//! without `move`, is reported.

use std::collections::{HashMap, HashSet};

use yog_ids::script_problem;

use super::Checker;
use super::model::Type;
use super::own::TypeKey;

/// A value's Copy condition depends on its declaration and the Copy
/// capabilities of its closed type arguments, rather than its spelling.
/// This also gives a finite recursion key for expanding generic fields.
type CopyView = (TypeKey, Vec<bool>);
type CopyBound = HashMap<String, bool>;
use crate::ast::{Expr, ExprKind};

impl Checker<'_, '_, '_> {
    /// `value` handed where its own copy is wanted (a local, an assignment,
    /// a by-value argument): a local of a type that isn't `Copy` can't be.
    pub(super) fn handed(&mut self, value: &Expr, t: &Type) {
        let ExprKind::Ident(name) = &value.kind else {
            return;
        };
        if self.local(name).is_none() || self.is_copy(t) {
            return;
        }
        self.report.error(
            script_problem::PASS,
            value.span,
            format!(
                "a `{t}` isn't copied: hand it on with `move {name}`, lend it with `in {name}`, \
                 or `{name}.Clone()` it"
            ),
        );
    }

    /// Whether a value of `t` is copied where it goes.
    pub(super) fn is_copy(&mut self, t: &Type) -> bool {
        self.copy_seen(t, &CopyBound::new(), &mut HashSet::new())
    }

    fn copy_seen(&mut self, t: &Type, bound: &CopyBound, seen: &mut HashSet<CopyView>) -> bool {
        match t {
            Type::Array(..) | Type::Object => false,
            Type::Nullable(inner) => self.copy_seen(inner, bound, seen),
            Type::Tuple(items, _) => items.iter().all(|i| self.copy_seen(i, bound, seen)),
            Type::Own(name, args) => self.own_copy(name, args, bound, seen),
            Type::Param(name) => bound.get(name).copied().unwrap_or(true),
            // Numbers, strings, handles, delegates, what isn't known.
            _ => true,
        }
    }

    /// An own type: an object never; a struct or an enum when everything
    /// it holds is. Resolve member types under the actual declaring context,
    /// including the closed generic arguments and the declaration's aliases.
    fn own_copy(
        &mut self,
        name: &str,
        args: &[Type],
        bound: &CopyBound,
        seen: &mut HashSet<CopyView>,
    ) -> bool {
        let key = TypeKey::new(name, args.len());
        let Some(own) = self.own.of_key(&key) else {
            return true;
        };
        // Never changed, so shared: a record, a `readonly class` (the
        // library's thread-safe handles: a task, a lock, a token); a
        // delegate, which never changes either.
        if own.shared() || own.delegate.is_some() {
            return true;
        }
        if own.heap {
            return false;
        }
        let fields: Vec<_> = own
            .values
            .values()
            .chain(own.ctor.iter().map(|p| &p.ty))
            .chain(own.variants.values().flatten().map(|p| &p.ty))
            .cloned()
            .collect();
        let generics = own.generics.clone();
        let capabilities = args
            .iter()
            .map(|arg| self.copy_seen(arg, bound, seen))
            .collect::<Vec<_>>();
        let view = (key, capabilities.clone());
        // A recursive view imposes its own condition once, but another closed
        // view of the same generic declaration may impose different conditions.
        if !seen.insert(view.clone()) {
            return true;
        }
        // Interpret the declaration once in terms of its parameters' Copy
        // capabilities. Substituting nested concrete arguments first would
        // mistake Holder<Holder<State>> for a recursive Holder<State> view.
        let parameters = generics
            .iter()
            .cloned()
            .map(Type::Param)
            .collect::<Vec<_>>();
        let context = self.context_of(name, &parameters);
        let bound = generics.into_iter().zip(capabilities).collect();
        let result = self.in_context(&context, |checker| {
            fields.iter().all(|written| {
                let field = checker.type_of(written);
                checker.copy_seen(&field, &bound, seen)
            })
        });
        seen.remove(&view);
        result
    }
}
