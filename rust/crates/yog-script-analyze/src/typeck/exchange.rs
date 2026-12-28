//! Ownership exchange is not an ordinary by-value collection alias.
use super::{Checker, MethodUse, Type, Types};
use crate::{
    CollectionKind,
    ast::{Arg, Expr, ExprKind, Pass},
};
use yog_ids::script_problem;
use yog_script_ids::{
    members::REPLACE,
    system::{MEMORY, ROOT},
};

impl Checker<'_, '_, '_> {
    pub(super) fn check_ownership_exchange(&mut self, call: &Expr, used: &MethodUse, args: &[Arg]) {
        if used.owner.as_deref() != Some(MEMORY)
            || used.owner_arity != 0
            || used.name != REPLACE
            || used.generics != 1
            || used.overload != 0
            || used.extension
            || !self.own.get(MEMORY, 0).is_some_and(|ty| ty.library)
            || !self
                .own
                .namespaces
                .get(MEMORY)
                .is_some_and(|ns| ns == &[ROOT])
        {
            return;
        }
        let [place, replacement] = args else {
            return;
        };
        if place.pass != Some(Pass::Ref)
            || place.name.is_some()
            || replacement.name.is_some()
            || !self.exchangeable_field(&place.value)
            || !self.exchange_list(&place.value, replacement)
        {
            self.report.error(script_problem::BORROW, call.span,
                "Memory.Replace requires a mutable private owned list field and an exact fresh empty list or a moved owned list local");
            return;
        }
        let key = Types::key_of(call);
        self.types.ownership_exchanges.insert(key);
        if replacement.pass == Some(Pass::Move) {
            self.types
                .moved_exchange_sites
                .insert(key, replacement.value.span);
        }
    }

    fn exchangeable_field(&self, place: &Expr) -> bool {
        let (Some(Type::Own(receiver, args)), Some(owner)) =
            (self.this.as_ref(), self.access_owner.as_ref())
        else {
            return false;
        };
        if self.readonly_this || owner.name != *receiver || owner.arity != args.len() {
            return false;
        }
        let name = match &place.kind {
            ExprKind::Ident(name) if self.local(name).is_none() => name.as_str(),
            ExprKind::Member {
                expr,
                name,
                safe: false,
            } if matches!(expr.kind, ExprKind::This) => name.text.as_str(),
            _ => return false,
        };
        self.own.of_key(owner).is_some_and(|owner| {
            owner.declaration_count == 1
                && !owner.readonly_all
                && owner.exchangeable_fields.contains(name)
        })
    }

    fn exchange_list(&self, place: &Expr, replacement: &Arg) -> bool {
        let value = &replacement.value;
        let Some(ty) = self.types.of(place) else {
            return false;
        };
        matches!(
            self.types.collections().checked(ty),
            Some((CollectionKind::List, _))
        ) && self.types.of(value) == Some(ty)
            && self.types.conversion(value).is_none()
            && self.types.recast(value).is_none()
            && match replacement.pass {
                None => self.types.fresh_exchange_list(value),
                Some(Pass::Move) => {
                    matches!(&value.kind, ExprKind::Ident(name) if self.local(name).is_some())
                }
                _ => false,
            }
    }
}
