//! `goto` (C#'s): a label is reached from its block and the blocks inside
//! it, never from outside (nor out of a lambda or a local function); its
//! name once along any enclosing block chain. `goto case`/`goto default` go in a `switch`.

use yog_ids::script_problem;

use super::{Def, DefKind, Resolver};
use crate::ast::{Goto, Stmt};
use crate::source::token::Span;

impl Resolver<'_, '_> {
    /// `f` run with the labels of `stmts` (a block's) in reach.
    pub(super) fn labeled(&mut self, stmts: &[Stmt], f: impl FnOnce(&mut Self)) {
        let mut here = std::collections::HashMap::new();
        for s in stmts {
            let Stmt::Label(n) = s else {
                continue;
            };
            let twice = here.contains_key(&n.text)
                || self.labels.iter().any(|scope| scope.contains_key(&n.text));
            if twice {
                self.report.error(
                    script_problem::GOTO,
                    n.span,
                    format!("a label `{}` is declared already around it", n.text),
                );
            }
            let id = self.symbols.defs.len();
            here.insert(n.text.clone(), id);
            self.symbols.defs.push(Def {
                name: n.text.clone(),
                span: n.span,
                kind: DefKind::Label,
            });
        }
        self.labels.push(here);
        f(self);
        self.labels.pop();
    }

    /// `f` (a method's or a lambda's body) with labels of its own only.
    pub(super) fn own_labels(&mut self, f: impl FnOnce(&mut Self)) {
        let outer = std::mem::take(&mut self.labels);
        f(self);
        self.labels = outer;
    }

    /// Only actual reachable labels may complete a named jump target.
    fn complete_label(&mut self, n: &crate::ast::Name) -> bool {
        use crate::completion::{CompletionName, PROBE_NAME};
        let Some(probe) = &mut self.completion else {
            return false;
        };
        if n.text != PROBE_NAME || n.span != probe.span {
            return false;
        }
        let mut names: Vec<_> = self
            .labels
            .iter()
            .flat_map(|scope| scope.keys())
            .filter(|name| name.starts_with(&probe.prefix))
            .map(|name| {
                let spelling = if probe.verbatim || crate::spelling::is_keyword(name) {
                    format!("@{name}")
                } else {
                    name.clone()
                };
                CompletionName::new(spelling, crate::SemanticKind::Label)
            })
            .collect();
        names.sort_unstable_by(|a, b| a.spelling.cmp(&b.spelling));
        names.dedup_by(|a, b| a.spelling == b.spelling);
        names.truncate(128);
        probe.result = Some(names);
        probe.labels_only = true;
        true
    }

    /// `goto to;` at `at`.
    pub(super) fn goto_stmt(&mut self, to: &Goto, at: Span) {
        match to {
            Goto::Label(n) => {
                if self.complete_label(n) {
                    return;
                }
                if let Some(&id) = self
                    .labels
                    .iter()
                    .rev()
                    .find_map(|scope| scope.get(&n.text))
                {
                    self.symbols.refs.push((n.span, id));
                } else {
                    self.report.error(
                        script_problem::GOTO,
                        n.span,
                        format!("no label `{}` in this block nor one around it", n.text),
                    );
                }
            }
            Goto::Case(_) | Goto::Default if self.cx.switches == 0 => {
                self.report.error(
                    script_problem::GOTO,
                    at,
                    "`goto case` and `goto default` go in a `switch`",
                );
            }
            Goto::Case(value) => self.expr(value),
            Goto::Default => {}
        }
    }
}
