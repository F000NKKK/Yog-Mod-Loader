//! A local a lambda captures and something changes, as C#'s compiler
//! keeps one: in a cell (the runtime's `Ref<T>`, `x.value`) both the code
//! and the lambda reach — Java's lambdas capture only what never changes.

use std::collections::HashSet;

use yog_script_analyze::ast::{Expr, ExprKind, LambdaBody, Pass, Stmt};

/// The exact local declarations captured and changed by the body's lambdas.
pub(crate) fn boxed_locals(stmts: &[Stmt], types: &yog_script_analyze::Types) -> HashSet<usize> {
    let mut seen = Seen {
        types,
        declared: HashSet::new(),
        captured: HashSet::new(),
        changed: HashSet::new(),
    };
    stmts.iter().for_each(|s| seen.stmt(s, false));
    seen.declared
        .into_iter()
        .filter(|id| seen.captured.contains(id) && seen.changed.contains(id))
        .collect()
}
struct Seen<'a> {
    types: &'a yog_script_analyze::Types,
    declared: HashSet<usize>,
    captured: HashSet<usize>,
    changed: HashSet<usize>,
}
impl Seen<'_> {
    fn declare(&mut self, binding: &yog_script_analyze::ast::Binding, inside: bool) {
        use yog_script_analyze::{Types, ast::Binding};
        if inside {
            return;
        }
        match binding {
            Binding::One(n) => {
                self.declared.insert(Types::binding_id(n));
            }
            Binding::Tuple(names) => {
                self.declared.extend(
                    names
                        .iter()
                        .filter(|n| !Binding::is_discard(n))
                        .map(Types::binding_id),
                );
            }
        }
    }
}

impl Seen<'_> {
    /// A local function's code: reaching the block's locals as a lambda's does.
    fn local_function(&mut self, d: &yog_script_analyze::ast::Decl) {
        let yog_script_analyze::ast::DeclKind::Method(m) = &d.kind else {
            return;
        };
        match &m.body {
            Some(yog_script_analyze::ast::MethodBody::Expr(x)) => self.expr(x, true),
            Some(yog_script_analyze::ast::MethodBody::Block(b)) => {
                b.stmts.iter().for_each(|s| self.stmt(s, true));
            }
            None => {}
        }
    }

    /// A `switch` statement: its value, its guards, its sections.
    fn switch(&mut self, expr: &Expr, sections: &[yog_script_analyze::ast::Section], inside: bool) {
        self.expr(expr, inside);
        for s in sections {
            for (_, guard) in s.labels.iter().flatten() {
                if let Some(g) = guard {
                    self.expr(g, inside);
                }
            }
            s.body.iter().for_each(|x| self.stmt(x, inside));
        }
    }

    fn stmt(&mut self, s: &Stmt, inside: bool) {
        match s {
            Stmt::Function(d) => self.local_function(d),
            Stmt::Goto(yog_script_analyze::ast::Goto::Case(v), _) => self.expr(v, inside),
            Stmt::Goto(..) | Stmt::Label(_) => {}
            Stmt::Switch { expr, sections } => self.switch(expr, sections, inside),
            Stmt::Local { binding, value, .. } => {
                self.declare(binding, inside);
                if let Some(v) = value {
                    self.expr(v, inside);
                }
            }
            Stmt::Assign { place, value, .. } => {
                self.changed_place(place);
                self.expr(place, inside);
                self.expr(value, inside);
            }
            Stmt::If {
                cond,
                then,
                otherwise,
            } => {
                self.expr(cond, inside);
                self.stmt(then, inside);
                if let Some(o) = otherwise {
                    self.stmt(o, inside);
                }
            }
            Stmt::Foreach {
                binding,
                iter,
                body,
                ..
            } => {
                self.declare(binding, inside);
                self.expr(iter, inside);
                self.stmt(body, inside);
            }
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                for s in [init, step].into_iter().flatten() {
                    self.stmt(s, inside);
                }
                if let Some(c) = cond {
                    self.expr(c, inside);
                }
                self.stmt(body, inside);
            }
            Stmt::While { cond, body } | Stmt::DoWhile { body, cond } => {
                self.expr(cond, inside);
                self.stmt(body, inside);
            }
            Stmt::Block(b) | Stmt::Unsafe(b, _) | Stmt::Checked(b, _) => {
                b.stmts.iter().for_each(|s| self.stmt(s, inside))
            }
            Stmt::Lock { target, body, .. } => {
                self.expr(target, inside);
                self.stmt(body, inside);
            }
            Stmt::Return(v, _) | Stmt::Skip(v, _) | Stmt::Yield(v, _) => {
                if let Some(v) = v {
                    self.expr(v, inside);
                }
            }
            Stmt::Expr(e) | Stmt::Value(e) => self.expr(e, inside),
            Stmt::Break(_) | Stmt::Continue(_) => {}
        }
    }

    /// `e`, `inside` a lambda (what it names captured).
    fn expr(&mut self, e: &Expr, inside: bool) {
        match &e.kind {
            ExprKind::Ident(_) if inside => {
                if let Some(id) = self.types.local_binding(e) {
                    self.captured.insert(id);
                }
            }
            ExprKind::Lambda { body, .. } => match body {
                LambdaBody::Expr(x) => self.expr(x, true),
                LambdaBody::Block(stmts) => stmts.iter().for_each(|s| self.stmt(s, true)),
            },
            ExprKind::Unary { op, expr } if op.steps() => {
                self.changed_place(expr);
                self.expr(expr, inside);
            }
            ExprKind::Call { args, .. }
            | ExprKind::New {
                args: Some(args), ..
            } => {
                for a in args {
                    if matches!(a.pass, Some(Pass::Ref | Pass::Out)) {
                        self.changed_place(&a.value);
                    }
                }
                e.each_child(|c| self.expr(c, inside));
            }
            _ => e.each_child(|c| self.expr(c, inside)),
        }
    }

    /// `place` written: a local's name changed.
    fn changed_place(&mut self, place: &Expr) {
        if let Some(id) = self.types.local_binding(place) {
            self.changed.insert(id);
        }
    }
}
