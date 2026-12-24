//! Document structure from the compiler's declaration tree and authored macros.

use crate::{
    Env,
    ast::{Block, Decl, DeclKind, Expr, ExprKind, LambdaBody, MethodBody, Modifier, Name, Stmt},
    macros::Symbols,
    semantic::{method_signature, written_name},
    token::Span,
    versions,
};

/// Categories of declarations, independent of any editor protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutlineKind {
    Namespace,
    Module,
    Class,
    Struct,
    Interface,
    Enum,
    EnumMember,
    Function,
    Method,
    Constructor,
    Field,
    Property,
    Constant,
    Event,
    Alias,
    Macro,
}

/// A named declaration's source range and exact name, with nested declarations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineSymbol {
    pub name: String,
    pub kind: OutlineKind,
    pub span: Span,
    pub selection: Span,
    pub detail: Option<String>,
    pub children: Vec<Self>,
}

/// The authored outline of one source, without making type checking a
/// prerequisite. Macro names come from the compiler before expansion.
#[must_use]
pub fn document_outline(name: &str, source: &str) -> Vec<OutlineSymbol> {
    let mut report = yog_analysis::Report::new(name, source);
    let mut macros = Symbols::new();
    let file = crate::read_with_macros(
        name,
        source,
        (versions::newest(), Env::default()),
        &mut report,
        Some(&mut macros),
        None,
    );
    let mut symbols = declarations(source, &file.decls, false, source.len() as u32);
    for authored in macros {
        if let Some(span) = authored.declaration_span
            && let Some(mut symbol) = named(
                source,
                &Name {
                    text: authored.spelling,
                    span: authored.token.span,
                },
                OutlineKind::Macro,
                span,
            )
        {
            symbol.detail = authored.token.signature;
            insert(&mut symbols, symbol);
        }
    }
    sort(&mut symbols);
    symbols
}

pub(crate) fn authored_type_name(
    tokens: &[crate::token::Token],
    span: Span,
    spelling: &str,
) -> bool {
    tokens.windows(2).any(|pair| {
        matches!(&pair[0].tok, crate::token::Tok::Keyword(word) if matches!(word.text, "class" | "struct" | "record" | "interface" | "enum" | "component"))
            && pair[1].span == span
            && matches!(&pair[1].tok, crate::token::Tok::Ident(name) if name == spelling)
    })
}

/// The exact authored nominal declaration, including its whole source range.
#[must_use]
pub fn hierarchy_outline(
    name: &str,
    source: &str,
    span: Span,
    spelling: &str,
) -> Option<OutlineSymbol> {
    let mut report = yog_analysis::Report::new(name, source);
    let tokens = crate::lexer::lex(source, &mut report);
    if !authored_type_name(&tokens, span, spelling) {
        return None;
    }
    let outline = document_outline(name, source);
    let mut matches = Vec::new();
    collect_hierarchy_symbols(&outline, span, spelling, &mut matches);
    let [one] = matches.as_slice() else {
        return None;
    };
    let mut found = (**one).clone();
    found.children.clear();
    Some(found)
}

fn collect_hierarchy_symbols<'a>(
    symbols: &'a [OutlineSymbol],
    span: Span,
    spelling: &str,
    out: &mut Vec<&'a OutlineSymbol>,
) {
    for symbol in symbols {
        if symbol.selection == span
            && symbol.name == spelling
            && matches!(
                symbol.kind,
                OutlineKind::Class
                    | OutlineKind::Struct
                    | OutlineKind::Interface
                    | OutlineKind::Enum
            )
        {
            out.push(symbol);
        }
        collect_hierarchy_symbols(&symbol.children, span, spelling, out);
    }
}

fn declarations(source: &str, decls: &[Decl], member: bool, end: u32) -> Vec<OutlineSymbol> {
    let mut symbols = Vec::new();
    for (index, decl) in decls.iter().enumerate() {
        if let DeclKind::Namespace { path, body: None } = &decl.kind {
            // A file-scoped namespace owns the remaining declarations.
            let span = Span {
                start: decl.span.start,
                end,
            };
            if let Some(mut symbol) = namespace(source, path, span) {
                symbol.children = declarations(source, &decls[index + 1..], false, end);
                symbols.push(symbol);
                break;
            }
        }
        if let Some(symbol) = declaration(source, decl, member) {
            symbols.push(symbol);
        }
    }
    symbols
}

