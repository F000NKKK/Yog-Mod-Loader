//! `new T(args)`: the arguments checked against `T`'s constructors, as a
//! call's against its overloads (a lambda typed by the delegate a
//! constructor takes: `new Lazy<i32>(() => 42)`).

use super::Checker;
use super::members::Signature;
use super::model::Type;
use crate::ast::{Arg, Expr, ExprKind, Param};
use crate::parser::CallTarget;

impl Checker<'_, '_, '_> {
    /// `new t(args)` (expression `e`): the constructor chosen noted.
    pub(super) fn constructed(&mut self, e: &Expr, t: &Type, args: &[Arg]) {
        let at = e.span;
        let (declared, sigs) = match t {
            Type::Own(name, targs) => self.constructors(name, targs),
            _ => (Vec::new(), Vec::new()),
        };
        let given: Vec<Type> = args
            .iter()
            .map(|a| match a.value.kind {
                ExprKind::Lambda { .. } if !sigs.is_empty() => self.quietly(|c| c.expr(&a.value)),
                _ => self.expr(&a.value),
            })
            .collect();
        if !sigs.is_empty() {
            let args: Vec<&Arg> = args.iter().collect();
            if let ExprKind::New { ty: Some(ty), .. } = &e.kind
                && self
                    .signature_argument(CallTarget::Constructor(ty.span))
                    .is_some()
            {
                let name = format!("{} {t}", crate::words::new::WORD.text);
                let candidates = declared
                    .iter()
                    .zip(&sigs)
                    .map(|(params, sig)| (name.clone(), params.as_slice(), sig));
                self.save_signature_help(
                    CallTarget::Constructor(ty.span),
                    (&given, &args),
                    0,
                    candidates,
                );
            }
            let before = self.report.out.len();
            if let (_, Some(chosen)) = self.pick(&sigs, &given, &args, at) {
                if chosen.applicable
                    && self.report.out.len() == before
                    && given.iter().all(Type::known)
                    && let ExprKind::New { ty: Some(ty), .. } = &e.kind
                {
                    self.capture_parameter_hints(
                        &declared[chosen.index],
                        &args,
                        0,
                        chosen.rest_from,
                        ty.span.end,
                    );
                }
                self.types.set_constructor(e, chosen.index);
                if let Type::Own(name, targs) = t {
                    let key = super::own::TypeKey::new(name, targs.len());
                    self.crossing_new(&key, chosen.index, &args);
                }
                if let Some(from) = chosen.rest_from {
                    let item = match sigs[chosen.index].params.last() {
                        Some(Type::Array(item, _)) => (**item).clone(),
                        _ => Type::Unknown,
                    };
                    self.types.set_constructor_rest(e, from, item);
                }
            }
        }
    }

    /// Own type `name<targs>`'s constructors: those its body writes, and
    /// its primary one (unless only those are, it taking nothing). None for
    /// a struct (one makes any `new S()`) or a type not known.
    fn constructors(&mut self, name: &str, targs: &[Type]) -> (Vec<Vec<Param>>, Vec<Signature>) {
        let Some(own) = self.own.get(name, targs.len()) else {
            return (Vec::new(), Vec::new());
        };
        if !own.heap {
            return (Vec::new(), Vec::new());
        }
        let mut all = own.ctors.clone();
        if all.is_empty() || !own.ctor.is_empty() {
            all.push(own.ctor.clone());
        }
        let context = self.context_of(name, targs);
        let signatures = all
            .iter()
            .map(|params| self.in_context(&context, |c| c.ctor_signature(params)))
            .collect();
        (all, signatures)
    }

    pub(super) fn ctor_signature(&mut self, params: &[Param]) -> Signature {
        Signature {
            params: params.iter().map(|p| self.type_of(&p.ty)).collect(),
            passes: params.iter().map(|p| p.pass).collect(),
            required: params
                .iter()
                .take_while(|p| p.default.is_none() && !p.params)
                .count(),
            ret: Type::Void,
            generics: Vec::new(),
            bound: Default::default(),
            rest: params.last().is_some_and(|p| p.params),
        }
    }
}
