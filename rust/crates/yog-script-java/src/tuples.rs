//! Tuples as Java's: a `(A, B)` is the library's `ValueTuple2<A, B>` (a
//! struct: copied where it's handed on), made with `new`, its items its
//! fields `Item1`, `Item2`… whatever names the code gave them; taken apart
//! (`let (a, b) = t;`) through a temporary.

use yog_script_analyze::Type;
use yog_script_analyze::ast::{Binding, Expr, Name};
use yog_script_ids::clr::TUPLE_ITEM;
use yog_script_ids::system::VALUE_TUPLE;

use super::Gen;
use yog_script_ids::java::{FINAL, NEW, VAR};

impl Gen<'_> {
    /// Where a tuple of `count` items is in Java.
    pub(crate) fn tuple_place(&self, count: usize) -> String {
        self.index.place(VALUE_TUPLE, count)
    }

    /// `(a, b)`.
    pub(crate) fn tuple(&mut self, items: &[Expr]) -> String {
        let items: Vec<String> = items.iter().map(|i| self.handed_expr(i)).collect();
        format!(
            "{NEW} {}<>({})",
            self.tuple_place(items.len()),
            items.join(", ")
        )
    }

    /// Item `name` of a tuple whose items are named `names`: its field.
    pub(crate) fn tuple_field(names: &[Option<String>], name: &str) -> String {
        match names.iter().position(|n| n.as_deref() == Some(name)) {
            Some(i) => format!("{TUPLE_ITEM}{}", i + 1),
            None => name.to_string(),
        }
    }

    /// `let (a, b) = v;` (`fin`: `final ` or nothing).
    pub(crate) fn taken_apart(&mut self, names: &[Name], v: &Expr, fin: &str) {
        let of = self.types.of(v).cloned();
        let (whole, t) = (self.handed_expr(v), self.temp());
        self.code.line(format!("{FINAL} {VAR} {t} = {whole};"));
        for (i, n) in names.iter().enumerate() {
            if Binding::is_discard(n) {
                continue;
            }
            let name = Self::ident(&n.text);
            let Some(part) = self.part_of(of.as_ref(), &t, i) else {
                return self.not_yet("this taken apart", n.span);
            };
            self.code.line(format!("{fin}{VAR} {name} = {part};"));
        }
    }

    /// Part `i` of `whole` (of type `t`) taken apart: a record's
    /// constructor's parameter (C#'s `Deconstruct`), else a tuple's item.
    pub(crate) fn part_of(&self, t: Option<&Type>, whole: &str, i: usize) -> Option<String> {
        match t.map(Type::non_null) {
            Some(Type::Own(record, args)) => self
                .index
                .record_params(&(record.clone(), args.len()))
                .get(i)
                .map(|p| format!("{whole}.{}()", Self::ident(p))),
            _ => Some(format!("{whole}.{TUPLE_ITEM}{}", i + 1)),
        }
    }

    /// Whether `t` is a tuple: a struct, copied where it's handed on.
    pub(crate) fn is_tuple(t: Option<&Type>) -> bool {
        matches!(t, Some(Type::Tuple(..)))
    }
}
