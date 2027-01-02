//! Members and calls: a member of the source's own types (their
//! components' too) or of a game class (by C#'s names); a call matched to
//! the method's parameters.

use yog_ids::script_problem;

use super::Checker;
use super::context::Context;
use super::game::{self, Found};
use super::model::Type;
use super::own::TypeKey;
use crate::ast::{Expr, ExprKind, Method, Pass};
use crate::source::token::Span;

/// What a call's callee stands for.
pub(super) enum Callee {
    /// The source's own methods, each with the type parameters its type
    /// binds (`Box<i32>`'s `T` is `i32`; an inherited one's, by the
    /// arguments its base is given: `Dictionary<K, V>`'s `ICollection`'s
    /// `T` is `KeyValuePair<K, V>`).
    Own(Vec<(Method, Context)>),
    /// Extension methods of the receiver (`xs.Where(…)`): it's their first argument.
    Extension(Vec<(Method, Context)>),
    /// Methods typed already: a game class's, Yog's.
    Typed(Vec<Signature>),
    Unknown,
}

/// What a call is matched against.
pub(super) struct Signature {
    pub params: Vec<Type>,
    /// How each parameter takes its argument (`in`, `ref`, …): only the
    /// source's own methods say.
    pub passes: Vec<Option<Pass>>,
    pub required: usize,
    pub ret: Type,
    /// A generic method's type parameters, inferred from a call.
    pub generics: Vec<String>,
    /// Those of them given before (`F<i32>(…)`).
    pub bound: super::generics::Bound,
    /// Its last parameter is `params T[] rest`: the arguments past the
    /// others go in it, or an array of them does (C#'s).
    pub rest: bool,
}

