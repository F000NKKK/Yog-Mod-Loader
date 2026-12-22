//! Authored folding spans, before macro expansion.

use crate::token::{Punct, Span, Tok};

/// The contents between matched source delimiters, excluding both ends.
/// Incomplete or mismatched groups have no invented closing location.
#[must_use]
pub fn folding_ranges(name: &str, source: &str) -> Vec<Span> {
    let mut report = yog_analysis::Report::new(name, source);
    let tokens = crate::lexer::lex(source, &mut report);
    let newlines: Vec<_> = source.match_indices('\n').map(|(at, _)| at).collect();
    let line_at = |at| newlines.partition_point(|newline| *newline < at as usize);
    let mut open = Vec::new();
    let mut spans = Vec::new();
    for token in tokens {
        let Tok::Punct(punct) = token.tok else {
            continue;
        };
        match punct {
            Punct::LBrace | Punct::LParen | Punct::LBracket => {
                open.push((punct, token.span.end));
            }
            Punct::RBrace | Punct::RParen | Punct::RBracket => {
                if let Some((kind, start)) = open.pop()
                    && closes(kind, punct)
                {
                    if line_at(start) < line_at(token.span.start) {
                        spans.push(Span {
                            start,
                            end: token.span.start,
                        });
                    }
                } else {
                    // Do not match later closers across a malformed group.
                    open.clear();
                }
            }
            _ => {}
        }
    }
    spans.sort_unstable_by_key(|span| (span.start, span.end));
    spans
}

fn closes(open: Punct, close: Punct) -> bool {
    matches!(
        (open, close),
        (Punct::LBrace, Punct::RBrace)
            | (Punct::LParen, Punct::RParen)
            | (Punct::LBracket, Punct::RBracket)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contents(source: &str) -> Vec<&str> {
        folding_ranges("probe.ys", source)
            .into_iter()
            .map(|span| &source[span.start as usize..span.end as usize])
            .collect()
    }

    #[test]
    fn folds_nested_authored_blocks_and_multiline_arguments() {
        let text = "class Probe {\n void F() {\n  Call(\n   1,\n   2);\n }\n}";
        let all = contents(text);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2], "\n   1,\n   2");
    }

    #[test]
    fn ignores_braces_in_comments_strings_and_interpolation() {
        let text = "class Probe {\n /* {\n } */\n string s = \"{{\n}}\";\n string t = \"{Call(\n1)}\";\n string r = \"\"\"{\n}\"\"\";\n // }\n}";
        assert_eq!(contents(text).len(), 1);
    }

    #[test]
    fn recovers_without_folding_unclosed_or_crossed_groups() {
        let text = "{\n (\n }\n ()\n {\n valid\n }\n {\n";
        assert_eq!(contents(text), vec!["\n valid\n "]);
    }

    #[test]
    fn preserves_unicode_and_crlf_coordinates() {
        let text = "α {\r\n β\r\n}";
        assert_eq!(contents(text), vec!["\r\n β\r\n"]);
    }
}