fn declaration(source: &str, decl: &Decl, member: bool) -> Option<OutlineSymbol> {
    let mut symbol = declaration_symbol(source, decl, member)?;
    match &decl.kind {
        DeclKind::Method(method) => append_body(source, method.body.as_ref(), &mut symbol.children),
        DeclKind::Operator(operator) => {
            append_body(source, operator.method.body.as_ref(), &mut symbol.children);
        }
        DeclKind::Ctor(ctor) => append_block(source, &ctor.body, &mut symbol.children),
        DeclKind::Test { body, .. } | DeclKind::System { body, .. } => {
            append_block(source, body, &mut symbol.children);
        }
        DeclKind::Property {
            accessors, value, ..
        } => {
            for accessor in accessors {
                append_body(source, accessor.body.as_ref(), &mut symbol.children);
            }
            if let Some(expr) = value {
                append_expression(source, expr, &mut symbol.children);
            }
        }
        DeclKind::Field(field) => {
            if let Some(expr) = &field.value {
                append_expression(source, expr, &mut symbol.children);
            }
        }
        DeclKind::Indexer(indexer) => {
            for accessor in &indexer.accessors {
                append_body(source, accessor.body.as_ref(), &mut symbol.children);
            }
        }
        _ => {}
    }
    Some(symbol)
}

fn append_body(source: &str, body: Option<&MethodBody>, children: &mut Vec<OutlineSymbol>) {
    match body {
        Some(MethodBody::Block(block)) => append_block(source, block, children),
        Some(MethodBody::Expr(expr)) => append_expression(source, expr, children),
        None => {}
    }
}

fn append_block(source: &str, block: &Block, children: &mut Vec<OutlineSymbol>) {
    append_statements(source, &block.stmts, children);
}

fn append_statements(source: &str, statements: &[Stmt], children: &mut Vec<OutlineSymbol>) {
    for statement in statements {
        append_locals(source, statement, children);
        // each_expr covers nested statements but excludes local function bodies:
        // those are visited separately under their own declaration.
        statement.each_expr(&mut |expr| append_expression(source, expr, children));
    }
}

fn append_expression(source: &str, expr: &Expr, children: &mut Vec<OutlineSymbol>) {
    match &expr.kind {
        ExprKind::Lambda {
            body: LambdaBody::Block(statements),
            ..
        } => {
            append_statements(source, statements, children);
        }
        ExprKind::Lambda {
            body: LambdaBody::Expr(body),
            ..
        } => {
            append_expression(source, body, children);
        }
        _ => expr.each_child(|child| append_expression(source, child, children)),
    }
}

fn append_locals(source: &str, statement: &Stmt, children: &mut Vec<OutlineSymbol>) {
    if let Stmt::Function(decl) = statement {
        children.extend(declaration(source, decl, false));
    } else {
        for nested in statement.inner() {
            append_locals(source, nested, children);
        }
    }
}

