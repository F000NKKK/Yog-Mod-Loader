//! Each method's name in Java. Mostly its own; but Java tells methods apart
//! by their parameters once generics are erased, and its interfaces can't
//! hide a member as C#'s do — so a method Java couldn't tell from one it
//! inherits (`ISet<T>`'s `new bool Add(T)` over `ICollection<T>`'s
//! `void Add(T)`, `IDictionary<K, V>`'s `Remove(K)` over
//! `ICollection<KeyValuePair<K, V>>`'s `Remove(T)`) is named after its type
//! too (`ISet$Add`). What implements or overrides a method takes that
//! method's name, an explicit implementation too.

use std::collections::HashMap;

use yog_script_analyze::ast::{Decl, DeclKind, Method, Type, TypeHeader, TypeKind};
use yog_script_ids::jvm::{MEMBER_SEP, OBJECT};
use yog_script_ids::system::REIFIED;

use yog_script_analyze::{Types, builtin_type, system_type};

use crate::index::Index;
use crate::types::primitive;

/// A type as its members' names need it: its type parameters, its bases
/// as written, its methods.
pub(crate) struct Shape {
    generics: Vec<String>,
    bases: Vec<Type>,
    methods: Vec<Method>,
    /// Which of its methods are `[Reified]`: handed their type parameters.
    reified: Vec<bool>,
}

/// Each type parameter of a type and what it is where it's seen from.
type Bound = HashMap<String, String>;

/// A type by its name and its arity (`ValueTuple<T1, T2>` is
/// `("ValueTuple", 2)`): those of one name and other arities are others.
pub(crate) type TypeRef = (String, usize);

/// Type `header { body }`'s shape.
pub(crate) fn shape_of(header: &TypeHeader, body: &[Decl]) -> Shape {
    Shape {
        generics: header
            .generics
            .iter()
            .filter(|g| !g.lifetime)
            .map(|g| g.name.text.clone())
            .collect(),
        bases: header.bases.clone(),
        methods: methods(body).map(|(_, m)| m.clone()).collect(),
        reified: methods(body)
            .map(|(d, _)| crate::library::marked(d, REIFIED))
            .collect(),
    }
}

/// A body's methods, each with its declaration.
fn methods(body: &[Decl]) -> impl Iterator<Item = (&Decl, &Method)> {
    body.iter().filter_map(|d| match &d.kind {
        DeclKind::Method(m) => Some((d, m)),
        _ => None,
    })
}

impl Shape {
    /// Its `overload`-th method named `name` (explicit implementations aside).
    pub(crate) fn method_named(&self, name: &str, overload: usize) -> Option<&Method> {
        self.methods
            .iter()
            .filter(|m| m.explicit.is_none() && m.name.text == name)
            .nth(overload)
    }
}

impl Index {
    /// Whether `owner`'s method `name`, the `overload`-th of its name, is
    /// `[Reified]`: handed its type parameters first.
    pub(crate) fn is_reified(&self, owner: &TypeRef, name: &str, overload: usize) -> bool {
        let Some(shape) = self.shape(owner) else {
            return false;
        };
        shape
            .methods
            .iter()
            .zip(&shape.reified)
            .filter(|(m, _)| m.explicit.is_none() && m.name.text == name)
            .nth(overload)
            .is_some_and(|(_, reified)| *reified)
    }

    /// Which of its name `m` is among `owner`'s methods (explicit
    /// implementations aside), as a call names it.
    pub(crate) fn overload_of(&self, owner: &TypeRef, m: &Method) -> usize {
        self.methods_named(owner, &m.name.text)
            .position(|x| x == m)
            .unwrap_or_default()
    }

    /// The Java name of `owner`'s method `name`, the `overload`-th of its
    /// name (explicit implementations aside), as a call chose it.
    pub(crate) fn java_name_of(
        &self,
        owner: &TypeRef,
        name: &str,
        overload: usize,
        checked: Option<&Types>,
    ) -> Option<String> {
        let m = self
            .shape(owner)?
            .methods
            .iter()
            .filter(|m| m.explicit.is_none() && m.name.text == name)
            .nth(overload)?;
        Some(self.java_name(owner, m, checked))
    }

    /// The Java name of method `m` of type `owner`.
    pub(crate) fn java_name(&self, owner: &TypeRef, m: &Method, checked: Option<&Types>) -> String {
        if let Some(name) = checked.and_then(|types| self.checked_slot_name(owner, m, types)) {
            return name;
        }
        if let Some(interface) = &m.explicit {
            let (name, bound) = written_bound(self, interface, &Bound::new());
            return self
                .implemented(&name, bound, m, checked)
                .unwrap_or_else(|| m.name.text.clone());
        }
        let ancestry = self.ancestry(owner, Bound::new());
        if let Some(name) = ancestry
            .iter()
            .skip(1)
            .find_map(|(base, bound)| self.same_in(base, bound, m, checked))
        {
            return name;
        }
        let own_erased = self.erased(owner, m);
        let clashes = ancestry.iter().skip(1).any(|(base, _)| {
            self.methods_named(base, &m.name.text)
                .any(|b| self.erased(base, b) == own_erased)
        });
        if clashes {
            return format!("{}{MEMBER_SEP}{}", owner.0, m.name.text);
        }
        // Overloads of its own type Java can't tell apart (`Sum` of `i32`s,
        // of `f64`s): the first keeps the name, the rest are numbered.
        let earlier = self
            .methods_named(owner, &m.name.text)
            .take_while(|b| *b != m)
            .filter(|b| self.erased(owner, b) == own_erased)
            .count();
        if earlier == 0 {
            m.name.text.clone()
        } else {
            format!("{}{MEMBER_SEP}{earlier}", m.name.text)
        }
    }

