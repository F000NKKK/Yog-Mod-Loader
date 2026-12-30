//! What a type inherits, with its type arguments: `Dictionary<K, V>`
//! implements `ICollection<KeyValuePair<K, V>>`, so `d.Add(…)` declared
//! there takes `KeyValuePair<K, V>` of `d`'s own `K` and `V`.
//!
//! Each type's bases are typed once, its type parameters standing for
//! themselves; a lineage substitutes the arguments down the chain.

use std::collections::HashMap;

use super::Checker;
use super::generics::Bound;
use super::model::Type;
use super::own::TypeKey;

/// Each type's bases, typed (its parameters as `Param`), by key.
pub(super) type Bases = HashMap<TypeKey, Vec<Type>>;

impl Checker<'_, '_, '_> {
    /// Every own type's bases typed, quietly: a base that names nothing was
    /// reported where names are resolved.
    pub(super) fn type_bases(&mut self) {
        let written: Vec<(TypeKey, Vec<String>, Vec<crate::ast::Type>)> = self
            .own
            .all()
            .map(|(k, t)| (k.clone(), t.generics.clone(), t.bases.clone()))
            .collect();
        let mut bases = Bases::new();
        self.quietly(|c| {
            for (key, generics, written) in written {
                let typed = c.as_declared(&key.name, &generics, |c| {
                    written.iter().map(|b| c.type_of(b)).collect()
                });
                bases.insert(key, typed);
            }
        });
        self.bases = bases;
    }

    /// What `name<args>`'s members are looked up in: its lineage — a
    /// class's or a struct's without its interfaces, as C#'s (an interface's
    /// member is reached through the interface, or the type's own).
    pub(super) fn member_lineage(&self, name: &str, args: &[Type]) -> Vec<(TypeKey, Vec<Type>)> {
        let interface = |k: &TypeKey| self.own.of_key(k).is_some_and(|o| o.interface);
        let lineage = self.lineage_of(name, args);
        if lineage.first().is_some_and(|(k, _)| interface(k)) {
            return lineage;
        }
        lineage.into_iter().filter(|(k, _)| !interface(k)).collect()
    }

    /// `name<args>` and every type it inherits or implements, nearest
    /// first, each once — with the arguments `name<args>` gives it.
    pub(super) fn lineage_of(&self, name: &str, args: &[Type]) -> Vec<(TypeKey, Vec<Type>)> {
        let mut out = vec![(TypeKey::new(name, args.len()), args.to_vec())];
        // Closed base types can coexist, but a nominal inheritance cycle
        // is invalid even when each step supplies different arguments.
        let mut parents: Vec<Option<usize>> = vec![None];
        let mut i = 0;
        while let Some((key, args)) = out.get(i).cloned() {
            let bound: Bound = self.bound_of(&key.name, &args);
            for base in self.bases.get(&key).into_iter().flatten() {
                if let Type::Own(n, a) = base.substitute(&bound) {
                    let k = TypeKey::new(n, a.len());
                    let mut ancestor = Some(i);
                    let cyclic = std::iter::from_fn(|| {
                        let at = ancestor?;
                        ancestor = parents[at];
                        Some(&out[at].0)
                    })
                    .any(|seen| *seen == k);
                    if !cyclic && !out.iter().any(|(seen, args)| *seen == k && *args == a) {
                        out.push((k, a));
                        parents.push(Some(i));
                    }
                }
            }
            i += 1;
        }
        let first = TypeKey::new(name, args.len());
        for base in self.own.implicit_bases(&first) {
            if !out.iter().any(|(k, _)| *k == base) {
                out.push((base, Vec::new()));
            }
        }
        out
    }

    /// `f` run with what it reports dropped.
    pub(super) fn quietly<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let kept = std::mem::take(&mut self.report.out);
        let hints = self.types.parameter_hints.take();
        let implementations = self.types.method_implementation_marks.take();
        let calls = self.types.applicable_calls.take();
        let out = f(self);
        self.types.applicable_calls = calls;
        self.types.parameter_hints = hints;
        self.types.method_implementation_marks = implementations;
        self.report.out = kept;
        out
    }
}
