//! What may change (`ys.md` §3, Values and objects): a field is written,
//! or a method that isn't `readonly` (Rust's `&mut self`) is called, only
//! through something that may change here — not a `let`, an `in`
//! parameter, a `foreach` item, a pattern's name, nor `this` in a
//! `readonly` member.

use yog_ids::script_problem;

use super::Checker;
use super::model::Type;
use super::own::TypeKey;
use crate::ast::{Expr, ExprKind, Method};
use crate::source::token::Span;

impl Checker<'_, '_, '_> {
    /// `place = …` / `place += …` on a member or an element: what holds it
    /// may change.
    pub(super) fn written(&mut self, place: &Expr) {
        self.synced_written(place);
        self.check_private_set_place(place, false);
        if let ExprKind::Index { expr, .. } = &place.kind {
            self.index_written(expr, place.span);
        }
        let why = match &place.kind {
            ExprKind::Member { expr, .. }
                if self.readonly_field_owner(place).is_some_and(|owner| {
                    !(matches!(expr.kind, ExprKind::This)
                        && self.constructing
                        && self.access_owner.as_ref() == Some(&owner)
                        && self.lambdas.is_empty()
                        && self.local_function_floors.is_empty())
                }) =>
            {
                Some("a readonly field".into())
            }
            ExprKind::Member { expr, .. } if self.is_record(expr) => Some(
                "a record or a `readonly class` (never changed; a record by `with`)".to_string(),
            ),
            ExprKind::Member { expr, .. } | ExprKind::Index { expr, .. } => self.fixed_root(expr),
            // A field of `this` by its name.
            ExprKind::Ident(name) if self.local(name).is_none() => {
                self.readonly_this.then(this_why)
            }
            _ => None,
        };
        if let Some(why) = why {
            self.report.error(
                script_problem::BORROW,
                place.span,
                format!("{why} is read-only here: this changes it"),
            );
        }
    }

    /// Resolve the actual declaring property, including inherited/generic
    /// receivers. A shadowing member ends the search.
    fn private_set_owner(&mut self, receiver: &Type, name: &str) -> Option<TypeKey> {
        if !self.own.private_setter_names.contains(name) {
            return None;
        }
        let receiver = match receiver.non_null() {
            Type::Param(parameter) => self.param_member(parameter, name)?.0,
            other => other.clone(),
        };
        let (Type::Own(owner, args) | Type::Static(owner, args)) = receiver else {
            return None;
        };
        self.own
            .lineage(&TypeKey::new(owner, args.len()))
            .into_iter()
            .find_map(|key| {
                // find_map alone would incorrectly continue past a public shadow.
                self.own
                    .of_key(&key)?
                    .values
                    .contains_key(name)
                    .then_some(key)
            })
            .filter(|key| {
                self.own
                    .of_key(key)
                    .is_some_and(|ty| ty.private_setters.contains(name))
            })
    }

    pub(super) fn check_private_set(&mut self, receiver: &Type, name: &str, at: Span) {
        if let Some(owner) = self.private_set_owner(receiver, name)
            && self.access_owner.as_ref() != Some(&owner)
        {
            self.privately_set(name, at);
        }
    }

    pub(super) fn check_private_set_place(&mut self, place: &Expr, by_reference: bool) {
        let name = match &place.kind {
            ExprKind::Member {
                name, safe: false, ..
            } => name.text.as_str(),
            ExprKind::Ident(name) if self.local(name).is_none() => name.as_str(),
            _ => return,
        };
        if !self.own.private_setter_names.contains(name) {
            return;
        }
        let receiver = match &place.kind {
            ExprKind::Member { expr, .. } => self.types.of(expr).cloned(),
            _ => self.this.clone(),
        };
        if let Some(receiver) = receiver {
            if by_reference {
                if self.private_set_owner(&receiver, name).is_some() {
                    self.report.error(
                        script_problem::BORROW,
                        place.span,
                        format!(
                            "property `{name}` with private set cannot be passed by ref or out"
                        ),
                    );
                }
            } else {
                self.check_private_set(&receiver, name, place.span);
            }
        }
    }

    fn privately_set(&mut self, name: &str, at: Span) {
        self.report.error(
            script_problem::BORROW,
            at,
            format!(
                "property `{name}` has a private setter, accessible only in its declaring type"
            ),
        );
    }

    /// Distinguish a declared event from a same-spelled, ordinary delegate
    /// field, even when a derived member shadows an inherited declaration.
    pub(super) fn event_place(&self, place: &Expr) -> bool {
        let (owner, name) = match &place.kind {
            ExprKind::Member {
                expr,
                name,
                safe: false,
            } => (self.types.of(expr), name.text.as_str()),
            ExprKind::Ident(name) if self.local(name).is_none() => {
                (self.this.as_ref(), name.as_str())
            }
            _ => return false,
        };
        let Some(Type::Own(owner, args) | Type::Static(owner, args)) = owner.map(Type::non_null)
        else {
            return false;
        };
        self.own
            .lineage(&super::own::TypeKey::new(owner, args.len()))
            .iter()
            .filter_map(|key| self.own.of_key(key))
            .find(|member| member.values.contains_key(name))
            .is_some_and(|member| member.events.contains(name))
    }

    /// `on.name(…)` (`on` None: `name(…)` on `this`), a method of own type
    /// `of`: one that changes its object is called on one that may change.
    pub(super) fn called_on(&mut self, on: Option<&Expr>, of: &str, name: &str, at: Span) {
        let readonly = self.own.lineage_named(of).iter().any(|o| {
            self.own
                .of_key(o)
                .is_some_and(|t| t.readonly_all || t.readonly.iter().any(|r| r == name))
        });
        if readonly {
            return;
        }
        let why = match on {
            Some(e) => self.fixed_root(e),
            None => self.readonly_this.then(this_why),
        };
        if let Some(why) = why {
            self.report.error(
                script_problem::BORROW,
                at,
                format!("{why} is read-only here, and `{name}` changes it: make `{name}` `readonly`, or change something that may change"),
            );
        }
    }

    /// Why what `e` reaches can't change here, if it can't: the local or
    /// `this` it's a part of. Only the source's own types are tracked.
    fn fixed_root(&self, e: &Expr) -> Option<String> {
        match &e.kind {
            ExprKind::Member { .. } | ExprKind::Ident(_)
                if self.readonly_field_owner(e).is_some()
                    && self
                        .types
                        .of(e)
                        .is_some_and(|ty| self.is_inline_value_type(ty)) =>
            {
                Some("a value stored in a readonly field".into())
            }
            ExprKind::Member { expr, .. } | ExprKind::Index { expr, .. } => self.fixed_root(expr),
            ExprKind::Ident(name) => {
                let slot = self.slot(name)?;
                (slot.fixed && matches!(slot.ty.non_null(), Type::Own(..)))
                    .then(|| format!("`{name}` (a `let`, an `in`, an item or a pattern's name)"))
            }
            ExprKind::This => self.readonly_this.then(this_why),
            _ => None,
        }
    }
}

