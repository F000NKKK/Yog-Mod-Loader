//! `break`.

use crate::ast::Stmt;
use crate::parser::{PResult, Parser};
use crate::words::{Role, Word};

pub static WORD: Word = Word {
    text: "break",
    doc: "Leaves the loop it's in.",
    reserved: true,
    roles: &[Role::ControlFlow, Role::Stmt { parse }],
};

fn parse(p: &mut Parser) -> PResult<Stmt> {
    let at = p.bump().span;
    p.end()?;
    Ok(Stmt::Break(at))
}
