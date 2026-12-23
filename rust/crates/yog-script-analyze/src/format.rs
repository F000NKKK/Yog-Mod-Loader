//! Format authored tokens without rewriting source spellings or macro inputs.

use std::ops::Range;

use crate::token::{Punct, Span, Tok, Token};

#[derive(Clone, Copy)]
struct Piece {
    from: usize,
    to: usize,
    punct: Option<Punct>,
    comment: bool,
    line_comment: bool,
}

/// Formats complete whitespace gaps inside the selected UTF-8 byte range.
/// Keeps macro definitions and built-in arguments verbatim. Potential
/// procedural expansion makes its remaining source opaque.
#[must_use]
pub fn format_source(
    name: &str,
    source: &str,
    tab_size: usize,
    insert_spaces: bool,
    range: Option<Range<usize>>,
) -> Option<String> {
    format_source_with_attributes(name, source, tab_size, insert_spaces, range, &[])
}

/// As [`format_source`], but a caller that knows the build has no procedural
/// macro library may supply exact resolver-proven ordinary attribute names.
/// Their arguments stay opaque, not the following ordinary declaration.
#[must_use]
pub fn format_source_with_attributes(
    name: &str,
    source: &str,
    tab_size: usize,
    insert_spaces: bool,
    range: Option<Range<usize>>,
    ordinary: &[Span],
) -> Option<String> {
    let range = range.unwrap_or(0..source.len());
    source.get(range.clone())?;
    if !(1..=32).contains(&tab_size) {
        return None;
    }
    let tokens = checked_lex(name, source)?;
    let protected = protected_ranges(source.len(), &tokens, ordinary)?;
    let pieces = source_pieces(source, &tokens)?;
    let indent = if insert_spaces {
        " ".repeat(tab_size)
    } else {
        "\t".to_owned()
    };
    let formatted = render(source, &pieces, &indent, range, &protected)?;
    let after = checked_lex(name, &formatted)?;
    unchanged_tokens(source, &tokens, &formatted, &after).then_some(formatted)
}

/// The exact brace block ending at the newly typed token, not a string or
/// comment delimiter. The edit range never includes surrounding sibling code.
#[must_use]
pub fn formatting_brace_range(name: &str, source: &str, after: usize) -> Option<Range<usize>> {
    let tokens = checked_lex(name, source)?;
    let end = tokens.iter().position(|token| {
        token.span.end as usize == after && punct(token) == Some(Punct::RBrace)
    })?;
    let ends = group_ends(&tokens)?;
    let start = ends.iter().position(|index| *index == Some(end))?;
    Some(tokens[start].span.start as usize..after)
}

/// The procedural macro metadata defined by the language. A project with any
/// matching authored marker must retain conservative formatting.
#[must_use]
pub fn has_procedural_markers(decls: &[crate::ast::Decl]) -> bool {
    use yog_script_ids::system::{DERIVE_MACRO, MACRO, PROC_MACRO};
    decls.iter().any(|decl| {
        decl.attributes.iter().any(|attribute| {
            attribute
                .path
                .last()
                .is_some_and(|name| matches!(name.text.as_str(), MACRO | PROC_MACRO | DERIVE_MACRO))
        }) || has_procedural_markers(decl.kind.members())
    })
}

fn checked_lex(name: &str, source: &str) -> Option<Vec<Token>> {
    if yog_analysis::preprocess::preprocess(source, &Default::default()).directives {
        return None;
    }
    let mut report = yog_analysis::Report::new(name, source);
    let mut tokens = crate::lexer::lex(source, &mut report);
    if report.out.iter().any(yog_data::Diagnostic::is_error) {
        return None;
    }
    tokens.pop();
    Some(tokens)
}

fn punct(token: &Token) -> Option<Punct> {
    match token.tok {
        Tok::Punct(p) => Some(p),
        _ => None,
    }
}

fn closer(p: Punct) -> Option<Punct> {
    match p {
        Punct::LBrace => Some(Punct::RBrace),
        Punct::LParen => Some(Punct::RParen),
        Punct::LBracket => Some(Punct::RBracket),
        _ => None,
    }
}

fn is_closer(p: Punct) -> bool {
    matches!(p, Punct::RBrace | Punct::RParen | Punct::RBracket)
}

