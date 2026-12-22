//! Conservative variable refactoring inside an authored method block.

use std::collections::BTreeSet;

use crate::ast::{Binding, Decl, DeclKind, Expr, ExprKind, MethodBody, Stmt, UnOp};
use crate::resolve::DefKind;
use crate::semantic::{SymbolDefinitions, SymbolSource, written_name};
use crate::token::{Punct, Span, StrPart, Tok, Token};
use crate::{Checked, Env, Type, Types, check_source};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableRefactorKind {
    Extract,
    Inline,
}

impl VariableRefactorKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Extract => "refactor.extract",
            Self::Inline => "refactor.inline",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableRefactor {
    pub kind: VariableRefactorKind,
    pub title: String,
    pub span: Span,
    pub replacement: String,
}

#[derive(Clone, Copy)]
struct LocalSpans {
    declaration: Span,
    usage: Span,
}

impl LocalSpans {
    fn includes(self, span: Span) -> bool {
        span == self.declaration || span == self.usage
    }
}

struct Plan<'a> {
    action: VariableRefactor,
    old_expr: &'a Expr,
    new_expr: Span,
    removed: Option<LocalSpans>,
    added: Option<LocalSpans>,
}

/// Offers exactly one-expression extraction from a return and inlining
/// an inferred immutable local into its immediately following sole return use.
/// Both retain evaluation count/order, restricted to checked primitive scalars.
/// No changes to a file are made here.
#[must_use]
pub fn variable_refactors(
    name: &str,
    text: &str,
    selection: Span,
    env: Env<'_>,
) -> Vec<VariableRefactor> {
    if crate::is_nanites(name)
        || env.macros.is_some()
        || text
            .get(selection.start as usize..selection.end as usize)
            .is_none()
    {
        return Vec::new();
    }
    let checked = check_source(name, text, env, true);
    if checked.problems.iter().any(yog_data::Diagnostic::is_error)
        || !checked.macro_symbols.is_empty()
    {
        return Vec::new();
    }
    let mut report = yog_analysis::Report::new(name, text);
    let tokens = crate::lexer::lex(text, &mut report);
    if report.out.iter().any(yog_data::Diagnostic::is_error) || macro_syntax(&tokens) {
        return Vec::new();
    }
    let context = Context {
        text,
        tokens: &tokens,
        checked: &checked,
        selection,
        fresh: fresh_name(&tokens),
    };
    let mut plans = Vec::new();
    context.decls(&checked.file.decls, &mut plans);
    plans
        .into_iter()
        .filter(|plan| verified(name, text, env, &checked, plan))
        .map(|plan| plan.action)
        .collect()
}

fn macro_syntax(tokens: &[Token]) -> bool {
    tokens.windows(3).any(|window| {
        matches!(window[0].tok, Tok::Ident(_))
            && matches!(window[1].tok, Tok::Punct(Punct::Bang))
            && matches!(
                window[2].tok,
                Tok::Punct(Punct::LParen | Punct::LBrace | Punct::LBracket)
            )
    }) || tokens.iter().any(|token| match &token.tok {
        Tok::Str(parts) => parts
            .iter()
            .any(|part| matches!(part, StrPart::Expr { tokens, .. } if macro_syntax(tokens))),
        _ => false,
    })
}

