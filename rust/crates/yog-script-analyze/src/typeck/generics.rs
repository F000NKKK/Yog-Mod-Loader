//! Generics: type parameters in scope (`T` in `class Box<T>`'s code, a
//! method's `<T>`), a generic's members read with its arguments
//! (`Box<i32>`'s `Value` is an `i32`), and a generic method's arguments
//! inferred from a call (`Max(1, 2)` is `Max<i32>`).

use std::collections::HashMap;

use super::Checker;
use super::model::Type;
use crate::ast::Generic;

/// Type parameters and what they stand for here.
pub(super) type Bound = HashMap<String, Type>;

impl Checker<'_, '_, '_> {
    /// Runs `f` with `bound`'s type parameters in scope.
    pub(super) fn with_types<R>(&mut self, bound: Bound, f: impl FnOnce(&mut Self) -> R) -> R {
        self.type_params.push(bound);
        let out = f(self);
        self.type_params.pop();
        out
    }

    /// What type parameter `name` stands for here, if one is in scope.
    pub(super) fn type_param(&self, name: &str) -> Option<Type> {
        self.type_params
            .iter()
            .rev()
            .find_map(|b| b.get(name))
            .cloned()
    }

    /// Own type `name`'s type parameters bound to `args` (unknown ones as
    /// themselves).
    pub(super) fn bound_of(&self, name: &str, args: &[Type]) -> Bound {
        let generics = self
            .own
            .get(name, args.len())
            .map(|t| t.generics.as_slice())
            .unwrap_or_default();
        generics
            .iter()
            .enumerate()
            .map(|(i, g)| {
                (
                    g.clone(),
                    args.get(i)
                        .cloned()
                        .unwrap_or_else(|| Type::Param(g.clone())),
                )
            })
            .collect()
    }

    /// `f` inferring `param`'s type parameters among `free` from `given`
    /// into `found`: whether `given` fits.
    pub(super) fn unify(
        &self,
        param: &Type,
        given: &Type,
        free: &[String],
        found: &mut Bound,
    ) -> bool {
        self.unify_view(param, given, free, found, &mut false)
    }

    /// As above, distinguishing failure to select a closed interface view
    /// from unrelated compatibility or inference failures.
    pub(super) fn unify_view(
        &self,
        param: &Type,
        given: &Type,
        free: &[String],
        found: &mut Bound,
        view_failed: &mut bool,
    ) -> bool {
        match (param, given) {
            (Type::Param(p), _) if free.contains(p) => match found.get(p) {
                Some(t) => {
                    let t = t.clone();
                    if self.converts(given, &t) {
                        true
                    } else if self.converts(&t, given) {
                        found.insert(p.clone(), given.clone());
                        true
                    } else {
                        false
                    }
                }
                None => {
                    found.insert(p.clone(), given.clone());
                    true
                }
            },
            // `given` as the type `param` names, among what it inherits:
            // a `List<i32>` where an `IEnumerable<T>` is wanted binds `T`.
            (Type::Own(b, ys), Type::Own(a, xs)) => {
                let mut views = self
                    .lineage_of(a, xs)
                    .into_iter()
                    .filter(|(k, _)| k.name == *b && k.arity == ys.len());
                let Some((_, first)) = views.next() else {
                    return false;
                };
                let Some(second) = views.next() else {
                    return ys
                        .iter()
                        .zip(&first)
                        .all(|(y, x)| self.unify_view(y, x, free, found, view_failed));
                };
                // Independent closed implementations can infer different arguments.
                // Try each view without mutating the caller's partial solution.
                let mut solution = None;
                for args in std::iter::once(first)
                    .chain(std::iter::once(second.1))
                    .chain(views.map(|(_, args)| args))
                {
                    let mut candidate = found.clone();
                    if !ys
                        .iter()
                        .zip(&args)
                        .all(|(y, x)| self.unify_view(y, x, free, &mut candidate, &mut false))
                        || !self
                            .converts(&Type::Own(b.clone(), args), &param.substitute(&candidate))
                    {
                        continue;
                    }
                    match &solution {
                        Some(previous) if *previous != candidate => {
                            *view_failed = true;
                            return false;
                        }
                        Some(_) => {}
                        None => solution = Some(candidate),
                    }
                }
                if let Some(solution) = solution {
                    *found = solution;
                    true
                } else {
                    *view_failed = true;
                    false
                }
            }
            (Type::Array(x, rx), Type::Array(y, ry)) => {
                rx == ry && self.unify_view(x, y, free, found, view_failed)
            }
            // An `ItemId` where a `ContentId<T>` is wanted: `T` is `ItemId`.
            (Type::Own(b, ys), Type::Content(_) | Type::Tag(_))
                if b == yog_script_ids::system::CONTENT_ID && ys.len() == 1 =>
            {
                self.unify_view(&ys[0], given, free, found, view_failed)
            }
            // A `TagId<ItemId>` where a `TagId<T>` is wanted: `T` is `ItemId`.
            (Type::Own(b, ys), Type::Tag(k))
                if b == yog_script_ids::system::TAG_ID && ys.len() == 1 =>
            {
                self.unify_view(&ys[0], &Type::Content(k.clone()), free, found, view_failed)
            }
            (Type::Nullable(x), Type::Nullable(y)) => {
                self.unify_view(x, y, free, found, view_failed)
            }
            (Type::Tuple(xs, _), Type::Tuple(ys, _)) => {
                self.unify_tuples((xs, ys), free, found, view_failed)
            }
            // A `T[]` as one of its interfaces: `IEnumerable<T>`'s `T` its item.
            (Type::Own(b, ys), Type::Array(x, 1))
                if yog_script_ids::system::ARRAY_INTERFACES.contains(&b.as_str())
                    && ys.len() == 1 =>
            {
                self.unify_view(&ys[0], x, free, found, view_failed)
            }
            // `null` where a nullable is wanted: nothing to bind.
            (Type::Nullable(_), Type::Null) => true,
            (Type::Nullable(x), y) => self.unify_view(x, y, free, found, view_failed),
            _ => self.converts(given, param),
        }
    }
}

/// Type parameters `names` standing for themselves.
pub(super) fn params_of_names(names: &[String]) -> Bound {
    names
        .iter()
        .map(|n| (n.clone(), Type::Param(n.clone())))
        .collect()
}

/// A method's or a type's own parameters, standing for themselves.
pub(super) fn params_of(generics: &[Generic]) -> Bound {
    generics
        .iter()
        .filter(|g| !g.lifetime)
        .map(|g| (g.name.text.clone(), Type::Param(g.name.text.clone())))
        .collect()
}

impl Type {
    /// The type with the parameters `bound` names replaced.
    pub(super) fn substitute(&self, bound: &Bound) -> Type {
        let sub = |t: &Type| t.substitute(bound);
        match self {
            Type::Param(p) => bound.get(p).cloned().unwrap_or_else(|| self.clone()),
            Type::Own(n, args) => Type::Own(n.clone(), args.iter().map(sub).collect()),
            Type::Array(t, rank) => Type::Array(Box::new(sub(t)), *rank),
            Type::Nullable(t) => Type::Nullable(Box::new(sub(t))),
            Type::Tuple(items, names) => {
                Type::Tuple(items.iter().map(sub).collect(), names.clone())
            }
            Type::Fn(params, ret) => Type::Fn(params.iter().map(sub).collect(), Box::new(sub(ret))),
            _ => self.clone(),
        }
    }
}
