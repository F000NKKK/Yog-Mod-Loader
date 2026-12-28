//! Language-level construction of an owned runtime channel.
use super::{Binding, ReadyBody, Result};
use yog_script_analyze::{
    Type,
    ast::{Arg, Expr, ExprKind},
};
use yog_script_ids::system::{BOUNDED_CHANNEL_FULL_MODE, CHANNEL};

impl ReadyBody<'_> {
    pub(super) fn channel_factory(&mut self, value: &Expr) -> Result<Option<(Binding, String)>> {
        let Some(binding) = Binding::from_checked(self.scope, self.checked(value)?)? else {
            return Ok(None);
        };
        if binding.owner != CHANNEL {
            return Ok(None);
        }
        let ExprKind::Call { callee, args } = &value.kind else {
            return Err("native channel locals require fresh construction".into());
        };
        let callee = match &callee.kind {
            ExprKind::TypeArgs { expr, args } => {
                let [item] = args.as_slice() else {
                    return Err("native channel factory requires one written item type".into());
                };
                if super::copy_value::declaration(self.scope, item)? != binding.item_layout {
                    return Err("native channel factory written item type differs".into());
                }
                expr.as_ref()
            }
            _ => callee.as_ref(),
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Err("native channel requires a checked factory call".into());
        };
        let method = self
            .types
            .method(value)
            .ok_or("native channel requires a resolved factory")?;
        let Type::Own(_, items) = self.checked(value)? else {
            unreachable!()
        };
        if !self.runtime_linked
            || !self.types.library_channel_factory()
            || !matches!(&expr.kind, ExprKind::Ident(owner) if owner == CHANNEL)
            || self.types.is_local(expr)
            || method.owner.as_deref() != Some(CHANNEL)
            || method.owner_arity != 0
            || method.name != name.text
            || method.extension
            || method.generics != 1
            || method.type_args != *items
            || method.rest_from.is_some()
            || args
                .iter()
                .any(|arg| arg.name.is_some() || arg.pass.is_some())
        {
            return Err("native channel requires the exact bundled factory".into());
        }
        let item = &binding.item_layout;
        let root = format!("::yog_script_runtime::Channel::<{item}>");
        let rendered = match (name.text.as_str(), args.as_slice()) {
            ("CreateUnbounded", []) if method.params.is_empty() => format!("{root}::unbounded()"),
            ("CreateBounded", [capacity] | [capacity, _])
                if method.params == [Type::I32, Type::own(BOUNDED_CHANNEL_FULL_MODE)]
                    && self.checked(&capacity.value)? == &Type::I32 =>
            {
                let mode = if let [_, mode] = args.as_slice() {
                    self.full_mode(mode)?
                } else {
                    "Wait"
                };
                let capacity = self.copy_expression(&capacity.value)?;
                self.checks_failure = true;
                format!(
                    "{root}::create_bounded({capacity}, ::yog_script_runtime::BoundedChannelFullMode::{mode})?"
                )
            }
            _ => return Err("unsupported native channel factory overload".into()),
        };
        Ok(Some((binding, rendered)))
    }

    fn full_mode(&self, arg: &Arg) -> Result<&'static str> {
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &arg.value.kind
        else {
            return Err("native channel full mode requires a bundled enum case".into());
        };
        if !matches!(&expr.kind, ExprKind::Ident(owner) if owner == BOUNDED_CHANNEL_FULL_MODE)
            || self.types.is_local(expr)
            || self.checked(&arg.value)? != &Type::own(BOUNDED_CHANNEL_FULL_MODE)
        {
            return Err("native channel full mode requires a bundled enum case".into());
        }
        match name.text.as_str() {
            "Wait" => Ok("Wait"),
            "DropNewest" => Ok("DropNewest"),
            "DropOldest" => Ok("DropOldest"),
            "DropWrite" => Ok("DropWrite"),
            _ => Err("unsupported native channel full mode".into()),
        }
    }
}
