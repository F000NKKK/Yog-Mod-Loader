//! Fuse immediately awaited, checked channel intrinsics into their caller's
//! frame. The shared runtime owns the queue and its wake registrations.

use yog_script_analyze::{
    Type,
    ast::{self, Expr, ExprKind, TypeKind},
};
use yog_script_ids::system::{CHANNEL_READER, CHANNEL_WRITER, TASK};

use super::{ReadyBody, Result, emit, is_scalar, numeric_type};

pub(super) struct Endpoint {
    owner: &'static str,
    scalar: String,
}

impl Endpoint {
    pub(super) fn from_source(ty: &ast::Type) -> Result<Option<Self>> {
        let TypeKind::Path { path, args } = &ty.kind else {
            return Ok(None);
        };
        let owner = match path.as_slice() {
            [name] if name.text == CHANNEL_READER => CHANNEL_READER,
            [name] if name.text == CHANNEL_WRITER => CHANNEL_WRITER,
            _ => return Ok(None),
        };
        let [item] = args.as_slice() else {
            return Err("native channel endpoint requires one scalar item".into());
        };
        let scalar = emit::decl_type(item)?;
        if !is_scalar(&scalar) {
            return Err("native channel endpoint requires one supported scalar item".into());
        }
        Ok(Some(Self { owner, scalar }))
    }

    pub(super) fn rust_type(&self) -> String {
        format!("::yog_script_runtime::{}<{}>", self.owner, self.scalar)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AwaitKind {
    Statement,
    Expression,
}

impl ReadyBody<'_> {
    pub(super) fn channel_await(&self, value: &Expr, kind: AwaitKind) -> Result<Option<String>> {
        let ExprKind::Call { callee, args } = &value.kind else {
            return Ok(None);
        };
        let ExprKind::Member {
            expr,
            name,
            safe: false,
        } = &callee.kind
        else {
            return Ok(None);
        };
        let ExprKind::Ident(receiver) = &expr.kind else {
            return Ok(None);
        };
        let Some(endpoint) = self.channel_inputs.get(receiver) else {
            return Ok(None);
        };
        let method = self
            .types
            .method(value)
            .ok_or("native channel await requires a resolved method")?;
        let Type::Own(owner, items) = self.checked(expr)? else {
            return Err("native channel await requires a checked endpoint".into());
        };
        let [item] = items.as_slice() else {
            return Err("native channel await requires one checked item type".into());
        };
        if !self.runtime_linked
            || !self.types.library_channels()
            || !self.types.is_local(expr)
            || owner != endpoint.owner
            || numeric_type(item)? != endpoint.scalar
            || method.owner.as_deref() != Some(endpoint.owner)
            || method.owner_arity != 1
            || method.name != name.text
            || method.extension
            || method.generics != 0
            || method.rest_from.is_some()
            || args
                .iter()
                .any(|arg| arg.pass.is_some() || arg.name.is_some())
        {
            return Err("native channel await requires the bundled endpoint method".into());
        }
        let receiver = emit::ident("v", receiver)?;
        let result_type = self.checked(value)?;
        let task_type = |items| Type::Own(TASK.to_owned(), items);
        let rendered = match (endpoint.owner, name.text.as_str(), kind, args.as_slice()) {
            (CHANNEL_READER, "ReadAsync", AwaitKind::Expression, [])
                if method.taken.is_empty() && *result_type == task_type(vec![item.clone()]) =>
            {
                format!("({receiver}.read().await?)")
            }
            (CHANNEL_READER, "WaitToReadAsync", AwaitKind::Expression, [])
                if method.taken.is_empty() && *result_type == task_type(vec![Type::Bool]) =>
            {
                format!("({receiver}.wait_to_read().await)")
            }
            (CHANNEL_WRITER, "WriteAsync", AwaitKind::Statement, [arg])
                if method.taken.as_slice() == std::slice::from_ref(item)
                    && self.checked(&arg.value)? == item
                    && *result_type == task_type(Vec::new()) =>
            {
                format!("{receiver}.write({}).await?", self.scalar(&arg.value)?)
            }
            _ => return Err("unsupported native immediately awaited channel operation".into()),
        };
        self.uses_channel.set(true);
        Ok(Some(rendered))
    }
}