impl Checker<'_, '_, '_> {
    /// `on.name` (`on?.name` when `safe`): its type; what's missing reported.
    pub(super) fn member(&mut self, on: &Type, name: &str, safe: bool, at: Span) -> Type {
        if is_side_call(name) {
            return Type::Unknown;
        }
        if let Some(t) = self.nullable_member(on, name) {
            return t;
        }
        if on.is_nullable() && !safe {
            self.report.error(
                script_problem::NULLABLE,
                at,
                format!("this may be `null`: `?.{name}` reads `{name}` only when it isn't"),
            );
        }
        let t = match on.non_null() {
            Type::Tuple(types, names) => match Self::tuple_item(types, names, name) {
                Some(t) => t,
                None => {
                    self.unknown_member(on.non_null(), name, at);
                    Type::Unknown
                }
            },
            Type::Static(of, args) => {
                let t = self.statics_type(of, args);
                if let Type::Own(_, arguments) = &t
                    && self.own.get(of, arguments.len()).is_some_and(|parent| {
                        parent.declaration_count == 1
                            && parent.nested_public.iter().any(|nested| nested == name)
                    })
                    && let Some(nested) = self.own.get(name, 0)
                    && nested.declaration_count == 1
                {
                    let kind = if nested.is_enum {
                        crate::SemanticKind::Enum
                    } else {
                        crate::SemanticKind::Type
                    };
                    self.types.mark(at, kind, name);
                    if let Some((declaration, origin)) = self.own.declaration(name, 0) {
                        self.types
                            .mark_symbol_definition(at, declaration, origin, kind);
                    }
                    return Type::Static(name.to_owned(), Vec::new());
                }
                let found = self.own_member_at(&t, name, Some(at));
                let case = self
                    .own
                    .named(of)
                    .is_some_and(|(_, o)| o.cases.iter().any(|c| c == name));
                if !found.known() && !case && !self.own_has_method(&t, name) {
                    self.unknown_member(on.non_null(), name, at);
                }
                if case {
                    self.types.mark(at, crate::SemanticKind::EnumVariant, name);
                    if let Type::Own(_, args) = &t
                        && self.own.named(of).is_some_and(|(key, own)| {
                            key.arity == args.len() && !own.values.contains_key(name)
                        })
                    {
                        self.mark_case_definition(&t, name, at);
                    }
                } else if found.known() {
                    self.types.mark(at, crate::SemanticKind::Property, name);
                } else if self.own_has_method(&t, name) {
                    self.types.mark(at, crate::SemanticKind::Method, name);
                }
                self.static_field_read(of, name, &found, at);
                found
            }
            Type::Own(..) => {
                let t = self.own_member_at(on.non_null(), name, Some(at));
                if t.known() {
                    self.types.mark(at, crate::SemanticKind::Property, name);
                } else if self.own_has_method(on.non_null(), name) {
                    self.types.mark(at, crate::SemanticKind::Method, name);
                } else {
                    self.unknown_member(on.non_null(), name, at);
                }
                t
            }
            Type::Game(class) => match self.extension_value(class, name) {
                Some(t) => t,
                None => self.game_value(class, name, at),
            },
            // A type reached through its namespace (`System.Logging.LogLevel`):
            // its statics, as its name alone reaches them.
            Type::Namespace(ns) => match self.in_namespace(&super::names::split(ns), name, at) {
                Type::Own(t, args) => Type::Static(t, args),
                other => other,
            },
            Type::Param(p) => match self.param_member(p, name) {
                Some((bound, _)) => self.own_member_at(&bound, name, Some(at)),
                None if self.param_methods(p, name).is_some() => {
                    self.types.mark(at, crate::SemanticKind::Method, name);
                    Type::Unknown
                }
                None => self.object_member(on.non_null(), name, at),
            },
            Type::Yog(type_name) => match self.extension_value(type_name, name) {
                Some(t) => t,
                None => self.yog_value(type_name, name, at),
            },
            other => match self.hosted(other) {
                Some(host) => {
                    let t = self.own_member(&host, name);
                    if !t.known() {
                        if self.own_has_method(&host, name) {
                            self.types.mark(at, crate::SemanticKind::Method, name);
                        } else {
                            self.unknown_member(other, name, at);
                        }
                    }
                    t
                }
                None => Type::Unknown,
            },
        };
        if safe { t.nullable() } else { t }
    }

    pub(super) fn mark_case_definition(&mut self, owner: &Type, name: &str, at: Span) {
        let Type::Own(owner, args) = owner else {
            return;
        };
        if let Some((_, origin)) = self.own.declaration(owner, args.len())
            && let Some(own) = self.own.get(owner, args.len())
            && let Some(target) = own
                .case_definitions
                .as_ref()
                .and_then(|cases| cases.get(name))
        {
            self.types
                .mark_symbol_definition(at, target, origin, crate::SemanticKind::EnumVariant);
        }
    }

    /// The type of member `name` of the source's own type `t` (or of a
    /// component it has, or the component itself).
    pub(super) fn own_member(&mut self, t: &Type, name: &str) -> Type {
        self.own_member_at(t, name, None)
    }

    pub(super) fn own_member_at(&mut self, t: &Type, name: &str, at: Option<Span>) -> Type {
        let (type_name, args) = match t {
            Type::Own(n, args) => (n, args),
            Type::Game(class) | Type::Yog(class) => {
                return self.extension_value(class, name).unwrap_or(Type::Unknown);
            }
            _ => return Type::Unknown,
        };
        for (key, args) in self.member_lineage(type_name, args) {
            let context = self.context_of(&key.name, &args);
            let found = self.in_context(&context, |c| c.own_member_of(&key, name));
            if found.known() {
                // Check the member selected by lineage, not merely its spelling.
                // Keep its type after reporting the error to avoid cascading
                // diagnostics and retain useful editor navigation.
                if let Some(at) = at
                    && self
                        .own
                        .of_key(&key)
                        .is_some_and(|own| own.private_fields.contains(name))
                    && !self
                        .access_owner
                        .as_ref()
                        .is_some_and(|owner| self.own.same_private_scope(owner, &key))
                {
                    self.report.error(
                        script_problem::UNKNOWN_MEMBER,
                        at,
                        format!("field `{name}` is private to its declaring type"),
                    );
                }
                if let Some(at) = at
                    && self.own.declaration(&key.name, key.arity).is_some()
                    && let Some(own) = self.own.of_key(&key)
                    && let Some(Some((target, origin, kind))) = own.value_definitions.get(name)
                {
                    self.types
                        .mark_symbol_definition(at, target, *origin, *kind);
                }
                return found;
            }
        }
        Type::Unknown
    }

    /// Member `name` declared by own type `key` itself (or by a component
    /// it has); a case is a value of the enum.
    fn own_member_of(&mut self, key: &TypeKey, name: &str) -> Type {
        let Some(own) = self.own.of_key(key) else {
            return Type::Unknown;
        };
        if let Some(written) = own.values.get(name).cloned() {
            return self.type_of(&written);
        }
        // A case is a value of its enum, of the arguments it's reached with
        // (`Maybe<i32>.Nothing`); those not given are unknown, as Rust infers.
        if own.cases.iter().any(|c| c == name) {
            let args = own
                .generics
                .clone()
                .iter()
                .map(|g| match self.type_param(g) {
                    Some(Type::Param(_)) | None => Type::Unknown,
                    Some(t) => t,
                })
                .collect();
            return Type::Own(key.name.clone(), args);
        }
        let components = own.components.clone();
        if components.iter().any(|c| c == name) {
            return Type::own(name.to_string());
        }
        components
            .iter()
            .map(|c| self.own_member(&Type::own(c.clone()), name))
            .find(Type::known)
            .unwrap_or(Type::Unknown)
    }

    /// What `extend` adds to game class `class`: member `name`'s type, a
    /// component it has, or one of the component's members.
    fn extension_value(&mut self, class: &str, name: &str) -> Option<Type> {
        let ext = self.own.extended.get(crate::index::simple_name(class))?;
        if let Some(written) = ext.values.get(name).cloned() {
            return Some(self.type_of(&written));
        }
        let components = ext.components.clone();
        if components.iter().any(|c| c == name) {
            return Some(Type::own(name.to_string()));
        }
        components
            .iter()
            .map(|c| self.own_member(&Type::own(c.clone()), name))
            .find(Type::known)
    }

    pub(super) fn extension_methods(
        &self,
        class: &str,
        name: &str,
    ) -> Option<Vec<(Method, Context)>> {
        let ext = self.own.extended.get(crate::index::simple_name(class))?;
        match ext.methods.get(name) {
            Some(methods) => Some(self.member_candidates(ext, name, methods, self.here())),
            None => ext
                .components
                .iter()
                .find_map(|c| self.own_methods(&Type::own(c.clone()), name)),
        }
    }

    pub(super) fn own_has_method(&self, t: &Type, name: &str) -> bool {
        self.own_methods(t, name).is_some()
    }

    fn game_value(&mut self, class: &str, name: &str, at: Span) -> Type {
        let Some(lookup) = &self.lookup else {
            return Type::Unknown;
        };
        let Some(c) = lookup.class(class) else {
            return Type::Unknown;
        };
        match game::member(lookup, c, name, false) {
            Found::Value(t) => t,
            Found::Nothing => {
                // A public indexed method is recognizable even before the
                // user types its arguments. Keep lookup-only properties and
                // inaccessible members distinct, and do not invent a value.
                match game::member(lookup, c, name, true) {
                    Found::Methods(_) => self.types.mark(at, crate::SemanticKind::Method, name),
                    Found::Nothing => self.unknown_member(&Type::Game(class.to_string()), name, at),
                    _ => {}
                }
                Type::Unknown
            }
            _ => Type::Unknown,
        }
    }

    /// Member `name` of Yog's `type_name`: a struct's field (`Health` is
    /// `health`), an enum's case, a group's group (`Client.Control`); a
    /// method is reached by calling it.
    fn yog_value(&mut self, type_name: &str, name: &str, at: Span) -> Type {
        let surface = &*super::surface::SURFACE;
        if let Some(s) = surface.structs.get(type_name) {
            if let Some(f) = s
                .fields
                .iter()
                .find(|f| yog_codegen::pascal(f.name) == name)
            {
                return Type::of_shape(&(f.shape)());
            }
        } else if let Some(e) = surface.enums.get(type_name) {
            if e.variants
                .iter()
                .any(|v| yog_codegen::pascal(v.name) == name)
            {
                return Type::Yog(type_name.to_string());
            }
        } else {
            let sub = super::surface::subgroup(type_name, name);
            if surface.groups.contains_key(&sub) {
                return Type::Yog(sub);
            }
            // An event: a delegate taking its arguments (`Player.Join += e => …`).
            if let Some(args) = surface
                .groups
                .get(type_name)
                .and_then(|g| g.events.get(name))
            {
                return Type::Fn(vec![Type::Yog(args.clone())], Box::new(Type::Void));
            }
            if surface
                .groups
                .get(type_name)
                .is_some_and(|g| g.methods.contains_key(name))
            {
                self.types.mark(at, crate::SemanticKind::Method, name);
                return Type::Unknown;
            }
        }
        self.unknown_member(&Type::Yog(type_name.to_string()), name, at);
        Type::Unknown
    }

    pub(super) fn unknown_member(&mut self, on: &Type, name: &str, at: Span) {
        self.report.error(
            script_problem::UNKNOWN_MEMBER,
            at,
            format!("`{on}` has no member `{name}`"),
        );
    }

    /// Whether `e` is a delegate (its type looked at quietly: it's checked after).
    fn is_delegate_value(&mut self, e: &Expr) -> bool {
        let t = self.quietly(|c| c.expr(e));
        self.delegate_sig(&t).is_some()
    }

    /// What `callee` calls.
    pub(super) fn callee(&mut self, callee: &Expr) -> Callee {
        if let ExprKind::Ident(name) = &callee.kind
            && self.capture_unqualified_completion(name, callee.span)
        {
            return Callee::Unknown;
        }
        match &callee.kind {
            // A delegate called: `handler(x)`.
            ExprKind::Ident(name) if self.delegate(name).is_some() => {
                // The name's type kept: a compiler calls a delegate by it.
                let t = self.expr(callee);
                self.types.set(callee, t);
                self.delegate(name)
                    .map_or(Callee::Unknown, |sig| Callee::Typed(vec![sig]))
            }
            // `Charged?.Invoke(…)`: a delegate's own call (`MethodInfo`'s
            // `Invoke` is a method like any).
            ExprKind::Member { expr, name, .. }
                if name.text == yog_script_ids::clr::INVOKE && self.is_delegate_value(expr) =>
            {
                let t = self.expr(expr);
                match self.delegate_sig(&t) {
                    Some((params, ret)) => {
                        self.types
                            .mark(name.span, crate::SemanticKind::Method, &name.text);
                        Callee::Typed(vec![signature_of(&params, &ret)])
                    }
                    None => Callee::Unknown,
                }
            }
            ExprKind::Ident(name) if self.local(name).is_none() => {
                let methods = self.callable(name);
                if methods.is_empty() {
                    // `Ok(v)`, `Err(e)`: the prelude's cases, by their names.
                    match self.variant_ctor(yog_script_ids::system::RESULT, name) {
                        Callee::Unknown => self.static_import(name, callee.span),
                        made => made,
                    }
                } else {
                    if let Some(Type::Own(of, _)) = self.this.clone()
                        && self.own_methods(&Type::own(of.clone()), name).is_some()
                    {
                        self.called_on(None, &of, name, callee.span);
                        self.method_read(&of, name, callee.span);
                    }
                    Callee::Own(methods)
                }
            }
            ExprKind::Member { expr, name, .. } => self.method_of(expr, name),
            _ => {
                self.expr(callee);
                Callee::Unknown
            }
        }
    }

    /// The source's own methods `name` reachable unqualified here: `this`'s
    /// (its components' and extensions' too), else the file's.
    pub(super) fn callable(&self, name: &str) -> Vec<(Method, Context)> {
        let local: Vec<(Method, Context)> = self
            .local_fns
            .iter()
            .filter(|(_, m)| m.name.text == name)
            .map(|(_, m)| {
                let mut context = self.here();
                context.method_origin = Some(crate::semantic::SymbolSource::Current);
                (m.clone(), context)
            })
            .collect();
        if !local.is_empty() {
            return local;
        }
        let in_this = self.this.clone().and_then(|t| match &t {
            Type::Game(class) | Type::Yog(class) => self.extension_methods(class, name),
            _ => self.own_methods(&t, name),
        });
        in_this
            .or_else(|| {
                self.own.methods.get(name).map(|methods| {
                    methods
                        .iter()
                        .enumerate()
                        .map(|(index, method)| {
                            let mut context = self.here();
                            context.method_origin = self.own.file_method_origin(name, index);
                            (method.clone(), context)
                        })
                        .collect()
                })
            })
            .unwrap_or_default()
    }

    /// An own method's parameters' and result's types.
    pub(super) fn signature_types(&mut self, m: &Method) -> (Vec<Type>, Type) {
        let s = self.signature(m);
        (s.params, s.ret)
    }

    /// Methods `name` of own type `t` or the nearest type it inherits that
    /// declares them (or a component of it), each with its type's bound.
    pub(super) fn own_methods(&self, t: &Type, name: &str) -> Option<Vec<(Method, Context)>> {
        let Type::Own(type_name, args) = t else {
            return None;
        };
        let lineage = self.member_lineage(type_name, args);
        // An interface view may expose several unrelated declaring
        // contracts. Keep every visible closed slot; a derived declaration
        // hides an ancestor, but sibling order is never a resolution rule.
        if lineage
            .first()
            .is_some_and(|(key, _)| self.own.of_key(key).is_some_and(|own| own.interface))
        {
            let declaring: Vec<_> = lineage
                .iter()
                .filter(|(key, _)| {
                    self.own
                        .of_key(key)
                        .is_some_and(|own| own.methods.contains_key(name))
                })
                .collect();
            if !declaring.is_empty() {
                let mut visible = Vec::new();
                for candidate in &declaring {
                    if declaring.iter().any(|other| {
                        other != candidate
                            && self
                                .lineage_of(&other.0.name, &other.1)
                                .iter()
                                .skip(1)
                                .any(|base| base == *candidate)
                    }) {
                        continue;
                    }
                    let (key, args) = *candidate;
                    let own = self.own.of_key(key)?;
                    let methods = own.methods.get(name)?;
                    let context = self.context_of(&key.name, args);
                    visible.extend(self.member_candidates(own, name, methods, context));
                }
                return Some(visible);
            }
        }
        lineage.into_iter().find_map(|(key, args)| {
            let own = self.own.of_key(&key)?;
            match own.methods.get(name) {
                Some(methods) => {
                    let context = self.context_of(&key.name, &args);
                    Some(self.member_candidates(own, name, methods, context))
                }
                None => own
                    .components
                    .iter()
                    .find_map(|c| self.own_methods(&Type::own(c.clone()), name)),
            }
        })
    }

    /// A name whose value is a delegate (a local, a member, an event): its signature.
    fn delegate(&mut self, name: &str) -> Option<Signature> {
        let t = match self.local(name) {
            Some(t) => t.clone(),
            None => self.this.clone().map(|this| self.own_member(&this, name))?,
        };
        self.delegate_sig(&t)
            .map(|(params, ret)| signature_of(&params, &ret))
    }

    /// Method `name` a `using static` brings in (`using static Yog.Chat;`
    /// → `Broadcast(…)`).
    fn static_import(&mut self, name: &str, at: Span) -> Callee {
        let statics = self.directives.statics.clone();
        for path in statics {
            let names: Vec<crate::ast::Name> = path
                .iter()
                .map(|text| crate::ast::Name {
                    text: text.clone(),
                    span: at,
                })
                .collect();
            if let Type::Yog(group) = self.qualified(&names, at)
                && super::surface::SURFACE
                    .groups
                    .get(&group)
                    .is_some_and(|g| g.methods.contains_key(name))
            {
                return self.yog_methods(&group, name, at);
            }
        }
        // Nothing of that name: a method of the game's class a `.yns`
        // reaches through `this` can't be told apart without its classes.
        let game_this = matches!(self.this, Some(Type::Game(_)));
        if !(self.nanites || game_this) {
            self.report.error(
                script_problem::UNKNOWN_MEMBER,
                at,
                format!("no method `{name}` here (another file's are its own: a type's are reached through it)"),
            );
        }
        Callee::Unknown
    }

    /// Group `group`'s methods `name`: each one's parameters and answer.
    pub(super) fn yog_methods(&mut self, group: &str, name: &str, at: Span) -> Callee {
        let surface = &*super::surface::SURFACE;
        let Some(g) = surface.groups.get(group) else {
            return Callee::Unknown;
        };
        let Some(methods) = g.methods.get(name) else {
            self.unknown_member(&Type::Yog(group.to_string()), name, at);
            return Callee::Unknown;
        };
        self.types.mark(at, crate::SemanticKind::Method, name);
        if !self.to_server && super::surface::requires_to_server(methods) {
            self.report.error(
                script_problem::UNDECLARED,
                at,
                "this mod sends to the server without saying so: `[network]` `to_server = true` in yog.toml (it then needs Yog on the server too)",
            );
        }
        Callee::Typed(
            methods
                .iter()
                .map(|m| Signature {
                    params: m
                        .params
                        .iter()
                        .map(|p| Type::of_request_shape(&(p.shape)()))
                        .collect(),
                    passes: m
                        .params
                        .iter()
                        .map(|p| matches!((p.shape)(), yog_data::Shape::Bytes).then_some(Pass::In))
                        .collect(),
                    required: m.params.iter().take_while(|p| p.required).count(),
                    ret: Type::of_shape(&m.reply),
                    generics: Vec::new(),
                    bound: Default::default(),
                    rest: false,
                })
                .collect(),
        )
    }

    pub(super) fn game_methods(&mut self, class: &str, name: &str, at: Span) -> Callee {
        let Some(lookup) = &self.lookup else {
            return Callee::Unknown;
        };
        let Some(c) = lookup.class(class) else {
            return Callee::Unknown;
        };
        match game::member(lookup, c, name, true) {
            Found::Methods(sigs) => {
                self.types.mark(at, crate::SemanticKind::Method, name);
                Callee::Typed(
                    sigs.into_iter()
                        .map(|(params, ret)| Signature {
                            passes: vec![None; params.len()],
                            required: params.len(),
                            params,
                            ret,
                            generics: Vec::new(),
                            bound: Default::default(),
                            rest: false,
                        })
                        .collect(),
                )
            }
            Found::Nothing => {
                self.unknown_member(&Type::Game(class.to_string()), name, at);
                Callee::Unknown
            }
            _ => Callee::Unknown,
        }
    }
}