impl Checker<'_, '_, '_> {
    /// Whether method `m` of `this`'s type implements or overrides a
    /// `readonly` one (`object`'s `ToString`, an interface's): then it's
    /// `readonly` too, or a call through that one (on an `in`) would
    /// change what mustn't.
    pub(super) fn implements_readonly(&self, m: &Method) -> bool {
        let Some(Type::Own(of, _)) = &self.this else {
            return false;
        };
        let name = &m.name.text;
        self.own.lineage_named(of).into_iter().skip(1).any(|k| {
            self.own
                .of_key(&k)
                .is_some_and(|t| t.readonly.iter().any(|r| r == name))
        })
    }
}

fn this_why() -> String {
    "`this` (in a `readonly` member)".to_string()
}

impl Checker<'_, '_, '_> {
    /// Whether `e` — a local or `this` — is a record: set once, never written.
    fn is_record(&self, e: &Expr) -> bool {
        let t = match &e.kind {
            ExprKind::Ident(name) => self.local(name),
            ExprKind::This => self.this.as_ref(),
            _ => None,
        };
        match t.map(Type::non_null) {
            Some(Type::Own(name, args)) => {
                self.own.get(name, args.len()).is_some_and(|t| t.shared())
            }
            _ => false,
        }
    }

    fn is_inline_value_type(&self, ty: &Type) -> bool {
        matches!(ty.non_null(), Type::Own(name, args) if self.own.get(name, args.len()).is_some_and(|own| !own.heap && !own.interface))
    }

    /// A readonly value remains immutable even when its holding local is
    /// replaceable. Reference objects held by it retain their own identity.
    fn readonly_field_owner(&self, place: &Expr) -> Option<TypeKey> {
        let (owner, name) = match &place.kind {
            ExprKind::Member {
                expr,
                name,
                safe: false,
            } => (self.types.of(expr), name.text.as_str()),
            ExprKind::Ident(name) if self.local(name).is_none() => {
                (self.this.as_ref(), name.as_str())
            }
            _ => return None,
        };
        let Some(Type::Own(owner, args) | Type::Static(owner, args)) = owner.map(Type::non_null)
        else {
            return None;
        };
        self.own
            .lineage(&TypeKey::new(owner, args.len()))
            .into_iter()
            .find(|key| {
                self.own
                    .of_key(key)
                    .is_some_and(|ty| ty.values.contains_key(name))
            })
            .filter(|key| {
                self.own.of_key(key).is_some_and(|ty| {
                    ty.readonly_fields.contains(name)
                        || (!ty.heap && !ty.interface && ty.readonly_all)
                })
            })
    }

    pub(super) fn check_readonly_field_loan(&mut self, place: &Expr) {
        if self.readonly_field_owner(place).is_some()
            || matches!(&place.kind, ExprKind::Member { expr, .. } if self.fixed_root(expr).is_some() && self.types.of(expr).is_some_and(|ty| self.is_inline_value_type(ty)))
        {
            self.report.error(
                script_problem::BORROW,
                place.span,
                "a readonly value field cannot be passed by ref or out",
            );
        }
    }

    /// Whether `this` is a `readonly struct`: every member borrows it read-only.
    pub(super) fn this_readonly(&self) -> bool {
        match &self.this {
            Some(Type::Own(name, args)) => self
                .own
                .get(name, args.len())
                .is_some_and(|t| t.readonly_all),
            _ => false,
        }
    }
}
