//! Scoped scalar control flow shares one checked async frame. A labeled
//! result block is used only when an ordinary branch exits early; eager
//! methods retain their value-sized task and pending methods settle once.

use std::fmt::Write;
use yog_script_analyze::{
    Type,
    ast::{Binding, Expr, Stmt},
};

use super::{ReadyBody, Result};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Flow {
    Branch,
    ScalarLoop,
    ChannelLoop,
}

impl ReadyBody<'_> {
    pub(super) fn scalar_control(&mut self, statement: &Stmt, code: &mut String) -> Result<bool> {
        if !matches!(
            statement,
            Stmt::If { .. } | Stmt::Block(_) | Stmt::While { .. }
        ) {
            return Ok(false);
        }
        self.scoped_statement(statement, code, Flow::Branch)?;
        Ok(true)
    }

    /// Only scalar scoped locals are introduced; outer scalar mutations
    /// survive in the enclosing frame. Restore compiler bindings, not
    /// runtime values, after either branch or a loop body.
    pub(super) fn scalar_scope(
        &mut self,
        body: &Stmt,
        code: &mut String,
        flow: Flow,
    ) -> Result<()> {
        let locals = self.locals.clone();
        let mutable_scalars = self.mutable_scalars.clone();
        let result = match body {
            Stmt::Block(block) => block
                .stmts
                .iter()
                .try_for_each(|statement| self.scoped_statement(statement, code, flow)),
            statement => self.scoped_statement(statement, code, flow),
        };
        self.locals = locals;
        self.mutable_scalars = mutable_scalars;
        result
    }

    fn scoped_statement(&mut self, statement: &Stmt, code: &mut String, flow: Flow) -> Result<()> {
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
                    return Err("native async branch condition must be bool".into());
                }
                let _ = writeln!(code, "if {} {{", self.scalar(cond)?);
                self.scalar_scope(then, code, flow)?;
                code.push_str("}\n");
                if let Some(otherwise) = otherwise {
                    code.push_str("else {\n");
                    self.scalar_scope(otherwise, code, flow)?;
                    code.push_str("}\n");
                }
                Ok(())
            }
            Stmt::Block(_) => {
                code.push_str("{\n");
                self.scalar_scope(statement, code, flow)?;
                code.push_str("}\n");
                Ok(())
            }
            Stmt::While { cond, body } => self.scalar_while(cond, body, code, flow),
            Stmt::Break(_) if flow != Flow::Branch => {
                code.push_str("break;\n");
                Ok(())
            }
            Stmt::Continue(_) if flow != Flow::Branch => {
                code.push_str("continue;\n");
                Ok(())
            }
            Stmt::Return(Some(value), _) => {
                let value = self.return_scalar(value)?;
                match flow {
                    // A channel loop always has a runtime frame.
                    Flow::ChannelLoop => {
                        let _ = writeln!(code, "return Ok({value});");
                    }
                    Flow::Branch | Flow::ScalarLoop => {
                        self.early_return = true;
                        let _ = writeln!(code, "break 'ys_result {value};");
                    }
                }
                Ok(())
            }
            Stmt::Assign { .. } | Stmt::Expr(_) | Stmt::Foreach { awaits: true, .. } => {
                self.statement(statement, code)
            }
            _ => Err("unsupported native statement in scoped async control flow".into()),
        }
    }

    /// Evaluate the checked condition on every iteration, including after
    /// continue and after a suspended body. No scheduler is introduced for
    /// purely eager scalar loops.
    fn scalar_while(
        &mut self,
        cond: &Expr,
        body: &Stmt,
        code: &mut String,
        outer: Flow,
    ) -> Result<()> {
        if self.checked(cond)? != &Type::Bool {
            return Err("native async loop condition must be bool".into());
        }
        let flow = match outer {
            Flow::ChannelLoop => Flow::ChannelLoop,
            Flow::Branch | Flow::ScalarLoop => Flow::ScalarLoop,
        };
        let _ = writeln!(code, "while {} {{", self.scalar(cond)?);
        self.scalar_scope(body, code, flow)?;
        code.push_str("}\n");
        Ok(())
    }
}

/// Prove a terminal branch/block returns along every path. No inference
/// from arbitrary loops or exceptions; a missing else needs a final return.
pub(super) fn returns_on_all_paths(statement: &Stmt) -> bool {
    match statement {
        Stmt::Return(Some(_), _) => true,
        Stmt::If {
            then,
            otherwise: Some(otherwise),
            ..
        } => returns_on_all_paths(then) && returns_on_all_paths(otherwise),
        Stmt::Block(block) => block.stmts.last().is_some_and(returns_on_all_paths),
        _ => false,
    }
}
