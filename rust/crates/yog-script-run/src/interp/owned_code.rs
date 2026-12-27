//! An executable value owns its syntax tree. Carry checker metadata to the
//! exact cloned nodes, rather than confusing expressions with equal spans.

use std::{collections::HashMap, rc::Rc};

use yog_script_analyze::{
    Type,
    ast::{Decl, DeclKind, Expr, ExprKind, LambdaBody, MethodBody, Pattern, Stmt},
};

use super::{Interp, Run};

pub(crate) type ExpressionTypes = HashMap<usize, Type>;
pub(crate) type OwnedTypes = Option<Rc<ExpressionTypes>>;

#[derive(Clone)]
pub(super) struct LocalFunction {
    pub(super) decl: Rc<Decl>,
    pub(super) types: OwnedTypes,
}

impl Interp<'_> {
    pub(super) fn expression_type(&self, expr: &Expr) -> Option<&Type> {
        let id = std::ptr::from_ref(expr).addr();
        self.active_types
            .iter()
            .rev()
            .find_map(|types| types.get(&id))
            .or_else(|| self.program.expression_type(expr))
    }

    pub(super) fn lambda_types(&self, original: &LambdaBody, cloned: &LambdaBody) -> OwnedTypes {
        self.copy_types(|f| lambda(original, f), |f| lambda(cloned, f))
    }

    pub(super) fn local_function(&self, original: &Decl) -> LocalFunction {
        let decl = Rc::new(original.clone());
        let types = self.copy_types(|f| declaration(original, f), |f| declaration(&decl, f));
        LocalFunction { decl, types }
    }

    // Both traversals have the identical shape, even for macro-expanded
    // nodes sharing one span. The copied map belongs to this executable.
    fn copy_types(
        &self,
        original: impl FnOnce(&mut dyn FnMut(&Expr)),
        cloned: impl FnOnce(&mut dyn FnMut(&Expr)),
    ) -> OwnedTypes {
        if self.active_types.is_empty() && !self.program.has_checked_types() {
            return None;
        }
        let mut ordered = Vec::new();
        original(&mut |expr| ordered.push(self.expression_type(expr).cloned()));
        if ordered.iter().all(Option::is_none) {
            return None;
        }
        let mut ordered = ordered.into_iter();
        let mut types = HashMap::new();
        cloned(&mut |expr| {
            if let Some(ty) = ordered.next().expect("identical cloned syntax tree") {
                types.insert(std::ptr::from_ref(expr).addr(), ty);
            }
        });
        assert!(ordered.next().is_none(), "identical cloned syntax tree");
        Some(Rc::new(types))
    }

    pub(super) fn with_owned_types<T>(
        &mut self,
        types: &OwnedTypes,
        run: impl FnOnce(&mut Self) -> Run<T>,
    ) -> Run<T> {
        let Some(types) = types else {
            return run(self);
        };
        self.active_types.push(Rc::clone(types));
        let result = run(self);
        self.active_types.pop();
        result
    }
}

fn lambda(body: &LambdaBody, visit: &mut dyn FnMut(&Expr)) {
    match body {
        LambdaBody::Expr(expr) => expression(expr, visit),
        LambdaBody::Block(statements) => statements.iter().for_each(|s| statement(s, visit)),
    }
}

fn declaration(decl: &Decl, visit: &mut dyn FnMut(&Expr)) {
    if let DeclKind::Method(method) = &decl.kind {
        for param in &method.params {
            if let Some(default) = &param.default {
                expression(default, visit);
            }
        }
        if let Some(requires) = &method.requires {
            expression(requires, visit);
        }
        match &method.body {
            Some(MethodBody::Expr(expr)) => expression(expr, visit),
            Some(MethodBody::Block(block)) => {
                block.stmts.iter().for_each(|s| statement(s, visit));
            }
            None => {}
        }
    }
}

fn expression(expr: &Expr, visit: &mut dyn FnMut(&Expr)) {
    visit(expr);
    expr.each_child(|child| expression(child, visit));
    // The usual expression walk intentionally skips deferred code and
    // patterns. For an owned executable these nodes need metadata too.
    match &expr.kind {
        ExprKind::Lambda { body, .. } => lambda(body, visit),
        ExprKind::New { items, .. } => items.iter().for_each(|s| statement(s, visit)),
        ExprKind::Is { pattern: p, .. } => pattern(p, visit),
        ExprKind::Switch { arms, .. } => arms.iter().for_each(|arm| pattern(&arm.pattern, visit)),
        _ => {}
    }
}

fn statement(stmt: &Stmt, visit: &mut dyn FnMut(&Expr)) {
    stmt.each_expr(&mut |expr| expression(expr, visit));
    deferred_statement(stmt, visit);
}

// each_expr already visits ordinary inner statements; only add the nested
// methods and patterns it deliberately excludes.
fn deferred_statement(stmt: &Stmt, visit: &mut dyn FnMut(&Expr)) {
    match stmt {
        Stmt::Function(decl) => declaration(decl, visit),
        Stmt::Switch { sections, .. } => {
            for section in sections {
                for (p, _) in section.labels.iter().flatten() {
                    pattern(p, visit);
                }
            }
        }
        _ => {}
    }
    for inner in stmt.inner() {
        deferred_statement(inner, visit);
    }
}

fn pattern(p: &Pattern, visit: &mut dyn FnMut(&Expr)) {
    match p {
        Pattern::Value(expr) | Pattern::Relational { value: expr, .. } => expression(expr, visit),
        Pattern::Range { from, to } => {
            expression(from, visit);
            expression(to, visit);
        }
        Pattern::Variant { args: items, .. } | Pattern::Tuple(items) | Pattern::List(items, _) => {
            items.iter().for_each(|item| pattern(item, visit));
        }
        Pattern::Property { fields, .. } => {
            fields.iter().for_each(|(_, item)| pattern(item, visit));
        }
        Pattern::Slice(Some(item)) | Pattern::Not(item) => pattern(item, visit),
        Pattern::Or(left, right) | Pattern::And(left, right) => {
            pattern(left, visit);
            pattern(right, visit);
        }
        _ => {}
    }
}
