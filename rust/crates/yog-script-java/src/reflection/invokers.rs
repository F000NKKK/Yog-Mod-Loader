//! A method in its description: its name, what it is, its own type
//! parameters, what calls it (`(o, a) -> ((Box) o).Get((Integer) a[0])`, by
//! its Java name), its result and its parameters.

use yog_script_analyze::ast::{Decl, Method, Modifier};
use yog_script_ids::jvm::reflection::{METHOD, RETURNS, TAKES_TYPES};

use super::consts::{ARGS, DESCRIPTION, OBJECT};
use super::members::{Owner, around_cells, member_traits};
use crate::Gen;
use yog_script_ids::java::{NEW, NULL, RETURN};

impl Gen<'_> {
    /// Method `m` (declaration `d`) of `owner` described, when Reflection
    /// sees it: not an explicit implementation, not the bus's (`extern`).
    pub(super) fn method_described(&self, owner: &Owner, d: &Decl, m: &Method) -> Option<String> {
        if m.explicit.is_some() || d.has(Modifier::Extern) {
            return None;
        }
        let generics: Vec<String> = m
            .generics
            .iter()
            .filter(|g| !g.lifetime)
            .map(|g| g.name.text.clone())
            .collect();
        let names: Vec<String> = generics.iter().map(|g| self.code.str(g)).collect();
        let returns = match &m.ret {
            Some(t) => self.member_type(owner, t, &generics),
            None => self
                .value_of(&yog_script_analyze::Type::Void)
                .unwrap_or_default(),
        };
        let takes_types = if self.handed_count(owner, &generics) > 0 {
            format!(".{TAKES_TYPES}()")
        } else {
            String::new()
        };
        Some(format!(
            "{DESCRIPTION}.{METHOD}({}, {}, {NEW} String[] {{ {} }}, {}){takes_types}.{RETURNS}({returns}){};",
            self.code.str(&m.name.text),
            member_traits(d),
            names.join(", "),
            self.invoker(owner, d, (m, &generics)),
            self.takes(owner, &m.params, &generics)
        ))
    }

    /// How many type arguments a method of `owner` with `generics` is
    /// handed first: a compiled one's, each.
    fn handed_count(&self, owner: &Owner, generics: &[String]) -> usize {
        if self.index.is_intrinsic(owner.name) || owner.host.is_some() {
            0
        } else {
            generics.len()
        }
    }

    /// What calls `m`: `(o, a) -> …` giving its result, `null` for nothing.
    fn invoker(&self, owner: &Owner, d: &Decl, (m, generics): (&Method, &[String])) -> String {
        let owner_ref = (owner.name.to_string(), owner.arity);
        if self.index.is_reified(
            &owner_ref,
            &m.name.text,
            self.index.overload_of(&owner_ref, m),
        ) {
            return NULL.to_string();
        }
        let n = Self::ident(&self.index.java_name(
            &owner_ref,
            m,
            self.nested.then_some(self.types),
        ));
        let handed = self.handed_count(owner, generics);
        let args = self.args_cast(owner, (&m.params, handed), generics);
        let stat = d.has(Modifier::Static);
        let call = match &owner.host {
            Some((host, value)) if !stat => {
                let sep = if args.is_empty() { "" } else { ", " };
                format!("{host}.{n}(({value}) {OBJECT}{sep}{args})")
            }
            _ if stat => {
                // An own generic type's take its type arguments first: not
                // known to a reflective call.
                let class_args = if self.index.static_taking_types(&owner_ref, &m.name.text) {
                    vec![NULL; owner.arity]
                } else {
                    Vec::new()
                };
                let all: Vec<&str> = class_args
                    .into_iter()
                    .chain((!args.is_empty()).then_some(args.as_str()))
                    .collect();
                format!("{}.{n}({})", owner.raw, all.join(", "))
            }
            _ => format!("(({}) {OBJECT}).{n}({args})", owner.raw),
        };
        let gives = m.ret.is_some();
        let runtime =
            self.index.is_intrinsic(owner.name) && owner.name != yog_script_ids::system::MEMORY;
        match around_cells((&m.params, handed), &call, (gives, runtime)) {
            Some(block) => format!("({OBJECT}, {ARGS}) -> {block}"),
            None if gives => format!("({OBJECT}, {ARGS}) -> {call}"),
            None => format!("({OBJECT}, {ARGS}) -> {{ {call}; {RETURN} {NULL}; }}"),
        }
    }
}
