//! Format authored tokens without rewriting source spellings or macro inputs.

use std::ops::Range;

use crate::token::{Punct, Tok, Token};

#[derive(Clone, Copy)]
struct Piece {
    from: usize,
    to: usize,
    punct: Option<Punct>,
    comment: bool,
    line_comment: bool,
}

/// Formats complete whitespace gaps inside the selected UTF-8 byte range.
/// Declines directives and sources with potentially text-sensitive expansion.
#[must_use]
pub fn format_source(
    name: &str,
    source: &str,
    tab_size: usize,
    insert_spaces: bool,
    range: Option<Range<usize>>,
) -> Option<String> {
    let range = range.unwrap_or(0..source.len());
    source.get(range.clone())?;
    if !(1..=32).contains(&tab_size) {
        return None;
    }
    let tokens = checked_lex(name, source)?;
    let pieces = source_pieces(source, &tokens)?;
    let indent = if insert_spaces {
        " ".repeat(tab_size)
    } else {
        "\t".to_owned()
    };
    let formatted = render(source, &pieces, &indent, range)?;
    let after = checked_lex(name, &formatted)?;
    unchanged_tokens(source, &tokens, &formatted, &after).then_some(formatted)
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
    // Attributes and macro expansion can observe authored source text.
    // Until the project supplies a precise expansion catalog, refuse to
    // rewrite those files rather than change the generated code.
    if tokens.iter().any(
        |token| matches!(&token.tok, Tok::Keyword(word) if **word == crate::words::r#macro::WORD),
    ) || tokens.windows(2).any(|pair| {
        matches!(pair[0].tok, Tok::Punct(Punct::LBracket)) && matches!(pair[1].tok, Tok::Ident(_))
    }) || tokens.windows(3).any(|part| {
        matches!(part[0].tok, Tok::Ident(_))
            && matches!(part[1].tok, Tok::Punct(Punct::Bang))
            && punct(&part[2]).and_then(closer).is_some()
            && part[0].span.end == part[1].span.start
            && part[1].span.end == part[2].span.start
    }) {
        return None;
    }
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

fn render(source: &str, pieces: &[Piece], indent: &str, range: Range<usize>) -> Option<String> {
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
        if contains(&range, end, piece.from) {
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
    if contains(&range, end, source.len()) {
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
            "[Custom] class X {}",
            "void F() { External!(1); }",
        ] {
            assert!(format_source("probe.ys", unsupported, 4, true, None).is_none());
        }
    }
}
