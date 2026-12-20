//! Candidate signatures from the same resolver used to type-check calls.

use std::fmt::Write as _;

use super::members::{Callee, Signature};
use super::{Allowed, Checker, Editor, Type, check_with_editor};
use crate::ast::{Arg, File, Method};
use crate::parser::CallSite;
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
    pub(super) fn capture_signature(
        &mut self,
        callee: Span,
        target: &Callee,
        (given, args): (&[Type], &[&Arg]),
        explicit: &[Type],
    ) {
        let Some(site) = self
            .signature_probe
            .as_ref()
            .map(|probe| probe.site)
            .filter(|site| site.callee == callee)
        else {
            return;
        };
        let (methods, receiver) = match target {
            Callee::Own(methods) => (methods, 0),
            Callee::Extension(methods) => (methods, 1),
            _ => return,
        };
        let active = site.argument + receiver;
        let prefix = active.min(given.len());
        let mut preferred = None;
        let mut signatures = Vec::new();
        for (method, context) in methods {
            let sig = self
                .in_context(context, |checker| checker.signature(method))
                .given(explicit);
            if sig.required == usize::MAX {
                continue;
            }
            let candidate = display_signature(method, &sig, receiver, active, args);
            if preferred.is_none()
                && candidate.active_parameter.is_some()
                && args[..prefix].iter().all(|arg| arg.name.is_none())
                && self
                    .quietly(|checker| checker.fits_prefix(sig, &given[..prefix], &args[..prefix]))
            {
                preferred = Some(signatures.len());
            }
            signatures.push(candidate);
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

fn display_signature(
    method: &Method,
    sig: &Signature,
    receiver: usize,
    active: usize,
    args: &[&Arg],
) -> CallSignature {
    let mut label = format!("{} {}", sig.ret, method.name.text);
    if !sig.generics.is_empty() {
        let _ = write!(label, "<{}>", sig.generics.join(", "));
    }
    label.push('(');
    let params = method.params.iter().zip(&sig.params).skip(receiver);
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
    let index = if let Some(name) = args.get(active).and_then(|arg| arg.name.as_ref()) {
        method
            .params
            .iter()
            .position(|param| param.name.text == name.text)
    } else if active < method.params.len() {
        Some(active)
    } else if sig.rest {
        method.params.len().checked_sub(1)
    } else {
        None
    };
    CallSignature {
        label,
        parameters,
        active_parameter: index.and_then(|index| index.checked_sub(receiver)),
    }
}