fn declaration_symbol(source: &str, decl: &Decl, member: bool) -> Option<OutlineSymbol> {
    let span = decl.span;
    let (name, kind, body) = match &decl.kind {
        DeclKind::Namespace {
            path,
            body: Some(body),
        } => {
            let mut symbol = namespace(source, path, span)?;
            symbol.children = declarations(source, body, false, span.end);
            return Some(symbol);
        }
        DeclKind::Mod { name, body } => (name, OutlineKind::Module, body.as_slice()),
        DeclKind::Type {
            word,
            name,
            value,
            body,
            ..
        } => {
            let kind = if word.text == crate::words::interface::WORD.text {
                OutlineKind::Interface
            } else if *value {
                OutlineKind::Struct
            } else {
                OutlineKind::Class
            };
            (name, kind, body.as_slice())
        }
        DeclKind::Enum {
            name,
            variants,
            body,
            ..
        } => {
            let mut symbol = named(source, name, OutlineKind::Enum, span)?;
            symbol.children = variants
                .iter()
                .filter_map(|variant| {
                    named(source, &variant.name, OutlineKind::EnumMember, variant.span)
                })
                .collect();
            symbol
                .children
                .extend(declarations(source, body, true, span.end));
            return Some(symbol);
        }
        DeclKind::Content { name, body, .. } | DeclKind::Screen { name, body, .. } => {
            (name, OutlineKind::Class, body.as_slice())
        }
        DeclKind::Component { name, body, .. } => (name, OutlineKind::Struct, body.as_slice()),
        DeclKind::Method(method) => {
            let kind = if member {
                OutlineKind::Method
            } else {
                OutlineKind::Function
            };
            let mut symbol = named(source, &method.name, kind, span)?;
            symbol.detail = method_signature(source, method.signature, method.name.span);
            return Some(symbol);
        }
        DeclKind::Delegate(method) => {
            let mut symbol = named(source, &method.name, OutlineKind::Alias, span)?;
            symbol.detail = method_signature(source, method.signature, method.name.span);
            return Some(symbol);
        }
        DeclKind::Command {
            name,
            name_span,
            body,
        } => {
            let mut item = symbol(source, name.clone(), OutlineKind::Module, span, *name_span)?;
            item.detail = Some(crate::words::command::WORD.text.to_owned());
            item.children = declarations(source, body, true, span.end);
            return Some(item);
        }
        DeclKind::Test {
            name, name_span, ..
        } => {
            let mut item = symbol(
                source,
                name.clone(),
                OutlineKind::Function,
                span,
                *name_span,
            )?;
            item.detail = Some(crate::words::test::WORD.text.to_owned());
            return Some(item);
        }
        DeclKind::Indexer(indexer) => {
            let name = Name {
                text: crate::words::this::WORD.text.to_owned(),
                span: indexer.name_span,
            };
            return named(source, &name, OutlineKind::Property, span);
        }
        DeclKind::Operator(operator) => {
            let selection = operator.method.name.span;
            let name = source.get(selection.start as usize..selection.end as usize)?;
            return symbol(
                source,
                format!("{} {name}", crate::words::operator::WORD.text),
                OutlineKind::Method,
                span,
                selection,
            );
        }
        DeclKind::Extend { ty, body, .. } => {
            let name = source.get(ty.span.start as usize..ty.span.end as usize)?;
            let mut item = symbol(source, name.to_owned(), OutlineKind::Class, span, ty.span)?;
            item.detail = Some(crate::words::extend::WORD.text.to_owned());
            item.children = declarations(source, body, true, span.end);
            return Some(item);
        }
        DeclKind::Patch(patch) => {
            let selection = patch.target.span;
            let name = source.get(selection.start as usize..selection.end as usize)?;
            let mut item = symbol(source, name.to_owned(), OutlineKind::Class, span, selection)?;
            item.detail = Some(crate::words::patch::WORD.text.to_owned());
            item.children = patch
                .items
                .iter()
                .filter_map(|member| match member {
                    crate::ast::PatchItem::Add(decl) => declaration(source, decl, true),
                    _ => None,
                })
                .collect();
            return Some(item);
        }
        DeclKind::Ctor(ctor) => (&ctor.name, OutlineKind::Constructor, &[][..]),
        DeclKind::Field(field) => {
            let kind = if decl.has(Modifier::Const) {
                OutlineKind::Constant
            } else {
                OutlineKind::Field
            };
            (&field.name, kind, &[][..])
        }
        DeclKind::Property { name, .. } => (name, OutlineKind::Property, &[][..]),
        DeclKind::Prop(prop) => (&prop.name, OutlineKind::Property, &[][..]),
        DeclKind::Event { name, .. } => (name, OutlineKind::Event, &[][..]),
        DeclKind::Alias { name, .. } | DeclKind::Unit { name, .. } => {
            (name, OutlineKind::Alias, &[][..])
        }
        DeclKind::System { name, .. } => (name, OutlineKind::Function, &[][..]),
        _ => return None,
    };
    let mut symbol = named(source, name, kind, span)?;
    symbol.children = declarations(source, body, true, span.end);
    Some(symbol)
}

fn namespace(source: &str, path: &[Name], span: Span) -> Option<OutlineSymbol> {
    if path
        .iter()
        .any(|name| !written_name(source, name.span, &name.text))
    {
        return None;
    }
    let selection = path.first()?.span.to(path.last()?.span);
    let name = path
        .iter()
        .map(|name| name.text.as_str())
        .collect::<Vec<_>>()
        .join(".");
    symbol(source, name, OutlineKind::Namespace, span, selection)
}

fn named(source: &str, name: &Name, kind: OutlineKind, span: Span) -> Option<OutlineSymbol> {
    if !written_name(source, name.span, &name.text) {
        return None;
    }
    symbol(source, name.text.clone(), kind, span, name.span)
}

fn symbol(
    source: &str,
    name: String,
    kind: OutlineKind,
    span: Span,
    selection: Span,
) -> Option<OutlineSymbol> {
    if name.trim().is_empty()
        || span.start > selection.start
        || span.end < selection.end
        || selection.start >= selection.end
        || source.get(span.start as usize..span.end as usize).is_none()
        || source
            .get(selection.start as usize..selection.end as usize)
            .is_none()
    {
        return None;
    }
    Some(OutlineSymbol {
        name,
        kind,
        span,
        selection,
        detail: None,
        children: Vec::new(),
    })
}

