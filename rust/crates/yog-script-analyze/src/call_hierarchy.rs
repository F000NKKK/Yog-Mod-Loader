//! Call hierarchy from applicable, authored invocations, not name references.

use std::collections::BTreeMap;

use yog_data::{Diagnostic, LineCol};

use crate::ast::{Decl, DeclKind, Expr, ExprKind, Method, MethodBody, Stmt};
use crate::semantic::{SymbolSource, written_name};
use crate::token::{Punct, Span, Tok, Token};
use crate::{Env, Types, check_source, method_signature};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callable {
    pub name: String,
    pub span: Span,
    pub selection: Span,
    pub detail: Option<String>,
    pub member: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallTarget {
    /// None means this document; Some indexes Env::others.
    pub source: Option<usize>,
    pub selection: Span,
    pub spelling: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSite {
    pub caller: Span,
    pub target: CallTarget,
    pub span: Span,
}

#[derive(Debug, Default)]
pub struct CallDocument {
    pub callables: Vec<Callable>,
    pub calls: Vec<CallSite>,
}

type Marks = BTreeMap<(u32, u32), Option<CallTarget>>;

/// The exact source declarations and calls in checked method/function bodies.
/// Anonymous lambdas, constructors, properties and generated/procedural
/// macros are not assigned guessed callers. An unrelated diagnostic must
/// not hide a checked invocation or an authored method declaration.
#[must_use]
pub fn checked_calls(name: &str, source: &str, env: Env<'_>) -> CallDocument {
    if crate::is_nanites(name) || env.macros.is_some() {
        return CallDocument::default();
    }
    let checked = check_source(name, source, env, true);
    if !checked.macro_symbols.is_empty() {
        return CallDocument::default();
    }
    let mut report = yog_analysis::Report::new(name, source);
    let tokens = crate::lexer::lex(source, &mut report);
    let mut collector = Collector {
        source,
        types: &checked.types,
        marks: marks(source, &checked.types),
        tokens: &tokens,
        errors: checked
            .problems
            .iter()
            .filter(|problem| problem.is_error())
            .collect(),
        document: CallDocument::default(),
    };
    collector.decls(&checked.file.decls, false);
    collector
        .document
        .callables
        .sort_by_key(|item| (item.selection.start, item.selection.end));
    collector
        .document
        .calls
        .sort_by_key(|item| (item.caller.start, item.span.start, item.span.end));
    collector.document.calls.dedup();
    collector.document
}

fn marks(source: &str, types: &Types) -> Marks {
    let mut result = Marks::new();
    for (site, selection, spelling, origin, _) in types.applicable_calls() {
        if !written_name(source, *site, spelling)
            || (*origin == SymbolSource::Current && !written_name(source, *selection, spelling))
        {
            continue;
        }
        let target = CallTarget {
            source: match origin {
                SymbolSource::Current => None,
                SymbolSource::Other(index) => Some(*index),
            },
            selection: *selection,
            spelling: spelling.clone(),
        };
        result
            .entry((site.start, site.end))
            .and_modify(|previous| {
                if previous.as_ref() != Some(&target) {
                    *previous = None;
                }
            })
            .or_insert(Some(target));
    }
    result
}

struct Collector<'a> {
    source: &'a str,
    types: &'a Types,
    marks: Marks,
    tokens: &'a [Token],
    errors: Vec<&'a Diagnostic>,
    document: CallDocument,
}

impl Collector<'_> {
    fn decls(&mut self, decls: &[Decl], member: bool) {
        for decl in decls {
            match &decl.kind {
                DeclKind::Method(method) => self.method(decl.span, method, member),
                DeclKind::Namespace {
                    body: Some(body), ..
                } => self.decls(body, false),
                _ => self.decls(decl.kind.members(), true),
            }
        }
    }

    fn method(&mut self, span: Span, method: &Method, member: bool) {
        let selection = method.name.span;
        if !written_name(self.source, selection, &method.name.text)
            || selection.start < span.start
            || selection.end > span.end
            || self
                .source
                .get(span.start as usize..span.end as usize)
                .is_none()
        {
            return;
        }
        self.document.callables.push(Callable {
            name: method.name.text.clone(),
            span,
            selection,
            detail: method_signature(self.source, method.signature, selection),
            member,
        });
        match &method.body {
            Some(MethodBody::Expr(expr)) => self.expr(expr, selection),
            Some(MethodBody::Block(block)) => {
                for stmt in &block.stmts {
                    self.locals(stmt);
                    stmt.each_expr(&mut |expr| self.expr(expr, selection));
                }
            }
            None => {}
        }
    }

    fn locals(&mut self, stmt: &Stmt) {
        if let Stmt::Function(decl) = stmt {
            if let DeclKind::Method(method) = &decl.kind {
                self.method(decl.span, method, false);
            }
        } else {
            for inner in stmt.inner() {
                self.locals(inner);
            }
        }
    }

    fn expr(&mut self, expr: &Expr, caller: Span) {
        if let ExprKind::Call { callee, .. } = &expr.kind
            && let Some(site) = self.invocation(expr, callee, caller)
        {
            self.document.calls.push(site);
        }
        // each_child deliberately excludes the bodies of anonymous lambdas.
        expr.each_child(|child| self.expr(child, caller));
    }

    fn has_error(&self, span: Span) -> bool {
        if self.errors.is_empty() {
            return false;
        }
        let start = LineCol::of(self.source, span.start as usize);
        let end = LineCol::of(self.source, span.end as usize);
        self.errors.iter().any(|error| {
            let (Some(line), Some(col)) = (error.line, error.col) else {
                return true;
            };
            let first = (line, col);
            let last = (error.end_line.unwrap_or(line), error.end_col.unwrap_or(col));
            first < (end.line, end.col) && (start.line, start.col) <= last
        })
    }

    fn invocation(&self, expr: &Expr, callee: &Expr, caller: Span) -> Option<CallSite> {
        let used = self.types.method(expr)?;
        if self.has_error(expr.span) {
            return None;
        }
        let at = match &callee.kind {
            ExprKind::TypeArgs { expr, .. } => &**expr,
            _ => callee,
        };
        let span = match &at.kind {
            ExprKind::Ident(_) => at.span,
            ExprKind::Member { name, .. } => name.span,
            _ => return None,
        };
        let target = self.marks.get(&(span.start, span.end))?.as_ref()?;
        let after = self
            .tokens
            .partition_point(|token| token.span.start < callee.span.end);
        let opening = self.tokens.get(after)?;
        // The delimiter must be authored after the written callee, within the
        // call's range. This also suppresses synthetic generated invocations.
        if target.spelling != used.name
            || opening.span.end > expr.span.end
            || !matches!(opening.tok, Tok::Punct(Punct::LParen | Punct::LBrace))
        {
            return None;
        }
        Some(CallSite {
            caller,
            target: target.clone(),
            span,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overloads_and_method_groups_are_not_conflated() {
        let text = concat!(
            "i32 Read(i32 value) => value;\n",
            "i32 Read(i32 a, i32 b) => a+b;\n",
            "i32 Use() => Read(3);\n",
            "i32 Pair() => Read(3,4);\n",
            "void Group() { Func<i32,i32> reader = Read; }"
        );
        let graph = checked_calls("probe.ys", text, Env::default());
        assert_eq!(graph.callables.len(), 5);
        assert_eq!(graph.calls.len(), 2);
        assert_eq!(
            graph.calls[0].target.selection,
            graph.callables[0].selection
        );
        assert_eq!(
            graph.calls[1].target.selection,
            graph.callables[1].selection
        );
    }

    #[test]
    fn local_function_is_its_own_caller() {
        let text = "i32 Read(i32 value) => value; i32 Outer(i32 x) { i32 Local(i32 y) => Read(y); return Local(x); }";
        let graph = checked_calls("probe.ys", text, Env::default());
        assert_eq!(graph.callables.len(), 3);
        assert_eq!(graph.calls.len(), 2);
        assert_eq!(graph.calls[0].caller, graph.callables[1].selection);
        assert_eq!(
            graph.calls[0].target.selection,
            graph.callables[2].selection
        );
        assert_eq!(graph.calls[1].caller, graph.callables[2].selection);
        assert_eq!(
            graph.calls[1].target.selection,
            graph.callables[0].selection
        );
    }

    #[test]
    fn unrelated_type_errors_do_not_remove_valid_calls_or_declarations() {
        let text = concat!(
            "i32 Read(i32 value) => value;\n",
            "i32 Use() => Read(3);\n",
            "i32 Broken() => Read(true);"
        );
        let graph = checked_calls("probe.ys", text, Env::default());
        assert_eq!(graph.callables.len(), 3);
        assert_eq!(graph.calls.len(), 1);
        assert_eq!(graph.calls[0].caller, graph.callables[1].selection);
        assert_eq!(
            graph.calls[0].target.selection,
            graph.callables[0].selection
        );
        // Keep the valid invocation in a partially erroneous method as well,
        // but never add an overload that cannot accept its arguments.
        let graph = checked_calls(
            "probe.ys",
            "i32 Read(i32 value) => value; i32 Use() { let x = Read(3); return Read(true); }",
            Env::default(),
        );
        assert_eq!(graph.calls.len(), 1);
    }

    #[test]
    fn external_overload_is_exact_and_invalid_invocation_has_no_edge() {
        let other = crate::declarations(
            "other.ys",
            "class Reader { public static i32 Read(i32 value) => value; public static i32 Read(i32 a, i32 b) => a+b; }",
            Env::default(),
        );
        let env = Env {
            others: &[&other],
            ..Env::default()
        };
        let source = "i32 Use() => Reader.Read(3);";
        let graph = checked_calls("probe.ys", source, env);
        assert_eq!(graph.calls.len(), 1);
        assert_eq!(graph.calls[0].target.source, Some(0));
        assert!(
            checked_calls("probe.ys", "i32 Use() => Reader.Read(true);", env)
                .calls
                .is_empty()
        );
    }
}