/// Match the compiler's take_macros declaration shape, not spelling guesses.
fn local_declaration(tokens: &[Token]) -> bool {
    let [keyword, name, body] = tokens else {
        return false;
    };
    matches!(&keyword.tok, Tok::Keyword(word) if **word == crate::words::r#macro::WORD)
        && matches!(name.tok, Tok::Ident(_))
        && punct(body) == Some(Punct::LBrace)
}

/// The open groups' closing token indices. Reject mismatched delimiters.
fn group_ends(tokens: &[Token]) -> Option<Vec<Option<usize>>> {
    let mut ends = vec![None; tokens.len()];
    let mut stack = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let Some(p) = punct(token) else { continue };
        if let Some(close) = closer(p) {
            stack.push((i, close));
        } else if is_closer(p) {
            let (open, expected) = stack.pop()?;
            if expected != p {
                return None;
            }
            ends[open] = Some(i);
        }
    }
    stack.is_empty().then_some(ends)
}

fn joined_macro(tokens: &[Token], i: usize) -> Option<(&str, usize)> {
    let [name, bang, open] = tokens.get(i..i + 3)? else {
        return None;
    };
    let Tok::Ident(text) = &name.tok else {
        return None;
    };
    (punct(bang) == Some(Punct::Bang)
        && punct(open).and_then(closer).is_some()
        && name.span.end == bang.span.start
        && bang.span.end == open.span.start)
        .then_some((text.as_str(), i + 2))
}

fn add_protected(ranges: &mut Vec<Range<usize>>, span: Range<usize>) {
    if let Some(last) = ranges.last_mut().filter(|last| last.end >= span.start) {
        last.end = last.end.max(span.end);
    } else {
        ranges.push(span);
    }
}

fn possible_attribute(tokens: &[Token], i: usize, local: bool) -> bool {
    punct(&tokens[i]) == Some(Punct::LBracket)
        && (local
            || tokens
                .get(i + 1)
                .is_some_and(|next| matches!(next.tok, Tok::Ident(_))))
}

/// Check the final authored identifier of a simple or qualified attribute
/// path, never an identifier inside an argument expression.
pub(crate) fn resolved_attribute(tokens: &[Token], ordinary: &[Span]) -> bool {
    let Some(first) = tokens
        .first()
        .filter(|token| matches!(token.tok, Tok::Ident(_)))
    else {
        return false;
    };
    let mut last = first;
    for pair in tokens[1..].as_chunks::<2>().0 {
        if punct(&pair[0]) != Some(Punct::Dot) || !matches!(pair[1].tok, Tok::Ident(_)) {
            break;
        }
        last = &pair[1];
    }
    ordinary.contains(&last.span)
}

/// The compiler strips local macro definitions before expansion. An invocation
/// can still transcribe arbitrary tokens, including attributes of following
/// declarations. The project macro library may also observe raw input text.
/// Without running user macros, only built-ins are known here. Protect a
/// complete uncertain suffix rather than guessing its eventual expansion.
fn protected_ranges(
    source_len: usize,
    tokens: &[Token],
    ordinary: &[Span],
) -> Option<Vec<Range<usize>>> {
    let ends = group_ends(tokens)?;
    let local = tokens.windows(3).any(local_declaration);
    let mut ranges = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let from = tokens[i].span.start as usize;
        if tokens.get(i..i + 3).is_some_and(local_declaration) {
            let last = ends[i + 2]?;
            add_protected(&mut ranges, from..tokens[last].span.end as usize);
            i = last + 1;
            continue;
        }
        if possible_attribute(tokens, i, local) {
            let last = ends[i]?;
            if local || !resolved_attribute(&tokens[i + 1..last], ordinary) {
                add_protected(&mut ranges, from..source_len);
                break;
            }
            // An ordinary attribute's exact arguments stay untouched, but
            // its following class/method/property body is not macro input.
            add_protected(&mut ranges, from..tokens[last].span.end as usize);
            i = last + 1;
            continue;
        }
        if let Some((name, open)) = joined_macro(tokens, i) {
            if local
                || punct(&tokens[open]) != Some(Punct::LParen)
                || crate::macros::builtin::named(name).is_none()
            {
                add_protected(&mut ranges, from..source_len);
                break;
            }
            let last = ends[open]?;
            add_protected(&mut ranges, from..tokens[last].span.end as usize);
            // Inspect the built-in's inner tokens too: a nested procedural
            // invocation/attribute may expand before the built-in is parsed.
        }
        i += 1;
    }
    Some(ranges)
}

