//! Dropping, as Rust's (`ys.md`, "Dropping"): a local holding an
//! `IDisposable` is disposed when its scope ends, however it ends (C#'s
//! `using`, implicit) — the rest of its block in `try`, `Dispose()` in
//! `finally`. One moved on (`move x`) or returned is the new owner's to
//! drop, and isn't disposed here.

use yog_script_analyze::Type;
use yog_script_analyze::ast::{Binding, Expr, ExprKind, MethodBody, Pass, Stmt};
use yog_script_ids::java::{FINALLY, IF, NULL, TRY};
use yog_script_ids::system::DISPOSABLE;

use crate::Gen;

pub(crate) struct DropLocal<'a> {
    name: &'a str,
    transfers: bool,
}

impl DropLocal<'_> {
    pub(crate) fn is_untransferred(&self) -> bool {
        !self.transfers
    }
}

impl Gen<'_> {
    /// A disposable local needs cleanup on every path where it still
    /// owns its value. Direct adjacent returns transfer without a guard.
    pub(crate) fn dropped_local<'s>(&self, s: &'s Stmt, rest: &[Stmt]) -> Option<DropLocal<'s>> {
        let Stmt::Local {
            binding: Binding::One(n),
            value: Some(v),
            ..
        } = s
        else {
            return None;
        };
        let t = self.types.of(v)?;
        if !self.is_disposable(t)
            || matches!(rest, [Stmt::Return(Some(e), _)] if is_name(e, &n.text))
        {
            return None;
        }
        Some(DropLocal {
            name: &n.text,
            transfers: rest.iter().any(|r| hands_on(r, &n.text)),
        })
    }

    /// The owned reference, even if a mutable capture is represented as a cell.
    fn disposable_reference(&self, name: &str) -> String {
        let local = Self::ident(name);
        if self.cells.contains(name) {
            format!("{local}.value")
        } else {
            local
        }
    }

    /// A flag is only needed when the source can transfer ownership.
    /// No-transfer scopes need no ownership flag; normal cleanup stays allocation-free.
    pub(crate) fn dropping(&mut self, plan: DropLocal<'_>, rest: impl FnOnce(&mut Self)) {
        let local = self.disposable_reference(plan.name);
        let flag = plan.transfers.then(|| self.temp());
        if let Some(flag) = &flag {
            self.code.line(format!("boolean {flag} = true;"));
            self.drop_flags.push((plan.name.to_owned(), flag.clone()));
        }
        // Keep the initiating failure when a cleanup also fails. The
        // normal path still needs no exception wrapper or allocation.
        self.drop_ids += 1;
        let id = self.drop_ids;
        let primary = format!("$dropPrimary{id}");
        let body_error = format!("$dropBodyError{id}");
        let cleanup_error = format!("$dropCleanupError{id}");
        self.code
            .line(format!("java.lang.Throwable {primary} = {NULL};"));
        self.code.open(TRY);
        rest(self);
        self.code.close("");
        self.code.open(format!(
            "catch (java.lang.RuntimeException | java.lang.Error {body_error})"
        ));
        self.code.line(format!("{primary} = {body_error};"));
        self.code.line(format!("throw {body_error};"));
        self.code.close("");
        self.code.open(FINALLY);
        let condition = flag.as_ref().map_or_else(
            || format!("{local} != {NULL}"),
            |flag| format!("{flag} && {local} != {NULL}"),
        );
        self.code.open(format!("{IF} ({condition})"));
        self.code.open(TRY);
        self.code.line(format!("{local}.{DISPOSE}();"));
        self.code.close("");
        self.code.open(format!(
            "catch (java.lang.RuntimeException | java.lang.Error {cleanup_error})"
        ));
        self.code
            .line(format!("{IF} ({primary} == {NULL}) throw {cleanup_error};"));
        self.code.line(format!(
            "{IF} ({primary} != {cleanup_error}) {primary}.addSuppressed({cleanup_error});"
        ));
        self.code.close("");
        self.code.close("");
        self.code.close("");
        if flag.is_some() {
            self.drop_flags.pop();
        }
    }

    /// Transfer the local at expression-evaluation time, not merely when
    /// some other branch contains a move. No wrapper object or boxing.
    pub(crate) fn transfer_drop(&self, value: &Expr, rendered: String) -> String {
        match self.drop_flag(value) {
            Some(flag) => format!("(({flag} = false) ? {NULL} : {rendered})"),
            None => rendered,
        }
    }

    /// An explicitly reassigned moved local owns its new value again.
    pub(crate) fn rearm_drop(&mut self, place: &Expr) {
        if let Some(flag) = self.drop_flag(place).map(str::to_owned) {
            self.code.line(format!("{flag} = true;"));
        }
    }

    pub(crate) fn drop_flag(&self, expr: &Expr) -> Option<&str> {
        let ExprKind::Ident(name) = &expr.kind else {
            return None;
        };
        if !self.types.is_local(expr) || self.machine.is_some() {
            return None;
        }
        self.drop_flags
            .iter()
            .rev()
            .find(|(local, _)| local == name)
            .map(|(_, flag)| flag.as_str())
    }

    /// Whether a value's type implements IDisposable.
    fn is_disposable(&self, t: &Type) -> bool {
        match t.non_null() {
            Type::Own(name, args) => self
                .index
                .implements(&(name.clone(), args.len()), DISPOSABLE),
            _ => false,
        }
    }
}

/// What disposes: `IDisposable`'s method.
const DISPOSE: &str = yog_script_ids::members::DISPOSE;

fn is_name(value: &Expr, name: &str) -> bool {
    matches!(&value.kind, ExprKind::Ident(n) if n == name)
}

/// Look through nested statements for both explicit transfers and returns,
/// but not local functions or lambda bodies, which execute separately.
fn hands_on(s: &Stmt, name: &str) -> bool {
    if s.any_inside(
        &|s| matches!(s, Stmt::Return(Some(e), _) if is_name(e, name)),
        &|_| true,
    ) {
        return true;
    }
    let mut found = false;
    s.each_expr(&mut |e| found |= moves(e, name));
    found
}

fn moves(e: &Expr, name: &str) -> bool {
    match &e.kind {
        ExprKind::Move(inner) if is_name(inner, name) => return true,
        ExprKind::Call { args, .. }
        | ExprKind::New {
            args: Some(args), ..
        } if args
            .iter()
            .any(|arg| arg.pass == Some(Pass::Move) && is_name(&arg.value, name)) =>
        {
            return true;
        }
        _ => {}
    }
    let mut found = false;
    e.each_child(|c| found |= moves(c, name));
    found
}

/// Each expression of method body `body` (its statements', theirs too).
pub(crate) fn each_body_expr(body: Option<&MethodBody>, f: &mut dyn FnMut(&Expr)) {
    match body {
        Some(MethodBody::Expr(e)) => f(e),
        Some(MethodBody::Block(b)) => b.stmts.iter().for_each(|s| s.each_expr(f)),
        None => {}
    }
}