    /// The JVM spelling for a checked authored slot uses the declaring
    /// interface's template: all implementations and calls agree before
    /// erasure. Closed specialization identity remains in the checked plan.
    /// Bundled System methods preserve the existing runtime ABI.
    fn checked_slot_name(
        &self,
        owner: &TypeRef,
        method: &Method,
        checked: &Types,
    ) -> Option<String> {
        use std::fmt::Write;
        let (_, declaration) = self.checked_slot(owner, method, checked)?;
        // Encode the whole checked template; unlike a short name/ordinal,
        // this cannot collide with another interface or a reordered overload.
        let canonical = format!(
            "{:?}::{}<{}>({:?},{:?}):{:?}",
            declaration.declaring_interface,
            declaration.method,
            declaration.generics,
            declaration.parameters,
            declaration.passes,
            declaration.result
        );
        let mut name = String::from("$ys$interface$");
        for byte in canonical.bytes() {
            write!(&mut name, "{byte:02x}").ok()?;
        }
        Some(name)
    }

    /// The exact bound slot and its open declaring signature. The latter
    /// determines JVM generic ABI boxing, independently of the concrete body.
    pub(crate) fn checked_slot<'t>(
        &self,
        owner: &TypeRef,
        method: &Method,
        checked: &'t Types,
    ) -> Option<(
        &'t yog_script_analyze::InterfaceMethodSlot,
        &'t yog_script_analyze::InterfaceMethodSlot,
    )> {
        let ordinal = self
            .shape(owner)?
            .methods
            .iter()
            .position(|m| m == method)?;
        let slot = checked.interface_method(&owner.0, owner.1, ordinal)?;
        if slot.library {
            return None;
        }
        let yog_script_analyze::Type::Own(qualified, args) = &slot.declaring_interface else {
            return None;
        };
        let simple = qualified.rsplit('.').next()?;
        let declaration = checked.interface_method(simple, args.len(), slot.declaration_index)?;
        Some((slot, declaration))
    }

    pub(crate) fn checked_slot_of<'t>(
        &self,
        owner: &TypeRef,
        name: &str,
        overload: usize,
        checked: &'t Types,
    ) -> Option<(
        &'t yog_script_analyze::InterfaceMethodSlot,
        &'t yog_script_analyze::InterfaceMethodSlot,
    )> {
        let method = self.shape(owner)?.method_named(name, overload)?;
        self.checked_slot(owner, method, checked)
    }

    /// The Java name of the method `m` implements among `name`'s (seen
    /// with `bound`) and what it inherits.
    fn implemented(
        &self,
        name: &TypeRef,
        bound: Bound,
        m: &Method,
        checked: Option<&Types>,
    ) -> Option<String> {
        self.ancestry(name, bound)
            .iter()
            .find_map(|(base, bound)| self.same_in(base, bound, m, checked))
    }

    /// The Java name of `base`'s method of `m`'s signature (`base`'s types
    /// seen with `bound`), when it has one.
    fn same_in(
        &self,
        base: &TypeRef,
        bound: &Bound,
        m: &Method,
        checked: Option<&Types>,
    ) -> Option<String> {
        let same = |b: &Method| {
            b.params.len() == m.params.len()
                && b.params
                    .iter()
                    .zip(&m.params)
                    .all(|(x, y)| render(&x.ty, bound) == render(&y.ty, &Bound::new()))
                && b.ret.as_ref().map(|t| render(t, bound))
                    == m.ret.as_ref().map(|t| render(t, &Bound::new()))
        };
        let found = self.methods_named(base, &m.name.text).find(|b| same(b))?;
        // An authored interface with a checked declaration may only be
        // selected through the binding plan, never the first matching base.
        if m.explicit.is_none()
            && self.kind(base) == Some(crate::index::Kind::Interface)
            && checked.is_some_and(|types| self.checked_slot_name(base, found, types).is_some())
        {
            return None;
        }
        Some(self.java_name(base, found, checked))
    }

    /// `name`'s own methods named `method` (explicit implementations aside).
    fn methods_named<'i>(
        &'i self,
        name: &TypeRef,
        method: &'i str,
    ) -> impl Iterator<Item = &'i Method> {
        self.shape(name)
            .into_iter()
            .flat_map(|s| &s.methods)
            .filter(move |m| m.explicit.is_none() && m.name.text == method)
    }

    /// `m`'s parameters (of type `owner`) as Java erases them.
    fn erased(&self, owner: &TypeRef, m: &Method) -> Vec<String> {
        let mut params: Vec<&str> = self
            .shape(owner)
            .map(|s| s.generics.iter().map(String::as_str).collect())
            .unwrap_or_default();
        params.extend(m.generics.iter().map(|g| g.name.text.as_str()));
        m.params.iter().map(|p| erase(&p.ty, &params)).collect()
    }

    /// `name` (its parameters seen as `bound` says) and every type it
    /// inherits, nearest first, each with its parameters seen from `name`.
    fn ancestry(&self, name: &TypeRef, bound: Bound) -> Vec<(TypeRef, Bound)> {
        let mut out = vec![(name.clone(), bound)];
        let mut i = 0;
        while let Some((current, bound)) = out.get(i).cloned() {
            for b in self
                .shape(&current)
                .map(|s| s.bases.as_slice())
                .unwrap_or_default()
            {
                let (base, seen) = written_bound(self, b, &bound);
                if !out.iter().any(|(o, _)| *o == base) {
                    out.push((base, seen));
                }
            }
            i += 1;
        }
        out
    }
}

