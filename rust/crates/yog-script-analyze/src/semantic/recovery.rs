//! Width-preserving editor recovery for a receiver followed by an unfinished dot.

use crate::{
    lexer,
    source::token::{Punct, Tok},
};

/// Keep receiver tokens intact, without moving any byte position or reporting
/// diagnostics from the repaired scratch source.
pub(super) fn without_dangling_members(path: &str, source: &str) -> Option<String> {
    let mut report = yog_analysis::Report::new(path, source);
    let tokens = lexer::lex(source, &mut report);
    let mut scratch: Option<Vec<u8>> = None;
    for [left, dot, right] in tokens.as_slice().array_windows::<3>() {
        if !matches!(
            left.tok,
            Tok::Ident(_)
                | Tok::Keyword(_)
                | Tok::Punct(Punct::RParen | Punct::RBracket | Punct::Bang)
        ) || !matches!(dot.tok, Tok::Punct(Punct::Dot | Punct::SafeDot))
        {
            continue;
        }
        let ends_statement = match right.tok {
            Tok::Eof | Tok::Punct(Punct::RBrace) => true,
            Tok::Punct(Punct::Semi | Punct::RParen | Punct::RBracket | Punct::Comma) => false,
            _ => continue,
        };
        let text = scratch.get_or_insert_with(|| source.as_bytes().to_vec());
        let Some(slot) = text.get_mut(dot.span.start as usize..dot.span.end as usize) else {
            continue;
        };
        slot.fill(b' ');
        if ends_statement && let Some(first) = slot.first_mut() {
            *first = b';';
        }
    }
    String::from_utf8(scratch?).ok()
}
