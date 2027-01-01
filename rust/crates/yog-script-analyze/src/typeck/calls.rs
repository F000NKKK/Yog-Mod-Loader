//! Calls: the overload the arguments fit chosen (a lambda typed by the
//! delegate it's handed as), its arguments checked against it, and which
//! method it was noted for the compiler (`Types::method`).

use super::Checker;
use super::context::Context;
use super::members::{Callee, Signature};
use super::model::Type;
use super::types::MethodUse;
use crate::ast::{Arg, Expr, ExprKind, Method, Param};
use crate::source::token::Span;
use yog_ids::script_problem;

impl Checker<'_, '_, '_> {
    /// A call: its arguments checked against the callee's parameters; its result.
    pub(super) fn call(&mut self, e: &Expr, callee: &Expr, args: &[Arg]) -> Type {
        if let Some(t) = self.message_call(e, callee, args) {
            return t;
        }
        let written_callee = callee.span;
        // `F<T>(…)`: the method's type parameters given, not inferred.
        let (callee, explicit) = match &callee.kind {
            ExprKind::TypeArgs { expr, args } => {
                (&**expr, args.iter().map(|t| self.type_of(t)).collect())
            }
            _ => (callee, Vec::new()),
        };
        let target = self.callee(callee);
        // A message template's holes aren't code until the method's known.
        let slots = self.template_slots(&target, callee, args);
        let written = args;
        // A lambda's own type, for choosing the overload only: it's typed
        // against the delegate the chosen one takes (`pick`).
        let mut given: Vec<Type> = args
            .iter()
            .enumerate()
            .map(|(i, a)| match a.value.kind {
                _ if slots.contains(&i) => Type::String,
                ExprKind::Lambda { .. } => self.quietly(|c| c.expr(&a.value)),
                _ => self.expr(&a.value),
            })
            .collect();
        let mut args: Vec<&Arg> = args.iter().collect();
        let target = self.instance_or_extension(target, callee, (&given, &args), &explicit);
        // `xs.Where(…)`, an extension method: the receiver its first argument.
        let receiver = match (&target, &callee.kind) {
            (Callee::Extension(_), ExprKind::Member { expr, .. }) => {
                let t = self.types.of(expr).cloned().unwrap_or(Type::Unknown);
                given.insert(0, t.clone());
                Some((
                    &**expr,
                    t,
                    Arg {
                        name: None,
                        pass: None,
                        value: (**expr).clone(),
                    },
                ))
            }
            _ => None,
        };
        if let Some((_, _, arg)) = &receiver {
            args.insert(0, arg);
        }
        let name_span = match &callee.kind {
            ExprKind::Ident(_) => Some(callee.span),
            ExprKind::Member { name, .. } => Some(name.span),
            _ => None,
        };
        self.capture_signature(written_callee, &target, (&given, &args), &explicit);
        let (t, used) =
            self.called_with(target, (&given, &args), &explicit, (callee.span, name_span));
        if let (Some((expr, got, _)), Some(used)) = (&receiver, &used) {
            // The receiver's own conversion, the copy handed to `pick` aside.
            if let Some(param) = used.taken.first() {
                self.note_conversion(expr, got, param);
            }
        }
        self.templates_chosen(used.as_ref(), written, &slots);
        if let Some(used) = used {
            self.crossing_call(&used, &args);
            self.call_meets(&used, callee.span);
            self.check_ownership_exchange(e, &used, written);
            self.record_interface_loans(&used, written);
            self.types.set_method(e, used);
        }
        // The selected member retains its declared return contract, but a
        // conditional access can also yield null. Void calls remain void.
        if matches!(callee.kind, ExprKind::Member { safe: true, .. }) && t != Type::Void {
            t.nullable()
        } else {
            t
        }
    }

    /// Keep a nominal readonly loan's complete resolved identity for
    /// ownership-boundary planning, not the spelling of an alias.
    fn record_interface_loans(&mut self, used: &MethodUse, written: &[Arg]) {
        if used.extension {
            return;
        }
        let Some(owner) = &used.owner else { return };
        let callee =
            self.qualified_slot_type(&Type::Own(owner.clone(), used.owner_arguments.clone()));
        for (arg, contract) in written.iter().zip(&used.taken) {
            if arg.pass != Some(crate::ast::Pass::In) {
                continue;
            }
            let (Some(binding), Some(actual @ Type::Own(..))) = (
                self.types.local_binding(&arg.value),
                self.types.of(&arg.value),
            ) else {
                continue;
            };
            if actual == contract || !matches!(contract, Type::Own(..)) {
                continue;
            }
            self.types.add_interface_loan(
                &arg.value,
                binding,
                self.qualified_slot_type(actual),
                self.qualified_slot_type(contract),
                callee.clone(),
            );
        }
    }

    /// Own `target` called with `args` (typed `given`): its result; the
    /// method chosen noted as a call's.
    pub(super) fn called_with_own(
        &mut self,
        target: Callee,
        (given, args): (&[Type], &[&Arg]),
        at: Span,
    ) -> Type {
        let (t, _) = self.called_with(target, (given, args), &[], (at, None));
        t
    }

    /// `target` called with `args` (typed `given`): its result, and the
    /// method chosen when it's the source's own (the library's too).
    pub(super) fn called(
        &mut self,
        target: Callee,
        given: &[Type],
        args: &[Arg],
        at: Span,
    ) -> (Type, Option<MethodUse>) {
        let args: Vec<&Arg> = args.iter().collect();
        self.called_with(target, (given, &args), &[], (at, None))
    }

    /// [`Self::called`] with type arguments given (`F<i32>(…)`): each
    /// method's own type parameters, in order, bound by them.
    fn called_with(
        &mut self,
        target: Callee,
        (given, args): (&[Type], &[&Arg]),
        explicit: &[Type],
        at: (Span, Option<Span>),
    ) -> (Type, Option<MethodUse>) {
        match target {
            Callee::Own(methods) => self.own_called(&methods, false, (given, args), explicit, at),
            Callee::Extension(methods) => {
                self.own_called(&methods, true, (given, args), explicit, at)
            }
            Callee::Typed(sigs) => (self.pick(&sigs, given, args, at.0).0, None),
            Callee::Unknown => (Type::Unknown, None),
        }
    }

    /// `on.name(args)`'s methods (C#'s): its type's when one of them takes
    /// the arguments, else the extension methods of the name.
    fn instance_or_extension(
        &mut self,
        target: Callee,
        callee: &Expr,
        (given, args): (&[Type], &[&Arg]),
        explicit: &[Type],
    ) -> Callee {
        let (Callee::Own(methods), ExprKind::Member { expr, name, .. }) = (&target, &callee.kind)
        else {
            return target;
        };
        if matches!(self.types.of(expr), Some(Type::Static(..)) | None) {
            return target;
        }
        let sigs: Vec<Signature> = methods
            .iter()
            .filter(|(method, _)| ordered_labels(&method.params, args))
            .map(|(m, context)| {
                self.in_context(context, |c| c.signature(m).for_labels(&m.params, args))
            })
            .map(|s| s.given(explicit))
            .collect();
        let fits = self.quietly(|c| c.fits_any(&sigs, given, args));
        if fits {
            return target;
        }
        match self.quietly(|c| c.extension_or_unknown(&Type::Unknown, name)) {
            Callee::Extension(ext) => Callee::Extension(ext),
            _ => target,
        }
    }

    /// One of own `methods` (extension methods: `extension`) called with
    /// `args`: its result, the one chosen.
    fn own_called(
        &mut self,
        methods: &[(Method, Context)],
        extension: bool,
        (given, args): (&[Type], &[&Arg]),
        explicit: &[Type],
        (at, name_span): (Span, Option<Span>),
    ) -> (Type, Option<MethodUse>) {
        // The resolver already identified an actual callable group. Its
        // name is a method even when no overload can be selected (e.g. a
        // generic static library call or an incomplete argument list).
        // Extension lookup can start from an unknown receiver, so that
        // case still requires proven applicability below.
        if !extension && let (Some(span), Some((method, _))) = (name_span, methods.first()) {
            self.types
                .mark(span, crate::SemanticKind::Method, &method.name.text);
        }
        let candidates: Vec<_> = methods
            .iter()
            .filter(|(method, _)| ordered_labels(&method.params, args))
            .collect();
        if candidates.is_empty() && args.iter().any(|arg| arg.name.is_some()) {
            self.report.error(
                script_problem::WRONG_ARGS,
                at,
                "named arguments must match their declared parameter positions",
            );
            return (Type::Unknown, None);
        }
        let sigs: Vec<Signature> = candidates
            .iter()
            .map(|(m, context)| {
                self.in_context(context, |c| c.signature(m).for_labels(&m.params, args))
            })
            .map(|s| s.given(explicit))
            .collect();
        // Preserve the existing overload policy inside one declaring
        // contract. Unrelated interface contracts must be disambiguated
        // by their argument types or an explicit interface view.
        let contracts = if !extension
            && candidates.iter().all(|(_, context)| {
                context
                    .owner
                    .as_ref()
                    .and_then(|owner| self.own.of_key(owner))
                    .is_some_and(|own| own.interface)
            }) {
            candidates
                .iter()
                .map(|(_, context)| {
                    candidates
                        .iter()
                        .position(|(_, other)| {
                            other.owner == context.owner && other.bound == context.bound
                        })
                        .expect("candidate exists")
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let before = self.report.out.len();
        let (t, chosen) = self.pick_ordered(&sigs, given, args, at, &contracts);
        let used = chosen.map(|c| {
            let (m, context) = candidates[c.index];
            if c.applicable
                && self.report.out.len() == before
                && name_span.is_some()
                && given.iter().all(Type::known)
            {
                if !extension && let Some(span) = name_span {
                    self.capture_implementation_call(m, context, span, given);
                }
                if let (Some(span), Some(origin)) = (name_span, context.method_origin) {
                    self.types
                        .mark_applicable_call_definition(span, &m.name, origin);
                } else if let Some(span) = name_span {
                    // A resolved bundled/runtime method has no editable
                    // source declaration in the project. Classify the
                    // call without inventing a navigation location.
                    self.types
                        .mark(span, crate::SemanticKind::Method, &m.name.text);
                }
                self.capture_parameter_hints(
                    &m.params,
                    args,
                    usize::from(extension),
                    c.rest_from,
                    at.end,
                );
                if let Some(origin) = context.method_origin {
                    self.mark_named_arguments(&m.params, args, origin);
                }
            }
            if let Some(origin) = context.method_origin
                && given.iter().all(Type::known)
                && let Some(span) = name_span
            {
                self.types.mark_call_definition(span, &m.name, origin);
            }
            MethodUse {
                extension,
                taken: c.params,
                taken_result: t.clone(),
                type_args: c.type_args,
                rest_from: c.rest_from,
                rest_item: c.rest_item,
                ..self.method_use(m, context)
            }
        });
        (t, used)
    }

    fn mark_named_arguments(
        &mut self,
        params: &[Param],
        args: &[&Arg],
        origin: crate::semantic::SymbolSource,
    ) {
        for (param, arg) in params.iter().zip(args) {
            if let Some(name) = &arg.name {
                self.types.mark_symbol_definition(
                    name.span,
                    &param.name,
                    origin,
                    crate::SemanticKind::Parameter,
                );
            }
        }
    }

    /// Method `m` (its declaration's `context`) as a call uses it: whose,
    /// which of its name, its signature as declared.
    pub(super) fn method_use(&mut self, m: &Method, context: &Context) -> MethodUse {
        let owner = context.owner.clone();
        let (params, ret) = match &owner {
            Some(key) => {
                let generics = self
                    .own
                    .of_key(key)
                    .map(|o| o.generics.clone())
                    .unwrap_or_default();
                self.as_declared(&key.name, &generics, |c| c.signature_types(m))
            }
            None => self.signature_types(m),
        };
        let overload = owner
            .as_ref()
            .and_then(|k| self.own.of_key(k))
            .and_then(|o| o.methods.get(&m.name.text))
            .and_then(|all| all.iter().position(|x| x == m))
            .unwrap_or_default();
        let owner_arguments = owner
            .as_ref()
            .and_then(|key| self.own.of_key(key))
            .map(|own| {
                own.generics
                    .iter()
                    .map(|name| {
                        context
                            .bound
                            .get(name)
                            .cloned()
                            .unwrap_or_else(|| Type::Param(name.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        MethodUse {
            owner_arguments,
            owner_arity: owner.as_ref().map_or(0, |k| k.arity),
            owner: owner.map(|k| k.name),
            name: m.name.text.clone(),
            overload,
            params,
            parameter_passes: m.params.iter().map(|p| p.pass).collect(),
            taken_result: ret.clone(),
            ret,
            taken: Vec::new(),
            type_args: Vec::new(),
            extension: false,
            library_linq_extension: context.library_linq_extension,
            generics: m.generics.iter().filter(|g| !g.lifetime).count(),
            rest_from: None,
            rest_item: None,
        }
    }

    /// An own method's signature: parameters, how many are required (the
    /// rest have defaults), result.
    pub(super) fn signature(&mut self, m: &Method) -> Signature {
        let bound = super::generics::params_of(&m.generics);
        // In the order written: `F<A, B>(…)` gives them so.
        let generics = m
            .generics
            .iter()
            .filter(|g| !g.lifetime)
            .map(|g| g.name.text.clone())
            .collect();
        self.with_types(bound, |c| Signature {
            params: m.params.iter().map(|p| c.type_of(&p.ty)).collect(),
            passes: m.params.iter().map(|p| p.pass).collect(),
            required: m
                .params
                .iter()
                .take_while(|p| p.default.is_none() && !p.params)
                .count(),
            ret: m.ret.as_ref().map_or(Type::Void, |t| c.type_of(t)),
            generics,
            bound: Default::default(),
            rest: m.params.last().is_some_and(|p| p.params),
        })
    }
}

/// No reordering, skipping, or duplicate parameter positions until lowering
/// can preserve written evaluation order for arbitrary named arguments.
pub(super) fn ordered_labels(params: &[Param], args: &[&Arg]) -> bool {
    args.iter().enumerate().all(|(index, arg)| {
        arg.name.as_ref().is_none_or(|name| {
            params
                .get(index)
                .is_some_and(|param| param.name.text == name.text)
        })
    })
}

impl Signature {
    /// A named variadic parameter takes its declared array, never an
    /// implicitly expanded single element.
    fn for_labels(mut self, params: &[Param], args: &[&Arg]) -> Self {
        if self.rest
            && params
                .len()
                .checked_sub(1)
                .and_then(|i| args.get(i))
                .is_some_and(|arg| arg.name.is_some())
        {
            self.rest = false;
        }
        self
    }

    /// The signature with its own type parameters bound by `explicit` (in
    /// order), none left to infer; as it is when none are given. One of
    /// another count of them takes nothing.
    pub(super) fn given(self, explicit: &[Type]) -> Signature {
        if explicit.is_empty() {
            return self;
        }
        if explicit.len() != self.generics.len() {
            return Signature {
                required: usize::MAX,
                ..self
            };
        }
        let bound: super::generics::Bound = self
            .generics
            .iter()
            .cloned()
            .zip(explicit.iter().cloned())
            .collect();
        Signature {
            params: self.params.iter().map(|p| p.substitute(&bound)).collect(),
            ret: self.ret.substitute(&bound),
            bound,
            ..self
        }
    }
}