fn fresh_name(tokens: &[Token]) -> String {
    fn collect(tokens: &[Token], names: &mut BTreeSet<String>) {
        for token in tokens {
            match &token.tok {
                Tok::Ident(name) => {
                    names.insert(name.clone());
                }
                Tok::Str(parts) => {
                    for part in parts {
                        if let StrPart::Expr { tokens, .. } = part {
                            collect(tokens, names);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut names = BTreeSet::new();
    collect(tokens, &mut names);
    let mut index = 1usize;
    loop {
        let name = if index == 1 {
            "result".to_owned()
        } else {
            format!("result{index}")
        };
        if !names.contains(&name) {
            return name;
        }
        index += 1;
    }
}

struct Context<'a> {
    text: &'a str,
    tokens: &'a [Token],
    checked: &'a Checked,
    selection: Span,
    fresh: String,
}

impl<'a> Context<'a> {
    fn decls(&self, decls: &'a [Decl], plans: &mut Vec<Plan<'a>>) {
        for decl in decls {
            if let DeclKind::Method(method) = &decl.kind
                && written_name(self.text, method.name.span, &method.name.text)
                && let Some(MethodBody::Block(block)) = &method.body
            {
                self.block(&block.stmts, plans);
            }
            self.decls(decl.kind.members(), plans);
        }
    }

    fn block(&self, stmts: &'a [Stmt], plans: &mut Vec<Plan<'a>>) {
        for (index, stmt) in stmts.iter().enumerate() {
            let Stmt::Return(Some(value), keyword) = stmt else {
                continue;
            };
            if self.selected(value.span)
                && !matches!(value.kind, ExprKind::Ident(_))
                && let Some(plan) = self.extract(value, *keyword)
            {
                plans.push(plan);
            }
            if let Some(Stmt::Local {
                ty: None,
                binding: Binding::One(binding),
                value: Some(init),
                mutable: false,
            }) = index.checked_sub(1).and_then(|i| stmts.get(i))
                && (self.selected(binding.span) || self.selected(value.span))
                && let ExprKind::Ident(name) = &value.kind
                && name == &binding.text
            {
                let binding = LocalSpans {
                    declaration: binding.span,
                    usage: value.span,
                };
                if let Some(plan) = self.inline(init, value, *keyword, binding) {
                    plans.push(plan);
                }
            }
        }
    }

    fn selected(&self, span: Span) -> bool {
        if self.selection.start == self.selection.end {
            span.start <= self.selection.start && self.selection.start <= span.end
        } else {
            self.selection == span
        }
    }

    fn white(&self, start: u32, end: u32) -> bool {
        self.text
            .get(start as usize..end as usize)
            .is_some_and(|text| text.chars().all(char::is_whitespace))
    }

    fn token_at(&self, span: Span) -> Option<usize> {
        let index = self
            .tokens
            .partition_point(|token| token.span.start < span.start);
        (self.tokens.get(index)?.span == span).then_some(index)
    }

    fn semicolon(&self, span: Span) -> Option<Span> {
        let index = self
            .tokens
            .partition_point(|token| token.span.start < span.end);
        let end = self.tokens.get(index)?;
        (matches!(end.tok, Tok::Punct(Punct::Semi)) && self.white(span.end, end.span.start))
            .then_some(end.span)
    }

    fn return_span(&self, value: &Expr, keyword: Span) -> Option<Span> {
        if self
            .text
            .get(keyword.start as usize..keyword.end as usize)?
            != "return"
            || !self.white(keyword.end, value.span.start)
        {
            return None;
        }
        Some(keyword.to(self.semicolon(value.span)?))
    }

    fn local_span(&self, binding: Span, value: &Expr) -> Option<Span> {
        let index = self.token_at(binding)?;
        let start = self.tokens.get(index.checked_sub(1)?)?.span;
        let eq = self.tokens.get(index + 1)?;
        if self.text.get(start.start as usize..start.end as usize)? != "let"
            || !matches!(eq.tok, Tok::Punct(Punct::Eq))
            || !self.white(start.end, binding.start)
            || !self.white(binding.end, eq.span.start)
            || !self.white(eq.span.end, value.span.start)
        {
            return None;
        }
        Some(start.to(self.semicolon(value.span)?))
    }

    fn separator(&self, at: u32) -> String {
        let prefix = &self.text[..at as usize];
        let indent = prefix.rsplit('\n').next().unwrap_or_default();
        if indent.chars().all(|c| matches!(c, ' ' | '\t')) {
            let newline = if self.text.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            format!("{newline}{indent}")
        } else {
            " ".into()
        }
    }

    fn extract(&self, value: &'a Expr, keyword: Span) -> Option<Plan<'a>> {
        if !movable(value, &self.checked.types) {
            return None;
        }
        let span = self.return_span(value, keyword)?;
        let expr = self
            .text
            .get(value.span.start as usize..value.span.end as usize)?;
        let prefix = format!("let {} = ", self.fresh);
        let separator = self.separator(span.start);
        let replacement = format!("{prefix}{expr};{separator}return {};", self.fresh);
        self.checked_length(span, &replacement)?;
        let start = span.start as usize;
        let moved = start + prefix.len();
        let use_at = moved + expr.len() + 1 + separator.len() + "return ".len();
        Some(Plan {
            action: VariableRefactor {
                kind: VariableRefactorKind::Extract,
                title: "Extract variable".into(),
                span,
                replacement,
            },
            old_expr: value,
            new_expr: Span::new(moved, moved + expr.len()),
            removed: None,
            added: Some(LocalSpans {
                declaration: Span::new(
                    start + "let ".len(),
                    start + "let ".len() + self.fresh.len(),
                ),
                usage: Span::new(use_at, use_at + self.fresh.len()),
            }),
        })
    }

    fn inline(
        &self,
        init: &'a Expr,
        returned: &'a Expr,
        keyword: Span,
        binding: LocalSpans,
    ) -> Option<Plan<'a>> {
        if !movable(init, &self.checked.types)
            || self.checked.types.of(init) != self.checked.types.of(returned)
            || !plain_scalar(returned, &self.checked.types)
            || !only_use(self.checked, binding)
        {
            return None;
        }
        let local = self.local_span(binding.declaration, init)?;
        let end = self.return_span(returned, keyword)?;
        if !self.white(local.end, end.start) {
            return None;
        }
        let span = local.to(end);
        let expr = self
            .text
            .get(init.span.start as usize..init.span.end as usize)?;
        let replacement = format!("return {expr};");
        self.checked_length(span, &replacement)?;
        let moved = span.start as usize + "return ".len();
        Some(Plan {
            action: VariableRefactor {
                kind: VariableRefactorKind::Inline,
                title: "Inline variable".into(),
                span,
                replacement,
            },
            old_expr: init,
            new_expr: Span::new(moved, moved + expr.len()),
            removed: Some(binding),
            added: None,
        })
    }

    fn checked_length(&self, span: Span, replacement: &str) -> Option<u32> {
        self.text
            .len()
            .checked_sub((span.end - span.start) as usize)?
            .checked_add(replacement.len())?
            .try_into()
            .ok()
    }
}

fn only_use(checked: &Checked, spans: LocalSpans) -> bool {
    let symbols = &checked.symbols;
    let Some(id) = symbols.local_bindings.iter().copied().find(|&id| {
        symbols
            .defs
            .get(id)
            .is_some_and(|def| def.span == spans.declaration && def.kind == DefKind::ReadOnly)
    }) else {
        return false;
    };
    let mut refs = symbols.refs.iter().filter(|(_, target)| *target == id);
    refs.next().is_some_and(|(span, _)| *span == spans.usage) && refs.next().is_none()
}

fn scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I8
            | Type::I16
            | Type::I32
            | Type::I64
            | Type::U8
            | Type::U16
            | Type::U32
            | Type::U64
            | Type::F32
            | Type::F64
            | Type::Char
            | Type::Bool
    )
}

fn plain_scalar(expr: &Expr, types: &Types) -> bool {
    types.of(expr).is_some_and(scalar)
        && types.conversion(expr).is_none()
        && types.recast(expr).is_none()
        && types.operator(expr).is_none()
        && types.message(expr).is_none()
}

fn movable(expr: &Expr, types: &Types) -> bool {
    if !plain_scalar(expr, types) {
        return false;
    }
    match &expr.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Char(_) | ExprKind::Bool(_) => true,
        ExprKind::Ident(_) => types.is_local(expr),
        ExprKind::Unary {
            op: UnOp::Neg | UnOp::Not | UnOp::BitNot,
            expr,
        } => movable(expr, types),
        ExprKind::Binary { op, left, right } => {
            !matches!(op, crate::ast::BinOp::In | crate::ast::BinOp::Coalesce)
                && movable(left, types)
                && movable(right, types)
        }
        ExprKind::Call { callee, args } => {
            matches!(callee.kind, ExprKind::Ident(_))
                && types.method(expr).is_some()
                && types
                    .applicable_calls()
                    .iter()
                    .any(|(at, _, _, _, _)| *at == callee.span)
                && args.iter().all(|arg| {
                    arg.pass.is_none() && arg.name.is_none() && movable(&arg.value, types)
                })
        }
        _ => false,
    }
}

fn verified(name: &str, text: &str, env: Env<'_>, before: &Checked, plan: &Plan<'_>) -> bool {
    let span = plan.action.span;
    let mut changed = text.to_owned();
    changed.replace_range(
        span.start as usize..span.end as usize,
        &plan.action.replacement,
    );
    let after = check_source(name, &changed, env, true);
    if after.problems.iter().any(yog_data::Diagnostic::is_error) {
        return false;
    }
    let Some(moved) = find_moved(&after.file.decls, &after, plan) else {
        return false;
    };
    movable(moved, &after.types)
        && same_expression(plan.old_expr, moved, &before.types, &after.types)
        && same_graph(before, &after, text, &changed, plan)
}

fn find_moved<'a>(decls: &'a [Decl], checked: &Checked, plan: &Plan<'_>) -> Option<&'a Expr> {
    for decl in decls {
        if let DeclKind::Method(method) = &decl.kind
            && let Some(MethodBody::Block(block)) = &method.body
            && let Some(expr) = moved_in_block(&block.stmts, checked, plan)
        {
            return Some(expr);
        }
        if let Some(expr) = find_moved(decl.kind.members(), checked, plan) {
            return Some(expr);
        }
    }
    None
}

fn moved_in_block<'a>(stmts: &'a [Stmt], checked: &Checked, plan: &Plan<'_>) -> Option<&'a Expr> {
    let Some(added) = plan.added else {
        return stmts.iter().find_map(|stmt| match stmt {
            Stmt::Return(Some(value), _) if value.span == plan.new_expr => Some(value),
            _ => None,
        });
    };
    stmts.windows(2).find_map(|pair| {
        let [
            Stmt::Local {
                ty: None,
                binding: Binding::One(name),
                value: Some(value),
                mutable: false,
            },
            Stmt::Return(Some(returned), _),
        ] = pair
        else {
            return None;
        };
        (value.span == plan.new_expr
            && name.span == added.declaration
            && returned.span == added.usage
            && only_use(checked, added)
            && plain_scalar(returned, &checked.types)
            && checked.types.of(value) == checked.types.of(returned))
        .then_some(value)
    })
}

fn same_expression(old: &Expr, new: &Expr, before: &Types, after: &Types) -> bool {
    if std::mem::discriminant(&old.kind) != std::mem::discriminant(&new.kind)
        || old.span.end - old.span.start != new.span.end - new.span.start
        || before.of(old) != after.of(new)
        || before.method(old) != after.method(new)
        || before.operator(old) != after.operator(new)
        || before.conversion(old) != after.conversion(new)
        || before.recast(old) != after.recast(new)
        || before.bounded(old) != after.bounded(new)
        || before.is_local(old) != after.is_local(new)
    {
        return false;
    }
    let mut old_children = Vec::new();
    let mut new_children = Vec::new();
    old.each_child(|child| old_children.push(child));
    new.each_child(|child| new_children.push(child));
    old_children.len() == new_children.len()
        && old_children.into_iter().zip(new_children).all(|(a, b)| {
            a.span
                .start
                .checked_sub(old.span.start)
                .is_some_and(|offset| Some(offset) == b.span.start.checked_sub(new.span.start))
                && same_expression(a, b, before, after)
        })
}

impl Plan<'_> {
    fn omitted(&self, span: Span, original: bool) -> bool {
        let local = if original { self.removed } else { self.added };
        local.is_some_and(|local| local.includes(span))
    }

    fn remap(&self, span: Span, original: bool) -> Option<Span> {
        if !original {
            return Some(span);
        }
        let old = self.old_expr.span;
        let edit = self.action.span;
        if old.start <= span.start && span.end <= old.end {
            return Some(Span {
                start: self.new_expr.start.checked_add(span.start - old.start)?,
                end: self.new_expr.start.checked_add(span.end - old.start)?,
            });
        }
        if span.end <= edit.start {
            return Some(span);
        }
        if span.start < edit.end {
            return None;
        }
        let old_len = edit.end - edit.start;
        let new_len = u32::try_from(self.action.replacement.len()).ok()?;
        Some(Span {
            start: span.start.checked_sub(old_len)?.checked_add(new_len)?,
            end: span.end.checked_sub(old_len)?.checked_add(new_len)?,
        })
    }
}

#[derive(PartialEq, Eq)]
struct LexicalBinding {
    at: Span,
    target: Span,
    declaration: bool,
    kind: DefKind,
    name: String,
}

fn lexical_graph(
    checked: &Checked,
    plan: &Plan<'_>,
    original: bool,
) -> Option<Vec<LexicalBinding>> {
    let mut result = Vec::new();
    let symbols = &checked.symbols;
    for def in &symbols.defs {
        if plan.omitted(def.span, original) {
            continue;
        }
        let span = plan.remap(def.span, original)?;
        result.push(LexicalBinding {
            at: span,
            target: span,
            declaration: true,
            kind: def.kind,
            name: def.name.clone(),
        });
    }
    for (at, id) in &symbols.refs {
        if plan.omitted(*at, original) {
            continue;
        }
        let target = symbols.defs.get(*id)?;
        if plan.omitted(target.span, original) {
            return None;
        }
        result.push(LexicalBinding {
            at: plan.remap(*at, original)?,
            target: plan.remap(target.span, original)?,
            declaration: false,
            kind: target.kind,
            name: target.name.clone(),
        });
    }
    result.sort_by_key(|item| {
        (
            item.at.start,
            item.at.end,
            item.target.start,
            item.target.end,
            item.declaration,
        )
    });
    Some(result)
}

fn typed_graph(
    checked: &Checked,
    text: &str,
    plan: &Plan<'_>,
    original: bool,
) -> Option<SymbolDefinitions> {
    let mut result = Vec::new();
    for (at, target, spelling, origin, kind) in checked.types.symbol_definitions() {
        if !written_name(text, *at, spelling) || plan.omitted(*at, original) {
            continue;
        }
        let target = if *origin == SymbolSource::Current {
            if !written_name(text, *target, spelling) {
                continue;
            }
            if plan.omitted(*target, original) {
                return None;
            }
            plan.remap(*target, original)?
        } else {
            *target
        };
        result.push((
            plan.remap(*at, original)?,
            target,
            spelling.clone(),
            *origin,
            *kind,
        ));
    }
    result.sort_by_key(|(at, target, _, origin, kind)| {
        let source = match origin {
            SymbolSource::Current => None,
            SymbolSource::Other(index) => Some(*index),
        };
        (
            at.start,
            at.end,
            source,
            target.start,
            target.end,
            kind.name(),
        )
    });
    Some(result)
}

fn same_graph(
    before: &Checked,
    after: &Checked,
    old_text: &str,
    new_text: &str,
    plan: &Plan<'_>,
) -> bool {
    let Some(old) = lexical_graph(before, plan, true) else {
        return false;
    };
    let Some(new) = lexical_graph(after, plan, false) else {
        return false;
    };
    old == new
        && typed_graph(before, old_text, plan, true)
            .is_some_and(|old| typed_graph(after, new_text, plan, false) == Some(old))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(text: &str, selected: &str, kind: VariableRefactorKind) -> Option<VariableRefactor> {
        let at = text.rfind(selected)?;
        variable_refactors(
            "probe.ys",
            text,
            Span::new(at, at + selected.len()),
            Env::default(),
        )
        .into_iter()
        .find(|action| action.kind == kind)
    }

    fn rewritten(text: &str, action: &VariableRefactor) -> String {
        let mut result = text.to_owned();
        result.replace_range(
            action.span.start as usize..action.span.end as usize,
            &action.replacement,
        );
        result
    }

    #[test]
    fn extract_and_inline_exact_scalar_call_once_with_fresh_name() {
        let text = "i32 Read(i32 value) => value; i32 Use(i32 result) { return Read(result + 2); }";
        let extract = action(text, "Read(result + 2)", VariableRefactorKind::Extract).unwrap();
        let expanded = rewritten(text, &extract);
        assert_eq!(
            expanded,
            "i32 Read(i32 value) => value; i32 Use(i32 result) { let result2 = Read(result + 2); return result2; }"
        );
        let inline = action(&expanded, "result2", VariableRefactorKind::Inline).unwrap();
        assert_eq!(rewritten(&expanded, &inline), text);
    }

    #[test]
    fn indentation_and_crlf_are_preserved() {
        let text = "i32 Use(i32 value) {\r\n    return value + 1;\r\n}";
        let extract = action(text, "value + 1", VariableRefactorKind::Extract).unwrap();
        assert_eq!(
            rewritten(text, &extract),
            "i32 Use(i32 value) {\r\n    let result = value + 1;\r\n    return result;\r\n}"
        );
    }

    #[test]
    fn refuses_changed_literal_typing_or_unsupported_control_flow() {
        assert!(
            action(
                "i64 Use() { return 1; }",
                "1",
                VariableRefactorKind::Extract
            )
            .is_none()
        );
        assert!(
            action(
                "i32 Use(bool b) { if (b) return 2; return 3; }",
                "2",
                VariableRefactorKind::Extract
            )
            .is_none()
        );
        assert!(
            action(
                "i32 Use() { let mut value = 2; return value; }",
                "value",
                VariableRefactorKind::Inline
            )
            .is_none()
        );
        assert!(
            action(
                "i32 Use() { let value = 2; // preserve\n return value; }",
                "value",
                VariableRefactorKind::Inline
            )
            .is_none()
        );
        assert!(
            action(
                "i32 Use() { let value = 2; let other = 3; return value; }",
                "value",
                VariableRefactorKind::Inline
            )
            .is_none()
        );
    }
}
