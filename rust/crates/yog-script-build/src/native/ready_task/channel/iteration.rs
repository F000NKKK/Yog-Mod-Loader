//! Direct consumption of a checked bundled channel async sequence. The
//! reader's existing receive future owns the wait; no iterator Task or
//! per-element completion allocation is introduced by this lowering.

use std::fmt::Write;
use yog_script_analyze::{
    Type,
    ast::{Binding, Stmt},
};
use yog_script_ids::system::{ASYNC_ENUMERABLE, CANCELLATION_TOKEN, CHANNEL_READER};

use super::{ReadyBody, Result, emit, task_scalar};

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
                "native await foreach requires the exact bundled scalar channel sequence".into(),
            );
        }
        let scalar = task_scalar(call.item)?;
        if let Some(written) = ty
            && emit::decl_type(written)? != scalar
        {
            return Err("native await foreach binding requires the exact scalar item type".into());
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
        let result = self.channel_loop_scope(body, code);
        self.locals.remove(&name.text);
        result?;
        code.push_str("}\n}\n");
        Ok(true)
    }

    /// The supported control-flow subset uses only scalar scoped locals;
    /// all outer mutable scalars remain in the enclosing frame. Restoring
    /// bindings is a compiler operation, not a runtime copy.
    fn channel_loop_scope(&mut self, body: &Stmt, code: &mut String) -> Result<()> {
        let locals = self.locals.clone();
        let mutable_scalars = self.mutable_scalars.clone();
        let result = match body {
            Stmt::Block(block) => block
                .stmts
                .iter()
                .try_for_each(|statement| self.channel_loop_statement(statement, code)),
            statement => self.channel_loop_statement(statement, code),
        };
        self.locals = locals;
        self.mutable_scalars = mutable_scalars;
        result
    }

    fn channel_loop_statement(&mut self, statement: &Stmt, code: &mut String) -> Result<()> {
        match statement {
            Stmt::Local {
                ty: None,
                binding: Binding::One(name),
                value: Some(value),
                mutable,
            } => self.scalar_local(&name.text, value, *mutable, code),
            Stmt::If {
                cond,
                then,
                otherwise,
            } => {
                if self.checked(cond)? != &Type::Bool {
                    return Err("native async loop condition must be bool".into());
                }
                let _ = writeln!(code, "if {} {{", self.scalar(cond)?);
                self.channel_loop_scope(then, code)?;
                code.push_str("}\n");
                if let Some(otherwise) = otherwise {
                    code.push_str("else {\n");
                    self.channel_loop_scope(otherwise, code)?;
                    code.push_str("}\n");
                }
                Ok(())
            }
            Stmt::Block(_) => {
                code.push_str("{\n");
                self.channel_loop_scope(statement, code)?;
                code.push_str("}\n");
                Ok(())
            }
            Stmt::Break(_) => {
                code.push_str("break;\n");
                Ok(())
            }
            Stmt::Continue(_) => {
                code.push_str("continue;\n");
                Ok(())
            }
            Stmt::Return(Some(value), _) => {
                // A channel loop already requires the enclosing runtime
                // frame. Returning settles it directly (no child Task,
                // no second receive, and no fall-through work).
                let value = self.return_scalar(value)?;
                let _ = writeln!(code, "return Ok({value});");
                Ok(())
            }
            Stmt::Assign { .. } | Stmt::Expr(_) | Stmt::Foreach { awaits: true, .. } => {
                self.statement(statement, code)
            }
            _ => Err("unsupported native statement in channel await foreach".into()),
        }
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
