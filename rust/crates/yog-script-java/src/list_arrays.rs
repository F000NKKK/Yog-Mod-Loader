//! Materialize a checked bundled List<T>.ToArray directly into its closed
//! Java array type. The runtime guards virtual overrides and custom views.

use super::Gen;
use yog_script_analyze::{
    CollectionKind, Type,
    ast::{Arg, Expr, ExprKind},
};
use yog_script_ids::system::LIST;

impl Gen<'_> {
    pub(crate) fn list_array_copy(
        &mut self,
        call: &Expr,
        callee: &Expr,
        args: &[Arg],
    ) -> Option<String> {
        let ExprKind::Member {
            expr: source,
            name,
            safe: false,
        } = &callee.kind
        else {
            return None;
        };
        let used = self.types.method(call)?;
        if name.text != "ToArray"
            || used.name != "ToArray"
            || used.owner.as_deref() != Some(LIST)
            || used.owner_arity != 1
            || used.extension
            || used.generics != 0
            || !args.is_empty()
            || !used.params.is_empty()
            || !used.taken.is_empty()
            || !matches!(&used.ret, Type::Array(item, 1) if matches!(item.as_ref(), Type::Param(_)))
            || self.index.place(LIST, 1) != "dev.yog.script.collections.generic.List"
            || self.types.conversion(call).is_some()
            || self.types.recast(call).is_some()
        {
            return None;
        }
        let (kind, item) = self.types.collections().checked(self.types.of(source)?)?;
        let result = self.types.of(call)?;
        if kind != CollectionKind::List
            || !matches!(result, Type::Array(output, 1) if output.as_ref() == item)
            || !result.known()
            || crate::reified::names_parameter(result)
        {
            return None;
        }
        let java = self.java(result, false);
        let erased = crate::reified::erased(&java);
        let source = self.expr(source);
        let copy =
            format!("dev.yog.script.collections.generic.List.copyArray({source}, {erased}.class)");
        // A closed nested generic component has an erased JVM array class,
        // but the authored element type remains exact in generated source.
        Some(if erased == java {
            copy
        } else {
            format!("(({java}) {copy})")
        })
    }
}