/// `x.Client` / `x.Server`: a call on the other side (`ys-grammar.md`
/// §3.6), which every object has.
pub(super) fn is_side_call(name: &str) -> bool {
    [&crate::words::client::WORD, &crate::words::server::WORD]
        .iter()
        .any(|w| yog_codegen::pascal(w.text) == name)
}

/// What a delegate's call is matched against: every parameter required.
fn signature_of(params: &[Type], ret: &Type) -> Signature {
    Signature {
        params: params.to_vec(),
        passes: vec![None; params.len()],
        required: params.len(),
        ret: ret.clone(),
        generics: Vec::new(),
        bound: Default::default(),
        rest: false,
    }
}

/// An own type's type arguments (none for any other type).
pub(super) fn own_args(t: &Type) -> &[Type] {
    match t {
        Type::Own(_, args) | Type::Static(_, args) => args,
        _ => &[],
    }
}

impl Checker<'_, '_, '_> {
    fn member_candidates(
        &self,
        owner: &super::own::OwnType,
        name: &str,
        methods: &[Method],
        context: Context,
    ) -> Vec<(Method, Context)> {
        methods
            .iter()
            .enumerate()
            .map(|(index, method)| {
                let mut context = context.clone();
                context.method_origin = owner.method_origin(name, index);
                (method.clone(), context)
            })
            .collect()
    }
}