fn source_pieces(source: &str, tokens: &[Token]) -> Option<Vec<Piece>> {
    let mut pieces = Vec::new();
    let mut end = 0;
    for token in tokens {
        let start = token.span.start as usize;
        trivia(source, end..start, &mut pieces)?;
        end = token.span.end as usize;
        let doc = matches!(token.tok, Tok::Doc(_));
        if doc && source.as_bytes().get(end) == Some(&b'\n') && source[..end].ends_with('\r') {
            end -= 1;
        }
        pieces.push(Piece {
            from: start,
            to: end,
            punct: punct(token),
            comment: doc,
            line_comment: doc,
        });
    }
    trivia(source, end..source.len(), &mut pieces)?;
    Some(pieces)
}

fn trivia(source: &str, span: Range<usize>, pieces: &mut Vec<Piece>) -> Option<()> {
    let mut pos = span.start;
    while pos < span.end {
        let rest = source.get(pos..span.end)?;
        let trimmed = rest.trim_start_matches(char::is_whitespace);
        pos += rest.len() - trimmed.len();
        if trimmed.is_empty() {
            break;
        }
        let line = trimmed.starts_with("//");
        let end = if line {
            let at = trimmed.find('\n').unwrap_or(trimmed.len());
            pos + trimmed[..at]
                .strip_suffix('\r')
                .unwrap_or(&trimmed[..at])
                .len()
        } else if trimmed.starts_with("/*") {
            pos + block_comment_end(trimmed)?
        } else {
            return None;
        };
        pieces.push(Piece {
            from: pos,
            to: end,
            punct: None,
            comment: true,
            line_comment: line,
        });
        pos = end;
    }
    Some(())
}

fn block_comment_end(text: &str) -> Option<usize> {
    let mut at = 2;
    let mut depth = 1usize;
    while at < text.len() {
        let rest = &text[at..];
        if rest.starts_with("/*") {
            depth += 1;
            at += 2;
        } else if rest.starts_with("*/") {
            at += 2;
            depth -= 1;
            if depth == 0 {
                return Some(at);
            }
        } else {
            at += rest.chars().next()?.len_utf8();
        }
    }
    None
}

fn contains(range: &Range<usize>, from: usize, to: usize) -> bool {
    range.start < range.end && range.start <= from && to <= range.end
}

/// Consume completed protected ranges once. A zero-width gap inside an
/// opaque range is protected too; boundary gaps may still be formatted.
fn editable_gap(
    range: &Range<usize>,
    protected: &mut &[Range<usize>],
    from: usize,
    to: usize,
) -> bool {
    while let Some((head, rest)) = (*protected).split_first() {
        if head.end > from {
            break;
        }
        *protected = rest;
    }
    contains(range, from, to)
        && !protected
            .first()
            .is_some_and(|span| span.start < to && from < span.end)
}

fn render(
    source: &str,
    pieces: &[Piece],
    indent: &str,
    range: Range<usize>,
    mut protected: &[Range<usize>],
) -> Option<String> {
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::new();
    let mut stack = Vec::new();
    let mut previous = None;
    let mut end = 0;
    for &piece in pieces {
        if let Some(p) = piece.punct
            && is_closer(p)
            && stack.pop() != Some(p)
        {
            return None;
        }
        let gap = &source[end..piece.from];
        if editable_gap(&range, &mut protected, end, piece.from) {
            let style = gap_style(source, previous, piece, gap, &stack);
            write_gap(&mut out, style, gap, newline, indent, stack.len());
        } else {
            out.push_str(gap);
        }
        out.push_str(&source[piece.from..piece.to]);
        if let Some(close) = piece.punct.and_then(closer) {
            stack.push(close);
        }
        previous = Some(piece);
        end = piece.to;
    }
    if !stack.is_empty() {
        return None;
    }
    let rest = &source[end..];
    if editable_gap(&range, &mut protected, end, source.len()) {
        write_gap(&mut out, Gap::Existing, rest, newline, indent, 0);
    } else {
        out.push_str(rest);
    }
    Some(out)
}

enum Gap {
    Keep,
    Tight,
    Space,
    Line,
    Existing,
}

fn sensitive(a: Option<Punct>, b: Option<Punct>) -> bool {
    a == Some(Punct::Bang)
        || b == Some(Punct::Bang)
        || (a == Some(Punct::Gt) && matches!(b, Some(Punct::Gt | Punct::GtEq)))
}

