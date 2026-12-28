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
            || replacement.pass.is_some()
            || place.name.is_some()
            || replacement.name.is_some()
            || !self.exchangeable_field(&place.value)
            || !self.fresh_exchange_list(&place.value, &replacement.value)
        {
            self.report.error(script_problem::BORROW, call.span,
                "Memory.Replace requires a mutable private owned list field and an exact fresh empty list");
            return;
        }
        self.types.ownership_exchanges.insert(Types::key_of(call));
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

    fn fresh_exchange_list(&self, place: &Expr, replacement: &Expr) -> bool {
        let Some(ty) = self.types.of(place) else {
            return false;
        };
        matches!(
            self.types.collections().checked(ty),
            Some((CollectionKind::List, _))
        ) && self.types.of(replacement) == Some(ty)
            && self.types.conversion(replacement).is_none()
            && self.types.recast(replacement).is_none()
            && matches!(&replacement.kind, ExprKind::New {ty: Some(_), args, init, items}
                if args.as_deref().unwrap_or_default().is_empty() && init.is_empty() && items.is_empty())
    }
}
