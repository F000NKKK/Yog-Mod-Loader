//! Direct consumption of a checked bundled channel async sequence. The
//! reader's existing receive future owns the wait; no iterator Task or
//! per-element completion allocation is introduced by this lowering.

use std::fmt::Write;
use yog_script_analyze::{
    Type,
    ast::{Binding, Stmt},
};
use yog_script_ids::system::{ASYNC_ENUMERABLE, CANCELLATION_TOKEN, CHANNEL_READER};

use super::super::control_flow::Flow;
use super::{ReadyBody, Result, copy_value, emit};

impl ReadyBody<'_> {
    pub(in crate::native::ready_task) fn channel_foreach(
        &mut self,
        statement: &Stmt,
        code: &mut String,
    ) -> Result<bool> {
        let Stmt::Foreach {
            ty,
            binding: Binding::One(name),
            iter,
            body,
            mutable: false,
            awaits: true,
        } = statement
        else {
            return Ok(false);
        };
        let Some(call) = self.endpoint_call(iter)? else {
            return Err(
                "native await foreach requires a bundled ChannelReader.ReadAllAsync call".into(),
            );
        };
        if !self.types.library_channel_iteration()
            || call.endpoint.owner != CHANNEL_READER
            || call.name != "ReadAllAsync"
            || *call.result != Type::Own(ASYNC_ENUMERABLE.into(), vec![call.item.clone()])
            || self.types.item(iter) != Some(call.item)
        {
            return Err(
                "native await foreach requires the exact bundled copy-valued channel sequence"
                    .into(),
            );
        }
        let item = self.value_type(call.item)?;
        if let Some(written) = ty
            && copy_value::declaration(self.scope, written)? != item
        {
            return Err(
                "native await foreach binding requires the exact copy-valued item type".into(),
            );
        }
        let token = match call.args {
            [] if call.taken.is_empty() => None,
            [token] if call.taken == [Type::own(CANCELLATION_TOKEN)] => Some(
                self.token_expression(&token.value)?
                    .ok_or("native await foreach requires a bundled cancellation token")?,
            ),
            _ => return Err("unsupported native channel iteration overload".into()),
        };
        let receiver = call.receiver;
        self.check_new_local(&name.text)?;
        let local = emit::ident("v", &name.text)?;
        // Bind the checked endpoint once, including a temporary root.Reader
        // handle. Borrow it throughout the loop instead of cloning on each
        // iteration. Break/continue drop no pending receive.
        self.suspends.set(true);
        // A body consisting solely of a return cannot visit a second
        // element. Lower the one receive directly, avoiding a never-loop.
        let control = if single_return(body) { "if" } else { "while" };
        let _ = writeln!(code, "{{ let ys_reader = &{receiver};");
        let receive = if let Some(token) = token {
            let _ = writeln!(code, "let ys_token = &{token};");
            "ys_reader.read_next_cancellable(ys_token).await?"
        } else {
            "ys_reader.read_next().await"
        };
        let _ = writeln!(code, "{control} let Some({local}) = {receive} {{");
        self.locals.insert(name.text.clone());
        let result = self.scalar_scope(body, code, Flow::ChannelLoop);
        self.locals.remove(&name.text);
        result?;
        code.push_str("}\n}\n");
        Ok(true)
    }
}

/// Only exact single-return bodies are short-circuited. Other bodies may
/// continue or execute condition-dependent work and keep their loop.
fn single_return(body: &Stmt) -> bool {
    match body {
        Stmt::Return(Some(_), _) => true,
        Stmt::Block(block) => matches!(block.stmts.as_slice(), [Stmt::Return(Some(_), _)]),
        _ => false,
    }
}
