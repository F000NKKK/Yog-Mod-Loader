//! Primitive signatures for checked, closed System.Threading.Atomic<i32> calls.

use crate::Gen;
use yog_script_analyze::{Type, ast::Expr};

impl Gen<'_> {
    pub(crate) fn primitive_atomic_call(
        &self,
        call: &Expr,
        receiver: Option<&Type>,
        name: &str,
    ) -> Option<&'static str> {
        let Type::Own(owner, args) = receiver? else {
            return None;
        };
        let used = self.types.method(call)?;
        if args.as_slice() != [Type::I32]
            || self.index.place(owner, 1) != "dev.yog.script.threading.Atomic"
            || used.owner.as_ref() != Some(owner)
            || used.owner_arity != 1
            || used.name != name
            || used.extension
            || used.generics != 0
        {
            return None;
        }
        let expected = if name == "Store" {
            Type::Void
        } else {
            Type::I32
        };
        if self.types.of(call)? != &expected {
            return None;
        }
        Some(match name {
            "Load" => "$loadInt",
            "Store" => "$storeInt",
            "Exchange" => "$exchangeInt",
            "CompareExchange" => "$compareExchangeInt",
            "Add" => "$addInt",
            "Increment" => "$incrementInt",
            "Decrement" => "$decrementInt",
            _ => return None,
        })
    }
}
