//! The checker identifies declaration nodes. Only colliding lexical names
//! receive a JVM-only spelling; the authored name and reflection stay intact.

use crate::Gen;
use std::borrow::Cow;
use yog_script_analyze::{
    Types,
    ast::{Expr, Name},
};

impl Gen<'_> {
    pub(crate) fn local_key(&self, n: &Name) -> String {
        self.types
            .local_alias(Types::binding_id(n))
            .map_or_else(|| n.text.clone(), alias)
    }
    pub(crate) fn local_name(&self, n: &Name) -> String {
        Self::ident(&self.local_key(n))
    }
    pub(crate) fn read_key<'e>(&self, e: &Expr, name: &'e str) -> Cow<'e, str> {
        self.types
            .local_binding(e)
            .and_then(|binding| self.types.local_alias(binding))
            .map_or(Cow::Borrowed(name), |n| Cow::Owned(alias(n)))
    }
}
fn alias(n: usize) -> String {
    format!("$ysLocal{n}")
}