fn gap_style(
    source: &str,
    previous: Option<Piece>,
    next: Piece,
    old: &str,
    stack: &[Punct],
) -> Gap {
    let Some(prev) = previous else {
        return Gap::Existing;
    };
    let (a, b) = (prev.punct, next.punct);
    if sensitive(a, b) {
        return Gap::Keep;
    }
    if old.contains('\n') {
        return Gap::Existing;
    }
    if prev.line_comment {
        return Gap::Line;
    }
    if next.comment || prev.comment {
        return Gap::Space;
    }
    if a == Some(Punct::LBrace) && b == Some(Punct::RBrace) {
        return Gap::Space;
    }
    if a == Some(Punct::LBrace) || b == Some(Punct::RBrace) {
        return Gap::Line;
    }
    if a == Some(Punct::Semi)
        && b != Some(Punct::RParen)
        && !matches!(stack.last(), Some(Punct::RParen | Punct::RBracket))
    {
        return Gap::Line;
    }
    if a == Some(Punct::RBrace) && b.is_none() {
        return if matches!(
            &source[next.from..next.to],
            "else" | "catch" | "finally" | "while"
        ) {
            Gap::Space
        } else {
            Gap::Line
        };
    }
    inline_gap(&source[prev.from..prev.to], a, b, old)
}

fn inline_gap(previous: &str, a: Option<Punct>, b: Option<Punct>, old: &str) -> Gap {
    use Punct::{Comma, Dot, LBrace, LBracket, LParen, RBracket, RParen, SafeDot, Semi};
    if matches!(b, Some(RParen | RBracket | Comma | Semi | Dot | SafeDot))
        || matches!(a, Some(LParen | LBracket | Dot | SafeDot))
    {
        return Gap::Tight;
    }
    if b == Some(LBrace) || matches!(a, Some(Comma | Semi)) || binary(a) || binary(b) {
        return Gap::Space;
    }
    if b == Some(LParen)
        && matches!(
            previous,
            "if" | "while" | "for" | "foreach" | "switch" | "catch" | "return" | "yield"
        )
    {
        return Gap::Space;
    }
    if old.is_empty() {
        Gap::Tight
    } else {
        Gap::Space
    }
}

fn binary(p: Option<Punct>) -> bool {
    use Punct::{
        AmpEq, AndAnd, CaretEq, Coalesce, Eq, EqEq, FatArrow, GtEq, LtEq, MinusEq, NotEq,
        NullAssign, OrOr, PercentEq, PipeEq, PlusEq, ShlEq, SlashEq, StarEq,
    };
    matches!(
        p,
        Some(
            Eq | EqEq
                | NotEq
                | LtEq
                | GtEq
                | AndAnd
                | OrOr
                | PlusEq
                | MinusEq
                | StarEq
                | SlashEq
                | PercentEq
                | AmpEq
                | PipeEq
                | CaretEq
                | ShlEq
                | NullAssign
                | Coalesce
                | FatArrow
        )
    )
}

fn write_gap(out: &mut String, style: Gap, old: &str, newline: &str, indent: &str, depth: usize) {
    match style {
        Gap::Keep => out.push_str(old),
        Gap::Tight => {}
        Gap::Space => out.push(' '),
        Gap::Line => {
            out.push_str(newline);
            for _ in 0..depth {
                out.push_str(indent);
            }
        }
        Gap::Existing => {
            for (at, _) in old.match_indices('\n') {
                out.push_str(if old[..at].ends_with('\r') {
                    "\r\n"
                } else {
                    "\n"
                });
            }
            for _ in 0..depth {
                out.push_str(indent);
            }
        }
    }
}

fn spelling<'a>(text: &'a str, token: &Token) -> Option<&'a str> {
    text.get(token.span.start as usize..token.span.end as usize)
}

