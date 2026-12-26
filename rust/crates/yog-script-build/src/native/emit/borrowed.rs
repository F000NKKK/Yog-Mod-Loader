//! Checked immutable row bindings. A row is borrowed from a readonly host
//! container, never copied, moved, rebound, or made into a new owned value.

use super::{Result, Scope, expression, ident, ty};
use yog_script_analyze::{
    CollectionKind, Type, Types,
    ast::{self, Expr, ExprKind, Name, TypeKind},
};

impl Scope<'_> {
    /// The checked binding, not its spelling, distinguishes a readonly row
    /// from a freshly constructed local of the same name.
    fn readonly_row_source(&self, value: &Expr, types: &Types) -> bool {
        if let ExprKind::Index {
            expr, safe: false, ..
        } = &value.kind
        {
            return self.readonly_index_root(expr, types);
        }
        false
    }

    fn readonly_index_root(&self, value: &Expr, types: &Types) -> bool {
        if let ExprKind::Index {
            expr, safe: false, ..
        } = &value.kind
        {
            return self.readonly_index_root(expr, types);
        }
        self.borrowed_parameter(value, types) && !self.mutable_borrowed_parameter(value, types)
    }

    fn indexed_item<'t>(&self, actual: &'t Type) -> Option<(Option<CollectionKind>, &'t Type)> {
        if let Type::Array(item, 1) = actual {
            return Some((None, item));
        }
        let (kind, item) = self.collections.checked(actual)?;
        matches!(kind, CollectionKind::List | CollectionKind::ReadOnlyList)
            .then_some((Some(kind), item))
    }

    fn exact_row_declaration(&self, declared: &ast::Type, actual: &Type) -> bool {
        if let Some((kind, actual_item)) = self.indexed_item(actual) {
            let written = match &declared.kind {
                TypeKind::Array { item, rank: 1 } => Some((None, item.as_ref())),
                _ => self
                    .collections
                    .written(declared)
                    .map(|(kind, item)| (Some(kind), item)),
            };
            return written.is_some_and(|(written_kind, item)| {
                written_kind == kind && self.exact_row_declaration(item, actual_item)
            });
        }
        self.decl_type(declared)
            .ok()
            .zip(self.checked_type(actual).ok())
            .is_some_and(|(declared, actual)| declared == actual)
    }

    pub(super) fn borrowed_row_local(
        &mut self,
        name: &Name,
        declared: Option<&ast::Type>,
        value: &Expr,
        mutable: bool,
        types: &Types,
    ) -> Result<Option<String>> {
        let actual = ty(types, value)?;
        if self.indexed_item(actual).is_none() || !self.readonly_row_source(value, types) {
            return Ok(None);
        }
        if mutable
            || types.conversion(value).is_some()
            || types.recast(value).is_some()
            || types.operator(value).is_some()
            || declared.is_some_and(|declared| !self.exact_row_declaration(declared, actual))
        {
            return Err(
                "native borrowed row local requires an immutable exact indexed binding".into(),
            );
        }
        // The root's parameter declaration was already validated as nested
        // indexed non-null storage with scalar or Copy-record leaves.
        let place = expression(value, types, self)?;
        self.borrowed_rows.insert(Types::binding_id(name));
        Ok(Some(format!(
            "let {} = &({place})[..];\n",
            ident("v", &name.text)?
        )))
    }
}
