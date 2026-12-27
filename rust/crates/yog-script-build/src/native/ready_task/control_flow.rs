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
    SteppedLoop { label: usize, in_channel: bool },
}

impl Flow {
    fn in_channel(self) -> bool {
        matches!(
            self,
            Self::ChannelLoop
                | Self::SteppedLoop {
                    in_channel: true,
                    ..
                }
        )
    }

    fn ordinary_loop(self) -> Self {
        if self.in_channel() {
            Self::ChannelLoop
        } else {
            Self::ScalarLoop
        }
    }
}

impl ReadyBody<'_> {
    pub(super) fn scalar_control(&mut self, statement: &Stmt, code: &mut String) -> Result<bool> {
        if !matches!(
            statement,
            Stmt::If { .. }
                | Stmt::Block(_)
                | Stmt::While { .. }
                | Stmt::For { .. }
                | Stmt::DoWhile { .. }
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
        let mutable_values = self.mutable_values.clone();
        let result = match body {
            Stmt::Block(block) => block
                .stmts
                .iter()
                .try_for_each(|statement| self.scoped_statement(statement, code, flow)),
            statement => self.scoped_statement(statement, code, flow),
        };
        self.locals = locals;
        self.mutable_values = mutable_values;
        result
    }

    fn scoped_statement(&mut self, statement: &Stmt, code: &mut String, flow: Flow) -> Result<()> {
        match statement {
            Stmt::Local {
                ty: None,
                binding: Binding::One(name),
                value: Some(value),
                mutable,
            } => self.value_local(&name.text, value, *mutable, code),
            Stmt::If {
                cond,
                then,
                otherwise,
            } => {
                if self.checked(cond)? != &Type::Bool {
                    return Err("native async branch condition must be bool".into());
                }
                let _ = writeln!(code, "if {} {{", self.copy_expression(cond)?);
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
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => self.scalar_for(
                (init.as_deref(), cond.as_ref(), step.as_deref()),
                body,
                code,
                flow,
            ),
            Stmt::DoWhile { body, cond } => self.scalar_do(body, cond, code, flow),
            Stmt::Break(_) if flow != Flow::Branch => {
                if let Flow::SteppedLoop { label, .. } = flow {
                    let _ = writeln!(code, "break '_ys_loop_{label};");
                    return Ok(());
                }
                code.push_str("break;\n");
                Ok(())
            }
            Stmt::Continue(_) if flow != Flow::Branch => {
                if let Flow::SteppedLoop { label, .. } = flow {
                    let _ = writeln!(code, "break '_ys_step_{label};");
                    return Ok(());
                }
                code.push_str("continue;\n");
                Ok(())
            }
            Stmt::Return(None, _) => self.void_return(code, flow.in_channel()),
            Stmt::Return(Some(value), _) => {
                let value = self.return_value(value)?;
                // A channel loop always has a runtime frame.
                if flow.in_channel() {
                    let _ = writeln!(code, "return Ok({value});");
                } else {
                    self.early_return = true;
                    let _ = writeln!(code, "break 'ys_result {value};");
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
        let flow = outer.ordinary_loop();
        let _ = writeln!(code, "while {} {{", self.copy_expression(cond)?);
        self.scalar_scope(body, code, flow)?;
        code.push_str("}\n");
        Ok(())
    }

    /// The initializer owns a lexical scope shared by the test and step.
    /// Continue must execute the step, but break and return must not.
    fn scalar_for(
        &mut self,
        header: (Option<&Stmt>, Option<&Expr>, Option<&Stmt>),
        body: &Stmt,
        code: &mut String,
        outer: Flow,
    ) -> Result<()> {
        let locals = self.locals.clone();
        let mutable = self.mutable_values.clone();
        code.push_str("{\n");
        let (init, cond, step) = header;
        let result = (|| {
            if let Some(init) = init {
                self.scoped_statement(init, code, Flow::Branch)?;
            }
            let label = code.len();
            if let Some(cond) = cond {
                if self.checked(cond)? != &Type::Bool {
                    return Err("native async for condition must be bool".into());
                }
                let _ = writeln!(
                    code,
                    "'_ys_loop_{label}: while {} {{",
                    self.copy_expression(cond)?
                );
            } else {
                let _ = writeln!(code, "'_ys_loop_{label}: loop {{");
            }
            self.stepped_body(body, code, outer, label)?;
            if let Some(step) = step {
                self.scoped_statement(step, code, Flow::Branch)?;
            }
            code.push_str("}\n}\n");
            Ok(())
        })();
        self.locals = locals;
        self.mutable_values = mutable;
        result
    }

    /// The body executes before the first condition, even if it is false.
    /// A continued iteration still evaluates its checked condition.
    fn scalar_do(
        &mut self,
        body: &Stmt,
        cond: &Expr,
        code: &mut String,
        outer: Flow,
    ) -> Result<()> {
        if self.checked(cond)? != &Type::Bool {
            return Err("native async do-while condition must be bool".into());
        }
        let label = code.len();
        let _ = writeln!(code, "'_ys_loop_{label}: loop {{");
        self.stepped_body(body, code, outer, label)?;
        let _ = writeln!(code, "if !({}) {{ break; }}", self.copy_expression(cond)?);
        code.push_str("}\n");
        Ok(())
    }

    /// The labeled block is a control-flow edge, not a closure or task;
    /// leaving it runs the step/condition in the same frame.
    fn stepped_body(
        &mut self,
        body: &Stmt,
        code: &mut String,
        outer: Flow,
        label: usize,
    ) -> Result<()> {
        let _ = writeln!(code, "'_ys_step_{label}: {{");
        self.scalar_scope(
            body,
            code,
            Flow::SteppedLoop {
                label,
                in_channel: outer.in_channel(),
            },
        )?;
        code.push_str("}\n");
        Ok(())
    }
}

/// Prove a terminal branch/block returns along every path. No inference
/// from arbitrary loops or exceptions; a missing else needs a final return.
pub(super) fn returns_on_all_paths(statement: &Stmt) -> bool {
    match statement {
        Stmt::Return(_, _) => true,
        Stmt::If {
            then,
            otherwise: Some(otherwise),
            ..
        } => returns_on_all_paths(then) && returns_on_all_paths(otherwise),
        Stmt::Block(block) => block.stmts.last().is_some_and(returns_on_all_paths),
        _ => false,
    }
}
