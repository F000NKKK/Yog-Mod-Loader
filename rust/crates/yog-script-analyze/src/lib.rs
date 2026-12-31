//! Yog Script (`.ys`) and Yog Nanite Script (`.yns`): the language a Yog
//! mod is written in (`docs/design/ys.md`, `docs/design/ys-grammar.md`).
//! This crate reads a source into its syntax tree, resolves its names and
//! says what's wrong with it, as Diagnostics placed in the source.

mod source;

pub use source::token;

pub mod ast;
mod borrowck;
pub mod index;
mod lexer;
mod linq;
pub use linq::{
    EXACT_I32_AVERAGE_INPUT_LIMIT, PipelineTerminal, PrimitiveLinq, PrimitiveLinqOperation,
    PrimitivePipeline, PrimitiveStage, SequenceStorage, ValueSequence, ValueSequenceEqual,
    ValueWindow, WindowKind,
};
pub mod macros;
pub mod parser;
pub mod resolve;
pub mod system;
mod typeck;

pub use typeck::commands::command_arg;
pub use typeck::{
    InterfaceLoan, InterfaceMethodSlot, Message, MessageTemplate, MethodUse, ObjectClassSlots,
    ObjectInterface, ObjectInterfaceSlots, ObjectInterfaceTemplate, ObjectMember, ObjectMemberKind,
    ObjectMethodDeclaration, ObjectMethodSlot, ObjectPass, ObjectTypeParameter, ObjectVariance,
    OperatorUse, Quoted, Type, Types, body_yields, builtin_type, content_path,
    describe_object_class_slots, describe_object_interface, describe_object_interface_identity,
    describe_object_interface_slots, describe_object_interface_template, holes, item_of, leaves,
    list_item, system_name, system_type,
};
pub mod versions;
pub mod words;

/// How Yog Script spells what its reader reads: what a writer of it
/// (`yog-codegen-ys`) writes the same way.
pub mod spelling {
    pub use crate::lexer::VERBATIM;
    pub use crate::lexer::string::{CLOSE, ESCAPE, ESCAPES, OPEN, QUOTE, UNICODE_OPEN};

    /// Whether the reader accepts this unescaped identifier spelling.
    /// Reserved words are valid names after escaping.
    #[must_use]
    pub fn is_identifier(name: &str) -> bool {
        let mut chars = name.chars();
        chars.next().is_some_and(crate::lexer::is_ident_start)
            && chars.all(crate::lexer::is_ident_char)
    }

    /// Whether `name` is reserved: a keyword, written `@name` as a name.
    #[must_use]
    pub fn is_keyword(name: &str) -> bool {
        crate::words::reserved(name).is_some()
    }
}
pub mod yog;

mod collections;
pub use collections::{CollectionKind, CollectionKinds};
mod completion;
pub use completion::{
    Completion, CompletionDeclaration, CompletionName, complete_expressions, complete_locals,
    complete_members_in, is_member_completion,
};

mod signature;
pub use signature::{CallSignature, SignatureHelp, signature_help};

mod call_hierarchy;
pub use call_hierarchy::{CallDocument, CallSite, CallTarget, Callable, checked_calls};

mod folding;
pub use folding::folding_ranges;

mod format;
pub use format::{
    format_source, format_source_with_attributes, formatting_brace_range, has_procedural_markers,
};

mod inlay;
pub use inlay::{
    InferredTypeHint, InlayHints, ParameterNameHint, inferred_type_hints, inlay_hints,
};

mod interface_fix;
pub use interface_fix::{
    ExtractInterface, InterfaceFix, InterfaceInsertion, extract_interface, generate_interface,
    remap_interface_span,
};
mod pull_member;
mod pull_property;
pub use pull_member::pull_member_up;
mod organize_imports;
pub use organize_imports::{unused_usings, unused_usings_with_attributes};
mod quickfix;
pub use quickfix::{ImportCompletion, ImportFix, complete_imports, missing_import};