fn insert(symbols: &mut Vec<OutlineSymbol>, symbol: OutlineSymbol) {
    // Declarations removed by macro expansion still belong to their authored
    // enclosing namespace/type; their source range identifies that parent.
    if let Some(parent) = symbols
        .iter_mut()
        .find(|node| node.span.start < symbol.span.start && node.span.end >= symbol.span.end)
    {
        insert(&mut parent.children, symbol);
    } else {
        symbols.push(symbol);
    }
}

fn sort(symbols: &mut Vec<OutlineSymbol>) {
    symbols.sort_by_key(|symbol| (symbol.span.start, symbol.selection.start));
    symbols.dedup_by_key(|symbol| (symbol.selection.start, symbol.selection.end));
    for symbol in symbols {
        symbol.children.retain(|child| {
            child.span.start >= symbol.span.start && child.span.end <= symbol.span.end
        });
        sort(&mut symbol.children);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_at(source: &str, span: Span) -> &str {
        &source[span.start as usize..span.end as usize]
    }

    #[test]
    fn native_declaration_ranges_cover_authored_names_and_bodies() {
        let source = concat!(
            "namespace Demo {\n",
            "enum Mode { Idle, Ready(i32 Count) }\n",
            "command \"ping\" { server void Go(Sender source) {} }\n",
            "test \"works 💡\" {}\n",
            "class Reader { i32 this[i32 idx] { get => idx; } }\n",
            "}\n",
        );
        let outline = document_outline("demo.ys", source);
        let children = &outline[0].children;
        assert_eq!(
            children
                .iter()
                .map(|symbol| symbol.name.as_str())
                .collect::<Vec<_>>(),
            ["Mode", "ping", "works 💡", "Reader"]
        );
        let variant = &children[0].children[1];
        assert_eq!(text_at(source, variant.span), "Ready(i32 Count)");
        assert_eq!(text_at(source, variant.selection), "Ready");
        assert_eq!(text_at(source, children[1].selection), "\"ping\"");
        assert_eq!(children[1].children[0].name, "Go");
        assert_eq!(text_at(source, children[2].selection), "\"works 💡\"");
        assert_eq!(text_at(source, children[3].children[0].selection), "this");
    }

    #[test]
    fn constructor_and_accessors_own_their_authored_local_functions() {
        let source = concat!(
            "class Reader {\n",
            "    Reader() { void WarmUp() {} WarmUp(); }\n",
            "    i32 Size { get { i32 Measure() => 3; return Measure(); } }\n",
            "}\n",
        );
        let outline = document_outline("demo.ys", source);
        let members = &outline[0].children;
        for (member, name) in members.iter().zip(["WarmUp", "Measure"]) {
            let local = &member.children[0];
            assert_eq!(local.kind, OutlineKind::Function);
            assert_eq!(text_at(source, local.selection), name);
        }
        assert_eq!(members.len(), 2);
    }

    #[test]
    fn lambda_locals_in_initializers_belong_to_field_and_property() {
        let source = concat!(
            "using System;\n",
            "class Reader {\n",
            "    Func<i32> Field = () => { i32 Make() => 3; return Make(); };\n",
            "    Func<i32> Property => () => { i32 Make() => 4; return Make(); };\n",
            "}\n",
        );
        let outline = document_outline("demo.ys", source);
        let members = &outline[0].children;
        assert_eq!(members.len(), 2);
        for (member, name) in members.iter().zip(["Field", "Property"]) {
            assert_eq!(member.name, name);
            assert_eq!(member.children.len(), 1);
            let local = &member.children[0];
            assert_eq!(local.kind, OutlineKind::Function);
            assert_eq!(text_at(source, local.selection), "Make");
        }
        assert_ne!(
            members[0].children[0].selection,
            members[1].children[0].selection
        );
    }

    #[test]
    fn outline_omits_synthetic_expansion_names_and_retains_complete_declarations() {
        let source =
            "macro Make { () => { class Phantom {} }; }\nMake!()\nclass Real {}\nclass Broken {";
        let symbols = document_outline("demo.ys", source);
        assert_eq!(
            symbols
                .iter()
                .map(|symbol| symbol.name.as_str())
                .collect::<Vec<_>>(),
            ["Make", "Real"]
        );
        assert_eq!(
            text_at(source, symbols[0].span),
            "macro Make { () => { class Phantom {} }; }"
        );
    }
}