impl Checker<'_, '_, '_> {
    /// A built-in type's members' declaration: its type in `System`
    /// (`string`'s `String`, `[Host]`), when the library declares one.
    pub(super) fn hosted(&self, t: &Type) -> Option<Type> {
        // An `ItemId`: a `ContentId<ItemId>`'s (`Yog`'s).
        if let Type::Content(_) = t {
            let of = yog_script_ids::system::CONTENT_ID.to_string();
            return Some(Type::Own(of, vec![t.clone()]));
        }
        // A tag's id: a `TagId<ItemId>`'s, its `ContentId`'s members.
        if let Type::Tag(kind) = t {
            let of = yog_script_ids::system::TAG_ID.to_string();
            return Some(Type::Own(of, vec![Type::Content(kind.clone())]));
        }
        let name = match t {
            Type::Array(..) => yog_script_ids::system::ARRAY,
            _ => super::builtin::system_name(t)?,
        };
        // A built-in type the library gives no members of its own has
        // `object`'s.
        [name, yog_script_ids::clr::OBJECT]
            .into_iter()
            .find(|n| {
                self.own
                    .namespaces
                    .get(*n)
                    .is_some_and(|ns| *ns == [yog_script_ids::system::ROOT])
            })
            .map(|n| Type::own(n.to_string()))
    }
}