/// Base `t` as written where `bound` holds: its name, its parameters bound
/// to its arguments.
fn written_bound(index: &Index, t: &Type, bound: &Bound) -> (TypeRef, Bound) {
    let TypeKind::Path { path, args } = &t.kind else {
        return ((String::new(), 0), Bound::new());
    };
    let name = (
        path.last().map(|n| n.text.clone()).unwrap_or_default(),
        args.len(),
    );
    let generics = index
        .shape(&name)
        .map(|s| s.generics.clone())
        .unwrap_or_default();
    let seen = generics
        .into_iter()
        .zip(args.iter().map(|a| render(a, bound)))
        .collect();
    (name, seen)
}

/// `t` written out, its type parameters as `bound` sees them.
fn render(t: &Type, bound: &Bound) -> String {
    match &t.kind {
        TypeKind::Path { path, args } => {
            // `System.Collections.Generic.IEnumerator`: the library's, by its name.
            let name = match path.as_slice() {
                [first, .., last] if first.text == yog_script_ids::system::ROOT => {
                    last.text.clone()
                }
                _ => path
                    .iter()
                    .map(|n| n.text.as_str())
                    .collect::<Vec<_>>()
                    .join("."),
            };
            if args.is_empty() {
                return bound.get(&name).cloned().unwrap_or(name);
            }
            let args: Vec<String> = args.iter().map(|a| render(a, bound)).collect();
            format!("{name}<{}>", args.join(","))
        }
        TypeKind::Nullable(inner) => format!("{}?", render(inner, bound)),
        TypeKind::Array { item, rank } => format!("{}[{}]", render(item, bound), rank),
        TypeKind::Borrow { ty, .. } => render(ty, bound),
        TypeKind::Tuple(items) => {
            let items: Vec<String> = items.iter().map(|(t, _)| render(t, bound)).collect();
            format!("({})", items.join(","))
        }
        TypeKind::Both(all) => all.first().map(|t| render(t, bound)).unwrap_or_default(),
        TypeKind::Lifetime(n) => n.text.clone(),
    }
}

/// `t` as Java erases it: a type parameter (of `params`) its bound,
/// `Object`; a generic type without its arguments.
fn erase(t: &Type, params: &[&str]) -> String {
    match &t.kind {
        // A generic type by its name and arity: Java's classes differ by
        // it (`Func<T, bool>` is `Func2`, `Func<T, i32, bool>` `Func3`).
        TypeKind::Path { path, args } => {
            let name = path.last().map(|n| n.text.as_str()).unwrap_or_default();
            // `object` is Java's `Object`, as a type parameter erases to.
            let builtin = if path.len() <= 1 || path[0].text == yog_script_ids::system::ROOT {
                builtin_type(name).or_else(|| system_type(name))
            } else {
                None
            };
            let object = builtin == Some(yog_script_analyze::Type::Object);
            if args.is_empty() && (params.contains(&name) || object) {
                OBJECT.to_string()
            } else if args.is_empty()
                && let Some(carrier) = builtin.as_ref().and_then(primitive)
            {
                // Signed and unsigned Yog values can have the same JVM
                // carrier (i64/u32/u64 are long). A Java overload must be
                // named from that carrier, not its source spelling.
                format!("primitive:{carrier}")
            } else {
                format!("{name}{}", args.len())
            }
        }
        // A number's `?` boxes it in Java; anything else is as it is.
        TypeKind::Nullable(inner) => {
            let erased = erase(inner, params);
            if let Some(carrier) = erased.strip_prefix("primitive:") {
                format!("boxed:{carrier}")
            } else {
                erased
            }
        }
        TypeKind::Array { item, rank } => format!("{}[{}]", erase(item, params), rank),
        TypeKind::Borrow { ty, .. } => erase(ty, params),
        _ => OBJECT.to_string(),
    }
}