fn unchanged_tokens(before: &str, a: &[Token], after: &str, b: &[Token]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| spelling(before, x) == spelling(after, y))
        && a.windows(2).zip(b.windows(2)).all(|(x, y)| {
            !sensitive(punct(&x[0]), punct(&x[1]))
                || (x[0].span.end == x[1].span.start) == (y[0].span.end == y[1].span.start)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatted_blocks_are_idempotent() {
        let text = "mod Demo {i32 X=0;void Tick(){if(X==0){X+=1;}else{X=2;}}}\n";
        let expected = concat!(
            "mod Demo {\n",
            "    i32 X = 0;\n",
            "    void Tick() {\n",
            "        if (X == 0) {\n",
            "            X += 1;\n",
            "        } else {\n",
            "            X = 2;\n",
            "        }\n",
            "    }\n",
            "}\n",
        );
        let formatted = format_source("probe.ys", text, 4, true, None).unwrap();
        assert_eq!(formatted, expected);
        assert_eq!(
            format_source("probe.ys", &formatted, 4, true, None).as_deref(),
            Some(expected)
        );
    }

    #[test]
    fn keeps_literals_comments_and_crlf() {
        let input = "class Probe{\r\n/// docs  \r\nstring Text=\"{{ x }}\"; // keep  \r\n/* nested /* keep */ untouched */\r\ni32 Value=1>>2;\r\n}\r\n";
        let output = format_source("probe.ys", input, 2, false, None).unwrap();
        for unchanged in [
            "/// docs  \r\n",
            "\"{{ x }}\"",
            "// keep  \r\n",
            "/* nested /* keep */ untouched */",
            "1>>2",
        ] {
            assert!(output.contains(unchanged), "{unchanged:?}");
        }
        assert!(output.contains("\r\n\tstring Text = "));
        assert_eq!(
            format_source("probe.ys", &output, 2, false, None).as_deref(),
            Some(output.as_str())
        );
    }

    #[test]
    fn range_and_expansion_safety() {
        let input = "mod Demo {\n i32 A=1;\n i32 B=2;\n}\n";
        let from = input.find("i32 B").unwrap();
        let to = input.find(";\n}").unwrap() + 1;
        assert_eq!(
            format_source("probe.ys", input, 4, true, Some(from..to)).as_deref(),
            Some("mod Demo {\n i32 A=1;\n i32 B = 2;\n}\n")
        );
        for unsupported in [
            "mod Demo {",
            "let x=\"unclosed;",
            "#if MC >= 1.21\n#endif",
            "let s=\"\"\"\n#if X\n#endif\n\"\"\";",
        ] {
            assert!(format_source("probe.ys", unsupported, 4, true, None).is_none());
        }
    }

    #[test]
    fn builtin_call_and_unused_macro_definition_are_opaque() {
        let macro_text = "macro Hold { ($x:expr)=> { $x }; }\nmod Demo {i32 X=0;}\n";
        let macro_expected = "macro Hold { ($x:expr)=> { $x }; }\nmod Demo {\n    i32 X = 0;\n}\n";
        let call_text = "void F(){let x=dbg!( 1 + 2 );i32 X=2;}\n";
        let call_expected = "void F() {\n    let x = dbg!( 1 + 2 );\n    i32 X = 2;\n}\n";
        for (input, expected) in [(macro_text, macro_expected), (call_text, call_expected)] {
            let output = format_source("probe.ys", input, 4, true, None).unwrap();
            assert_eq!(output, expected);
            assert_eq!(
                format_source("probe.ys", &output, 4, true, None).as_deref(),
                Some(expected)
            );
        }
    }

    #[test]
    fn local_shadowed_builtin_and_external_suffix_remain_exact() {
        for (input, opaque) in [
            (
                "void F(){i32 X=1;External!( 1,  2 );i32 Z=3;}\n",
                "External!( 1,  2 );i32 Z=3;}\n",
            ),
            (
                "macro dbg { ($x:expr)=> { $x }; }\nvoid F(){i32 X=1;dbg!( 1 );i32 Z=3;}\n",
                "dbg!( 1 );i32 Z=3;}\n",
            ),
            (
                "void F(){i32 X=1;dbg!( External!(  1 ) );i32 Z=3;}\n",
                "dbg!( External!(  1 ) );i32 Z=3;}\n",
            ),
        ] {
            let output = format_source("probe.ys", input, 4, true, None).unwrap();
            assert!(output.contains("void F() {\n    i32 X = 1;\n    "));
            assert!(output.ends_with(opaque));
            assert_eq!(
                format_source("probe.ys", &output, 4, true, None).as_deref(),
                Some(output.as_str())
            );
            let from = input.rfind("i32 Z").unwrap();
            assert_eq!(
                format_source("probe.ys", input, 4, true, Some(from..input.len())).as_deref(),
                Some(input)
            );
        }
    }

    #[test]
    fn attributed_suffix_including_removed_macro_is_exact() {
        for opaque in [
            "[Custom( 1 )] class X {i32 Y=2;}\n",
            "[Custom] macro M { ($x:expr)=> { $x }; } class X {i32 Y=2;}\n",
        ] {
            let input = format!("mod Demo {{i32 X=0;}}\n{opaque}");
            let expected = format!("mod Demo {{\n    i32 X = 0;\n}}\n{opaque}");
            let output = format_source("probe.ys", &input, 4, true, None).unwrap();
            assert_eq!(output, expected);
            assert_eq!(
                format_source("probe.ys", &output, 4, true, None).as_deref(),
                Some(expected.as_str())
            );
        }
    }
}