impl Checker<'_, '_, '_> {
    /// `on.name(…)` that `on`'s type doesn't declare: the extension methods
    /// of the name in reach (C#'s: an instance method comes first), or a
    /// report (when `on`'s type is known).
    pub(super) fn extension_or_unknown(&mut self, on: &Type, name: &crate::ast::Name) -> Callee {
        let methods: Vec<(Method, Context)> = self
            .own
            .extension_methods
            .get(&name.text)
            .into_iter()
            .flatten()
            .filter(|candidate| self.own_in_reach(&candidate.key.name))
            .map(|candidate| {
                let mut context = self.context_of(&candidate.key.name, &[]);
                context.method_origin = candidate.origin;
                context.library_linq_extension =
                    candidate.library && context.ns == yog_script_ids::system::LINQ;
                (candidate.method.clone(), context)
            })
            .collect();
        if !methods.is_empty() {
            return Callee::Extension(methods);
        }
        if on.known() {
            self.unknown_member(on, &name.text, name.span);
        }
        Callee::Unknown
    }
}

impl Checker<'_, '_, '_> {
    /// Own type `of` named for its statics, with the arguments written (or
    /// its parameters, none written: `Comparer.Create` is `Comparer<T>`'s).
    pub(super) fn statics_type(&self, of: &str, args: &[Type]) -> Type {
        if !args.is_empty() {
            return Type::Own(of.to_string(), args.to_vec());
        }
        let params = self
            .own
            .named(of)
            .map(|(_, t)| t.generics.iter().map(|g| Type::Param(g.clone())).collect())
            .unwrap_or_default();
        Type::Own(of.to_string(), params)
    }
}
