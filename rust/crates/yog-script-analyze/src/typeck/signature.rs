//! Candidate signatures from the same resolver used to type-check calls.

use std::fmt::Write as _;

use super::calls::ordered_labels;
use super::members::{Callee, Signature};
use super::{Allowed, Checker, Editor, Type, check_with_editor};
use crate::ast::{Arg, ExprKind, File, Method, Param};
use crate::parser::{CallSite, CallTarget};
use crate::signature::{CallSignature, Probe, SignatureHelp};
use crate::{Env, token::Span};

pub(crate) fn signature_help(
    file: &File,
    env: Env<'_>,
    report: &mut yog_analysis::Report<'_>,
    site: CallSite,
) -> Option<SignatureHelp> {
    let mut probe = Probe { site, result: None };
    check_with_editor(
        file,
        Allowed {
            nanites: false,
            to_server: env.to_server,
            content: env.content.map(<[_]>::to_vec),
        },
        (None, env.others),
        report,
        Editor::Signature(&mut probe),
    );
    probe.result
}

impl Checker<'_, '_, '_> {
    /// Record parameter names from an applicable overload, never from a
    /// signature guessed by spelling or a synthetic extension receiver.
    pub(super) fn capture_parameter_hints(
        &mut self,
        params: &[Param],
        args: &[&Arg],
        receiver: usize,
        rest_from: Option<usize>,
        callee_end: u32,
    ) {
        let Some(hints) = &mut self.types.parameter_hints else {
            return;
        };
        for (index, arg) in args.iter().enumerate().skip(receiver) {
            if rest_from.is_some_and(|from| index > from) {
                continue;
            }
            let Some(param) = params.get(index) else {
                continue;
            };
            let span = arg.value.span;
            if arg.name.is_some()
                || arg.pass.is_some()
                || span.start <= callee_end
                || span.start >= span.end
            {
                continue;
            }
            if matches!(&arg.value.kind, ExprKind::Ident(name) if name == &param.name.text) {
                continue;
            }
            hints.push((span, param.name.text.clone()));
        }
    }

    pub(super) fn capture_signature(
        &mut self,
        callee: Span,
        target: &Callee,
        (given, args): (&[Type], &[&Arg]),
        explicit: &[Type],
    ) {
        let target_site = CallTarget::Method(callee);
        if self.signature_argument(target_site).is_none() {
            return;
        }
        let (methods, receiver) = match target {
            Callee::Own(methods) => (methods, 0),
            Callee::Extension(methods) => (methods, 1),
            _ => return,
        };
        let signatures: Vec<_> = methods
            .iter()
            .map(|(method, context)| {
                self.in_context(context, |checker| checker.signature(method))
                    .given(explicit)
            })
            .collect();
        let candidates = methods
            .iter()
            .zip(&signatures)
            .filter(|(_, sig)| sig.required != usize::MAX)
            .map(|((method, _), sig)| (method_label(method, sig), method.params.as_slice(), sig));
        self.save_signature_help(target_site, (given, args), receiver, candidates);
    }

    pub(super) fn signature_argument(&self, target: CallTarget) -> Option<usize> {
        self.signature_probe
            .as_ref()
            .map(|probe| probe.site)
            .filter(|site| site.target == target)
            .map(|site| site.argument)
    }

    pub(super) fn save_signature_help<'a>(
        &mut self,
        target: CallTarget,
        (given, args): (&[Type], &[&Arg]),
        receiver: usize,
        candidates: impl Iterator<Item = (String, &'a [Param], &'a Signature)>,
    ) {
        let Some(argument) = self.signature_argument(target) else {
            return;
        };
        let active = argument + receiver;
        let prefix = active.min(given.len());
        let name = args
            .get(active)
            .and_then(|arg| arg.name.as_ref())
            .map(|name| name.text.as_str());
        let mut preferred = None;
        let mut signatures = Vec::new();
        for (label, params, sig) in candidates {
            let focus = parameter_index(params, active, sig.rest, name)
                .and_then(|index| index.checked_sub(receiver));
            if preferred.is_none()
                && focus.is_some()
                && ordered_labels(params, &args[..prefix])
                && name.is_none_or(|name| params.get(active).is_some_and(|p| p.name.text == name))
                && self
                    .quietly(|checker| checker.fits_prefix(sig, &given[..prefix], &args[..prefix]))
            {
                preferred = Some(signatures.len());
            }
            signatures.push(display_signature(label, params, sig, receiver, focus));
        }
        if let Some(probe) = self.signature_probe.as_mut()
            && !signatures.is_empty()
        {
            probe.result = Some(SignatureHelp {
                signatures,
                active_signature: preferred.unwrap_or(0),
            });
        }
    }
}

fn method_label(method: &Method, sig: &Signature) -> String {
    let mut label = format!("{} {}", sig.ret, method.name.text);
    if !sig.generics.is_empty() {
        let _ = write!(label, "<{}>", sig.generics.join(", "));
    }
    label
}

fn parameter_index(
    params: &[Param],
    active: usize,
    rest: bool,
    name: Option<&str>,
) -> Option<usize> {
    if let Some(name) = name {
        params.iter().position(|param| param.name.text == name)
    } else if active < params.len() {
        Some(active)
    } else if rest {
        params.len().checked_sub(1)
    } else {
        None
    }
}

pub(super) fn display_signature(
    mut label: String,
    params: &[Param],
    sig: &Signature,
    receiver: usize,
    active_parameter: Option<usize>,
) -> CallSignature {
    label.push('(');
    let params = params.iter().zip(&sig.params).skip(receiver);
    let mut parameters = Vec::new();
    for (param, ty) in params {
        if !parameters.is_empty() {
            label.push_str(", ");
        }
        let start = label.len();
        if param.params {
            let _ = write!(label, "{} ", crate::words::params::WORD.text);
        }
        if let Some(pass) = param.pass {
            let _ = write!(label, "{} ", super::passing::word(pass).text);
        }
        if let Some(lifetime) = &param.lifetime {
            let _ = write!(label, "'{} ", lifetime.text);
        }
        let _ = write!(label, "{ty} {}", param.name.text);
        parameters.push(Span::new(start, label.len()));
    }
    label.push(')');
    CallSignature {
        label,
        parameters,
        active_parameter,
    }
}