mod variable_refactor;
pub use variable_refactor::{VariableRefactor, VariableRefactorKind, variable_refactors};
mod rename;
pub use rename::{
    RenameError, authored_identifier_spans, authored_rename_spans, prepare_local_rename,
    remap_rename_span, rename_identifier, rename_local,
};

mod outline;
pub use outline::{OutlineKind, OutlineSymbol, document_outline, hierarchy_outline};

mod semantic;
pub use semantic::{
    EditorAnalysis, HierarchyNode, ProjectDefinition, SemanticKind, SemanticToken, TypeDefinition,
    TypeHierarchy, check_with_semantics, editor_analysis, method_family_source_safe,
    method_rename_family, method_signature, semantic_tokens, type_definition, type_hierarchy,
    type_implementations,
};

use std::path::Path;

use yog_data::Diagnostic;
use yog_ids::Format;

/// A source read: its tree (what could be read of it) and its problems.
#[derive(Debug)]
pub struct Parsed {
    pub file: ast::File,
    pub problems: Vec<Diagnostic>,
}

/// A source checked: its tree, what its names stand for, its problems.
#[derive(Debug)]
pub struct Checked {
    pub file: ast::File,
    pub symbols: resolve::Symbols,
    pub problems: Vec<Diagnostic>,
    /// Each expression's type (none when the source had errors before types).
    pub types: Types,
    macro_symbols: macros::Symbols,
    async_keywords: Vec<(token::Span, &'static str)>,
}

/// The source `src` of the file `name` read; patches are allowed when it's
/// a `.yns` file (read as the newest game version Yog runs on).
#[must_use]
pub fn parse(name: &str, src: &str) -> Parsed {
    let mut report = yog_analysis::Report::new(name, src);
    let file = read(name, src, (versions::newest(), Env::default()), &mut report);
    Parsed {
        file,
        problems: report.out,
    }
}

/// The source `src` of the file `name` read, its names resolved and its
/// types checked (the game's unknown): what the editors report.
#[must_use]
pub fn check(name: &str, src: &str) -> Checked {
    check_with(name, src, None)
}

/// [`check`] of a `.yns` with the game's classes of one of the versions
/// it targets: what `yog build` reports, once a version. A `.ys` reaches
/// Yog, not the game: `game` is ignored for it.
#[must_use]
pub fn check_with(name: &str, src: &str, game: Option<&index::ClassIndex>) -> Checked {
    check_in(
        name,
        src,
        Env {
            game,
            ..Env::default()
        },
    )
}

/// What a source is checked in: the game's classes (a `.yns`'s, of one
/// version), the build's procedural macros.
#[derive(Clone, Copy, Default)]
pub struct Env<'a> {
    pub game: Option<&'a index::ClassIndex>,
    pub macros: Option<&'a dyn macros::ProcMacros>,
    /// The mod's files, for `include_str!`.
    pub files: Option<&'a dyn macros::ModFiles>,
    /// The mod says it sends to the server (`yog.toml`: `[network] to_server`).
    pub to_server: bool,
    /// The mod's content files, each (kind, id) — what its content
    /// declarations bind to; `None`: not known (not checked).
    pub content: Option<&'a [(String, String)]>,
    /// The mod's other sources' declarations ([`declarations`]): its
    /// project, whose types, extensions and events this source reaches as
    /// a C# project's files reach each other's.
    pub others: &'a [&'a [ast::Decl]],
}

/// Source `src`'s declarations, read (macros expanded) as its check reads
/// them: what the other sources of its mod reach ([`Env::others`]). What's
/// wrong with it is its own check's to report.
#[must_use]
pub fn declarations(name: &str, src: &str, env: Env<'_>) -> Vec<ast::Decl> {
    let mut report = yog_analysis::Report::new(name, src);
    let mc = env.game.map_or(versions::newest(), |g| g.mc.as_str());
    read(name, src, (mc, env), &mut report).decls
}

/// [`check_with`] in `env`.
#[must_use]
pub fn check_in(name: &str, src: &str, env: Env<'_>) -> Checked {
    check_source(name, src, env, false)
}

