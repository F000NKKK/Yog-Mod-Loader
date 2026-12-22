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
    ExtractMethod,
}

impl VariableRefactorKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Extract => "refactor.extract",
            Self::Inline => "refactor.inline",
            Self::ExtractMethod => "refactor.extract.function",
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

struct Capture {
    outer: Span,
    declaration: Span,
    argument: Span,
    ty: Type,
}

struct Helper {
    declaration: Span,
    usage: Span,
    captures: Vec<Capture>,
    ty: Type,
}

struct Plan<'a> {
    action: VariableRefactor,
    old_expr: &'a Expr,
    new_expr: Span,
    removed: Option<LocalSpans>,
    added: Option<LocalSpans>,
    helper: Option<Helper>,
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
        fresh: fresh_name(&tokens, "result"),
        method_name: fresh_name(&tokens, "Extracted"),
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

fn fresh_name(tokens: &[Token], base: &str) -> String {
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
            base.to_owned()
        } else {
            format!("{base}{index}")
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
    method_name: String,
}

impl<'a> Context<'a> {
    fn decls(&self, decls: &'a [Decl], plans: &mut Vec<Plan<'a>>) {
        for decl in decls {
            if let DeclKind::Method(method) = &decl.kind
                && written_name(self.text, method.name.span, &method.name.text)
                && let Some(MethodBody::Block(block)) = &method.body
            {
                self.block(&block.stmts, plans);
                self.extract_method(decl, method, &block.stmts, plans);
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

    fn extract_method(
        &self,
        decl: &'a Decl,
        method: &'a crate::ast::Method,
        stmts: &'a [Stmt],
        plans: &mut Vec<Plan<'a>>,
    ) {
        use crate::ast::Modifier;
        if self.selection.start == self.selection.end
            || !decl.attributes.is_empty()
            || decl.modifiers.iter().any(|m| {
                !matches!(
                    m,
                    Modifier::Public | Modifier::Private | Modifier::Internal | Modifier::Static
                )
            })
            || !method.generics.is_empty()
            || !method.constraints.is_empty()
            || method.requires.is_some()
            || method.explicit.is_some()
        {
            return;
        }
        for stmt in stmts {
            let Stmt::Return(Some(value), keyword) = stmt else {
                continue;
            };
            if self.selection == value.span
                && !matches!(value.kind, ExprKind::Ident(_))
                && let Some(plan) = self.method_plan(method, value, *keyword)
            {
                plans.push(plan);
            }
        }
    }

    fn method_plan(
        &self,
        method: &crate::ast::Method,
        value: &'a Expr,
        keyword: Span,
    ) -> Option<Plan<'a>> {
        let ty = self.checked.types.of(value)?.clone();
        let ret = scalar_name(&ty)?;
        if !pure_scalar(value, &self.checked.types) {
            return None;
        }
        let captures = capture_params(value, method, self.checked, self.text)?;
        let span = self.return_span(value, keyword)?;
        let start = span.start as usize;
        let expr = self
            .text
            .get(value.span.start as usize..value.span.end as usize)?;
        let (mut replacement, mut mapped, declaration) =
            helper_parameters(start, ret, &self.method_name, &captures)?;
        replacement.push_str(") { return ");
        let moved = start + replacement.len();
        replacement.push_str(expr);
        replacement.push_str("; }");
        replacement.push_str(&self.separator(span.start));
        replacement.push_str("return ");
        let at = start + replacement.len();
        let usage = Span::new(at, at + self.method_name.len());
        replacement.push_str(&self.method_name);
        replacement.push('(');
        helper_arguments(start, &captures, &mut mapped, &mut replacement);
        self.checked_length(span, &replacement)?;
        Some(Plan {
            action: VariableRefactor {
                kind: VariableRefactorKind::ExtractMethod,
                title: "Extract method".into(),
                span,
                replacement,
            },
            old_expr: value,
            new_expr: Span::new(moved, moved + expr.len()),
            removed: None,
            added: None,
            helper: Some(Helper {
                declaration,
                usage,
                captures: mapped,
                ty,
            }),
        })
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
            helper: None,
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
            helper: None,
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

fn helper_parameters(
    start: usize,
    ret: &str,
    method_name: &str,
    captures: &[(String, Span, Type)],
) -> Option<(String, Vec<Capture>, Span)> {
    let mut replacement = format!("{ret} {method_name}(");
    let declaration = Span::new(
        start + ret.len() + 1,
        start + ret.len() + 1 + method_name.len(),
    );
    let mut mapped = Vec::new();
    for (index, (name, outer, ty)) in captures.iter().enumerate() {
        if index != 0 {
            replacement.push_str(", ");
        }
        replacement.push_str(scalar_name(ty)?);
        replacement.push(' ');
        let at = start + replacement.len();
        replacement.push_str(name);
        mapped.push(Capture {
            outer: *outer,
            declaration: Span::new(at, at + name.len()),
            argument: Span::new(at, at),
            ty: ty.clone(),
        });
    }
    Some((replacement, mapped, declaration))
}

fn helper_arguments(
    start: usize,
    captures: &[(String, Span, Type)],
    mapped: &mut [Capture],
    replacement: &mut String,
) {
    for (index, ((name, _, _), capture)) in captures.iter().zip(mapped).enumerate() {
        if index != 0 {
            replacement.push_str(", ");
        }
        let at = start + replacement.len();
        replacement.push_str(name);
        capture.argument = Span::new(at, at + name.len());
    }
    replacement.push_str(");");
}

fn scalar_name(ty: &Type) -> Option<&'static str> {
    Some(match ty {
        Type::I8 => "i8",
        Type::I16 => "i16",
        Type::I32 => "i32",
        Type::I64 => "i64",
        Type::U8 => "u8",
        Type::U16 => "u16",
        Type::U32 => "u32",
        Type::U64 => "u64",
        Type::F32 => "f32",
        Type::F64 => "f64",
        Type::Char => "char",
        Type::Bool => "bool",
        _ => return None,
    })
}

fn contains_call(expr: &Expr) -> bool {
    if matches!(expr.kind, ExprKind::Call { .. }) {
        return true;
    }
    let mut found = false;
    expr.each_child(|child| found |= contains_call(child));
    found
}

fn pure_scalar(expr: &Expr, types: &Types) -> bool {
    !contains_call(expr) && movable(expr, types)
}

fn capture_params(
    value: &Expr,
    method: &crate::ast::Method,
    checked: &Checked,
    text: &str,
) -> Option<Vec<(String, Span, Type)>> {
    let mut captures = Vec::new();
    let mut stack = vec![value];
    while let Some(expr) = stack.pop() {
        if let ExprKind::Ident(name) = &expr.kind {
            let target = exact_ref(checked, expr.span)?;
            let param = method
                .params
                .iter()
                .find(|p| p.name.span == target.span && p.name.text == *name)?;
            if target.kind != DefKind::Param
                || param.pass.is_some()
                || param.extension
                || param.params
                || param.lifetime.is_some()
                || text.get(expr.span.start as usize..expr.span.end as usize)? != name.as_str()
            {
                return None;
            }
            let ty = checked.types.of(expr)?.clone();
            if let Some((_, _, previous)) =
                captures.iter().find(|(_, span, _)| *span == target.span)
            {
                if previous != &ty {
                    return None;
                }
            } else {
                captures.push((name.clone(), target.span, ty));
            }
        }
        expr.each_child(|child| stack.push(child));
    }
    // By-value primitive reads have no observable order or side effects.
    captures.sort_by_key(|(_, span, _)| span.start);
    Some(captures)
}

fn exact_ref(checked: &Checked, span: Span) -> Option<&crate::resolve::Def> {
    let mut refs = checked.symbols.refs.iter().filter(|(at, _)| *at == span);
    let (_, id) = refs.next()?;
    if refs.next().is_some() {
        return None;
    }
    checked.symbols.defs.get(*id)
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
    if let Some(helper) = &plan.helper {
        return helper_moved(stmts, checked, plan.new_expr, helper);
    }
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

fn helper_moved<'a>(
    stmts: &'a [Stmt],
    checked: &Checked,
    moved: Span,
    helper: &Helper,
) -> Option<&'a Expr> {
    stmts.windows(2).find_map(|pair| {
        let [Stmt::Function(declaration), Stmt::Return(Some(call), _)] = pair else {
            return None;
        };
        let DeclKind::Method(method) = &declaration.kind else {
            return None;
        };
        let Some(MethodBody::Block(block)) = &method.body else {
            return None;
        };
        let [Stmt::Return(Some(value), _)] = block.stmts.as_slice() else {
            return None;
        };
        let ExprKind::Call { callee, args } = &call.kind else {
            return None;
        };
        if method.name.span != helper.declaration
            || callee.span != helper.usage
            || value.span != moved
            || method.params.len() != helper.captures.len()
            || args.len() != helper.captures.len()
            || !plain_scalar(call, &checked.types)
            || checked.types.of(call) != Some(&helper.ty)
            || !pure_scalar(value, &checked.types)
            || !verified_helper_call(checked, call, helper)
        {
            return None;
        }
        for ((param, arg), capture) in method.params.iter().zip(args).zip(&helper.captures) {
            if param.name.span != capture.declaration
                || arg.value.span != capture.argument
                || arg.pass.is_some()
                || arg.name.is_some()
                || !plain_scalar(&arg.value, &checked.types)
                || checked.types.of(&arg.value) != Some(&capture.ty)
                || exact_ref(checked, arg.value.span)
                    .is_none_or(|def| def.span != capture.outer || def.kind != DefKind::Param)
                || !checked
                    .symbols
                    .defs
                    .iter()
                    .any(|def| def.span == capture.declaration && def.kind == DefKind::Param)
            {
                return None;
            }
        }
        Some(value)
    })
}

fn verified_helper_call(checked: &Checked, call: &Expr, helper: &Helper) -> bool {
    let Some(method) = checked.types.method(call) else {
        return false;
    };
    if method.ret != helper.ty
        || method.taken.len() != helper.captures.len()
        || !method
            .taken
            .iter()
            .zip(&helper.captures)
            .all(|(ty, c)| ty == &c.ty)
    {
        return false;
    }
    let Some(def) = exact_ref(checked, helper.usage) else {
        return false;
    };
    def.span == helper.declaration
        && def.kind == DefKind::Method
        && checked
            .types
            .applicable_calls()
            .iter()
            .any(|(at, target, _, origin, _)| {
                *at == helper.usage
                    && *target == helper.declaration
                    && *origin == SymbolSource::Current
            })
        && checked.symbols.local_functions.iter().any(|&id| {
            checked
                .symbols
                .defs
                .get(id)
                .is_some_and(|d| d.span == helper.declaration)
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
            || !original
                && self.helper.as_ref().is_some_and(|h| {
                    span == h.declaration
                        || span == h.usage
                        || h.captures
                            .iter()
                            .any(|c| span == c.declaration || span == c.argument)
                })
    }

    fn target(&self, span: Span, original: bool) -> Option<Span> {
        if !original
            && let Some(h) = &self.helper
            && let Some(c) = h.captures.iter().find(|c| c.declaration == span)
        {
            return Some(c.outer);
        }
        if self.omitted(span, original) {
            return None;
        }
        self.remap(span, original)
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
        result.push(LexicalBinding {
            at: plan.remap(*at, original)?,
            target: plan.target(target.span, original)?,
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
            plan.target(*target, original)?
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

    #[test]
    fn extract_method_explicit_params_and_fresh_name() {
        let text = "i32 Extracted() => 5; i32 Use(i32 value, i32 second) { return second + value + value; }";
        let fix = action(
            text,
            "second + value + value",
            VariableRefactorKind::ExtractMethod,
        )
        .unwrap();
        assert_eq!(
            rewritten(text, &fix),
            "i32 Extracted() => 5; i32 Use(i32 value, i32 second) { i32 Extracted2(i32 value, i32 second) { return second + value + value; } return Extracted2(value, second); }"
        );
    }

    #[test]
    fn method_extraction_rejects_side_effects_and_local_capture() {
        for (text, selected) in [
            (
                "i32 Read(i32 value) => value; i32 Use(i32 value) { return Read(value); }",
                "Read(value)",
            ),
            (
                "i32 Use(i32 value) { let other = 1; return other + value; }",
                "other + value",
            ),
            ("i32 Use(bool b) { if (b) return 2; return 3; }", "2"),
        ] {
            assert!(action(text, selected, VariableRefactorKind::ExtractMethod).is_none());
        }
    }
}
