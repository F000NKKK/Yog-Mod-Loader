//! Blocks and statements: a word's statement (`if`, `foreach`, `return`, …),
//! a local declared type first, else an expression, maybe assigned to.

use super::{PResult, Parser};
use crate::ast::{BinOp, Binding, Block, Expr, Stmt};
use crate::source::token::{Punct, Span, Tok};
use crate::words::{ALL, Role};

/// Assignments and the operator each applies first (`=` none).
const ASSIGN: &[(Punct, Option<BinOp>)] = &[
    (Punct::Eq, None),
    (Punct::PlusEq, Some(BinOp::Add)),
    (Punct::MinusEq, Some(BinOp::Sub)),
    (Punct::StarEq, Some(BinOp::Mul)),
    (Punct::SlashEq, Some(BinOp::Div)),
    (Punct::PercentEq, Some(BinOp::Rem)),
    (Punct::NullAssign, Some(BinOp::Coalesce)),
    (Punct::AmpEq, Some(BinOp::BitAnd)),
    (Punct::PipeEq, Some(BinOp::BitOr)),
    (Punct::CaretEq, Some(BinOp::BitXor)),
    (Punct::ShlEq, Some(BinOp::Shl)),
];

impl Parser<'_, '_, '_> {
    /// `{ stmts }`.
    pub(crate) fn block(&mut self) -> PResult<Block> {
        let start = self.need(Punct::LBrace)?;
        let stmts = self.braces(|p| p.stmts(false))?;
        Ok(Block {
            stmts,
            span: start.to(self.prev()),
        })
    }

    /// `{ stmts }` whose last may be an expression without `;`: its value
    /// (a patch's argument, a wrapped call).
    pub(crate) fn value_block(&mut self) -> PResult<Block> {
        let start = self.need(Punct::LBrace)?;
        let stmts = self.braces(|p| p.stmts(true))?;
        Ok(Block {
            stmts,
            span: start.to(self.prev()),
        })
    }

    /// Statements up to and with the `}` closing them; in a lambda
    /// (`value`), the last may be an expression without `;`: its value.
    pub(crate) fn stmts(&mut self, value: bool) -> PResult<Vec<Stmt>> {
        let mut stmts = Vec::new();
        loop {
            let docs = self.statement_docs();
            if self.eat(Punct::RBrace) {
                return Ok(stmts);
            }
            if *self.tok() == Tok::Eof {
                return Err(self.expected("`}`"));
            }
            // `await using let x = e;`: to the block's end.
            if self.await_using_ahead() && !self.nth_is(2, Punct::LParen) {
                match self.await_using_rest(value) {
                    Ok(rest) => {
                        stmts.extend(rest);
                        return Ok(stmts);
                    }
                    Err(_) => {
                        self.recover();
                        continue;
                    }
                }
            }
            match self.stmt_in(value, docs) {
                Ok(s) => stmts.push(s),
                Err(_) => self.recover(),
            }
        }
    }

    /// One statement, with its `;`.
    pub(crate) fn stmt(&mut self) -> PResult<Stmt> {
        let docs = self.statement_docs();
        self.stmt_in(false, docs)
    }

    fn statement_docs(&mut self) -> Option<(Span, Vec<String>)> {
        let start = self.span();
        let mut lines = Vec::new();
        while let Tok::Doc(line) = self.tok() {
            lines.push(line.clone());
            self.bump();
        }
        (!lines.is_empty()).then_some((start, lines))
    }

    fn stmt_in(&mut self, value: bool, docs: Option<(Span, Vec<String>)>) -> PResult<Stmt> {
        // `;` alone: an empty statement, as C#'s (after a macro's own `;`).
        if self.at(Punct::Semi) {
            let span = self.bump().span;
            return Ok(Stmt::Block(Block {
                stmts: Vec::new(),
                span,
            }));
        }
        if self.at(Punct::LBrace) {
            return self.block().map(Stmt::Block);
        }
        // `name:`: a label.
        if let Tok::Ident(name) = self.tok()
            && self.nth_is(1, Punct::Colon)
        {
            let name = crate::ast::Name {
                text: name.clone(),
                span: self.span(),
            };
            self.bump();
            self.bump();
            return Ok(Stmt::Label(name));
        }
        if self.await_using_ahead() {
            return self.await_using_stmt();
        }
        if self.at_word(&crate::words::r#await::WORD)
            && self.nth_word(1, &crate::words::foreach::WORD)
        {
            return crate::words::foreach::awaited(self);
        }
        let word = ALL.iter().find_map(|w| {
            w.role(|r| match *r {
                Role::Stmt { parse } if self.at_word(w) => Some(parse),
                _ => None,
            })
        });
        if let Some(parse) = word {
            return parse(self);
        }
        if self.local_fn_ahead() {
            return self.local_function(docs);
        }
        if let Some(len) = self.typed_ahead()
            && matches!(self.nth(len + 1), Tok::Punct(Punct::Eq | Punct::Semi))
        {
            let s = self.typed_local()?;
            self.end()?;
            return Ok(s);
        }
        let expr = self.expr()?;
        if value && self.at(Punct::RBrace) {
            return Ok(Stmt::Value(expr));
        }
        let s = self.assign_or(expr)?;
        self.end()?;
        Ok(s)
    }

    fn local_function(&mut self, docs: Option<(Span, Vec<String>)>) -> PResult<Stmt> {
        let mut declaration = self.decl()?;
        if let Some((start, lines)) = docs {
            declaration.span = start.to(declaration.span);
            declaration.doc = lines;
        }
        Ok(Stmt::Function(Box::new(declaration)))
    }

    /// Whether a local function starts here: its modifiers (`static`,
    /// `async`), its result (`void`, a type), its name, then `(` or `<`.
    fn local_fn_ahead(&self) -> bool {
        let mut at = 0;
        while [&crate::words::r#static::WORD, &crate::words::r#async::WORD]
            .iter()
            .any(|w| self.nth_word(at, w))
        {
            at += 1;
        }
        let ret = if self.nth_word(at, &crate::words::void::WORD) {
            Some(1)
        } else {
            self.type_len(at)
        };
        let Some(len) = ret else {
            return false;
        };
        matches!(self.nth(at + len), Tok::Ident(_))
            && matches!(
                self.nth(at + len + 1),
                Tok::Punct(Punct::LParen | Punct::Lt)
            )
    }

    /// `T name (= value)?`, without the `;`.
    pub(crate) fn typed_local(&mut self) -> PResult<Stmt> {
        let ty = self.ty()?;
        let name = self.name("a name")?;
        let value = if self.eat(Punct::Eq) {
            Some(self.expr()?)
        } else {
            None
        };
        Ok(Stmt::Local {
            ty: Some(ty),
            binding: Binding::One(name),
            value,
            mutable: true,
        })
    }

    /// What follows `=>`: an expression, or an assignment (C#'s expression
    /// of one: `set => _x = value`) as a block of it.
    pub(crate) fn arrow_body(&mut self) -> PResult<Result<Expr, Block>> {
        let start = self.span();
        let expr = self.expr()?;
        Ok(match self.assign_or(expr)? {
            Stmt::Expr(e) => Ok(e),
            assign => Err(Block {
                stmts: vec![assign],
                span: start.to(self.prev()),
            }),
        })
    }

    /// An expression, or an assignment to it when one follows; no `;`.
    pub(crate) fn assign_or(&mut self, expr: Expr) -> PResult<Stmt> {
        // `>>=`: `>` and `>=` side by side.
        let op = if self.at(Punct::Gt) && self.joined(Punct::GtEq) {
            self.bump();
            Some(BinOp::Shr)
        } else {
            let assign = ASSIGN.iter().find(|(p, _)| self.at(*p));
            let Some(&(_, op)) = assign else {
                return Ok(Stmt::Expr(expr));
            };
            op
        };
        self.bump();
        let value = self.expr()?;
        Ok(Stmt::Assign {
            place: expr,
            op,
            value,
        })
    }

    /// A value after `return` / `skip`, unless the statement ends there.
    pub(crate) fn optional_value(&mut self) -> PResult<Option<Expr>> {
        if self.at(Punct::Semi) {
            Ok(None)
        } else {
            self.expr().map(Some)
        }
    }

    /// `(cond)`.
    pub(crate) fn paren_cond(&mut self) -> PResult<Expr> {
        self.need(Punct::LParen)?;
        let cond = self.braces(Self::expr)?;
        self.need(Punct::RParen)?;
        Ok(cond)
    }
}