fn check_source(name: &str, src: &str, env: Env<'_>, collect_semantics: bool) -> Checked {
    check_source_for(name, src, env, collect_semantics, None)
}

#[derive(Clone, Copy)]
pub(crate) enum Navigation {
    Implementations(usize),
    Hierarchy(usize),
    MethodFamily(usize),
}

fn check_source_for(
    name: &str,
    src: &str,
    env: Env<'_>,
    collect_semantics: bool,
    navigation: Option<Navigation>,
) -> Checked {
    let game = env.game;
    let mut report = yog_analysis::Report::new(name, src);
    // A `.yns` is read as the version whose classes it's checked with.
    let mc = game.map_or(versions::newest(), |g| g.mc.as_str());
    let mut macro_symbols = Vec::new();
    let mut async_keywords = Vec::new();
    let file = read_with_macros(
        name,
        src,
        (mc, env),
        &mut report,
        collect_semantics.then_some(&mut macro_symbols),
        collect_semantics.then_some(&mut async_keywords),
    );
    let symbols = resolve::resolve(&file, &mut report, collect_semantics);
    let game = game.filter(|_| is_nanites(name));
    // Types are checked in what reads and resolves cleanly: a broken tree
    // would only report the same problem again.
    let mut types = Types::default();
    if !report.out.iter().any(yog_data::Diagnostic::is_error) {
        let side = typeck::Allowed {
            nanites: is_nanites(name),
            to_server: env.to_server,
            content: env.content.map(<[_]>::to_vec),
        };
        types = typeck::check(
            &file,
            side,
            (game, env.others),
            &mut report,
            symbols.written_types.as_ref(),
            navigation.map(|query| (src, query)),
        );
        borrowck::check(&file, &types, &mut report);
    }
    Checked {
        file,
        symbols,
        problems: report.out,
        types,
        macro_symbols,
        async_keywords,
    }
}

/// The source read as game version `mc`, with the build's macros and files (`env`).
fn read(
    name: &str,
    src: &str,
    (mc, env): (&str, Env<'_>),
    report: &mut yog_analysis::Report<'_>,
) -> ast::File {
    read_with_macros(name, src, (mc, env), report, None, None)
}

fn read_with_macros(
    name: &str,
    src: &str,
    (mc, env): (&str, Env<'_>),
    report: &mut yog_analysis::Report<'_>,
    macro_symbols: Option<&mut macros::Symbols>,
    async_keywords: Option<&mut Vec<(token::Span, &'static str)>>,
) -> ast::File {
    let nanites = is_nanites(name);
    let tokens =
        source_tokens_with_macros(name, src, (mc, env), report, macro_symbols, async_keywords);
    let file = parser::Parser::new(&tokens, report, nanites).file();
    check_targets(&file, nanites, report);
    file
}

fn source_tokens(
    name: &str,
    src: &str,
    (mc, env): (&str, Env<'_>),
    report: &mut yog_analysis::Report<'_>,
) -> Vec<token::Token> {
    source_tokens_with_macros(name, src, (mc, env), report, None, None)
}

fn source_tokens_with_macros(
    name: &str,
    src: &str,
    (mc, env): (&str, Env<'_>),
    report: &mut yog_analysis::Report<'_>,
    macro_symbols: Option<&mut macros::Symbols>,
    async_keywords: Option<&mut Vec<(token::Span, &'static str)>>,
) -> Vec<token::Token> {
    let text = preprocessed(src, mc, is_nanites(name), report);
    let tokens = lexer::lex(&text, report);
    if let Some(keywords) = async_keywords {
        collect_async_keywords(&tokens, keywords);
    }
    macros::expand(
        tokens,
        (&text, name),
        (env.macros, env.files),
        report,
        macro_symbols,
    )
}

/// Record reserved words from the existing editor lex pass, before macros
/// can synthesize source locations. Interpolated expressions have real tokens.
fn collect_async_keywords(tokens: &[token::Token], out: &mut Vec<(token::Span, &'static str)>) {
    for token in tokens {
        match &token.tok {
            token::Tok::Keyword(word) if matches!(word.text, "async" | "await") => {
                out.push((token.span, word.text))
            }
            token::Tok::Str(parts) => {
                for part in parts {
                    if let token::StrPart::Expr { tokens, .. } = part {
                        collect_async_keywords(tokens, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// `src` as game version `mc` reads it: a `.yns`'s `#if MC >= 1.21`
/// directives (C#'s, by the toolkit's preprocessor, which knows nothing of
/// Yog: it's handed the variable) applied; a `.ys` has none, as it runs on
/// every version unchanged.
fn preprocessed(
    src: &str,
    mc: &str,
    nanites: bool,
    report: &mut yog_analysis::Report<'_>,
) -> String {
    use yog_analysis::preprocess::{Defines, Problem};
    use yog_ids::script_problem::DIRECTIVE;
    let defines: Defines = if nanites {
        [(yog_ids::script_define::GAME.to_string(), mc.to_string())].into()
    } else {
        Defines::new()
    };
    let out = yog_analysis::preprocess::preprocess(src, &defines);
    for (at, problem) in out.problems {
        let span = source::token::Span::new(at.start, at.end);
        let message = match problem {
            Problem::Unmatched => "no `#if` before it, or after `#else`".to_string(),
            Problem::Unterminated => "this `#if` never ends: `#endif`".to_string(),
            Problem::BadCondition(why) => format!("the condition doesn't read: {why}"),
        };
        report.error(DIRECTIVE, span, message);
    }
    if out.directives && !nanites {
        report.error(
            DIRECTIVE,
            source::token::Span::default(),
            "a `.ys` runs on every game version unchanged: directives (`#if`) are for a `.yns`",
        );
    }
    out.text
}

/// Whether the file `name` is Yog Nanite Script (`.yns`): patches allowed,
/// the game's classes reachable.
#[must_use]
pub fn is_nanites(name: &str) -> bool {
    Format::Nanites.is(Path::new(name))
}

/// The game versions a `.yns` says it's for (`targets mc …;`).
#[must_use]
pub fn targets(file: &ast::File) -> Option<&ast::VersionCond> {
    file.decls.iter().find_map(|d| match &d.kind {
        ast::DeclKind::Targets(cond) => Some(cond),
        _ => None,
    })
}

/// A `.yns` names its versions once; a `.ys` doesn't (the mod does).
fn check_targets(file: &ast::File, nanites: bool, report: &mut yog_analysis::Report<'_>) {
    use yog_ids::script_problem::TARGETS;
    let all: Vec<_> = file
        .decls
        .iter()
        .filter(|d| matches!(d.kind, ast::DeclKind::Targets(_)))
        .collect();
    match (nanites, all.as_slice()) {
        (true, []) => {
            let all = yog_ids::game_version::ALL_VALUES;
            let (oldest, newest) = (all.first().unwrap_or(&""), all.last().unwrap_or(&""));
            report.error(
                TARGETS,
                source::token::Span::default(),
                format!("a `.yns` says which game versions its patches are for: `targets mc {oldest}..{newest};`"),
            );
        }
        (true, [_, again, ..]) => report.error(TARGETS, again.span, "`targets` is said once a file"),
        (false, [first, ..]) => report.error(
            TARGETS,
            first.span,
            "`targets` is for `.yns` files: a `.ys` reaches Yog, not the game, so it runs on the mod's every version",
        ),
        _ => {}
    }
}

/// The library class content of kind `kind` inherits (`block`'s
/// `BlockObject`), when its kind has one.
#[must_use]
pub fn content_base(kind: &str) -> Option<&'static str> {
    match kind {
        k if k == yog_ids::kind::BLOCK => Some(yog_script_ids::system::BLOCK_OBJECT),
        k if k == yog_ids::kind::ITEM => Some(yog_script_ids::system::ITEM_OBJECT),
        k if k == yog_ids::kind::ENTITY => Some(yog_script_ids::system::ENTITY_OBJECT),
        _ => None,
    }
}
