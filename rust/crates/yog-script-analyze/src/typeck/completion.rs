//! Typed completion only at the synthetic member of the editor's scratch AST.

use std::collections::BTreeMap;

use super::{Allowed, Checker, Editor, Type, check_with_editor};
use crate::ast::{Decl, DeclKind, File, Modifier, Name};
use crate::completion::{MemberProbe, PROBE_NAME};
use crate::{CompletionName, Env, SemanticKind, token::Span};

pub(crate) fn complete_members(
    file: &File,
    env: Env<'_>,
    report: &mut yog_analysis::Report<'_>,
    span: Span,
) -> Option<Vec<CompletionName>> {
    check_with_editor(
        file,
        Allowed {
            nanites: false,
            to_server: env.to_server,
            content: env.content.map(<[_]>::to_vec),
        },
        (None, env.others),
        report,
        Editor::Completion(MemberProbe { span, result: None }),
    )
    .1
}

/// Declaration metadata retained only for completion. In particular a
/// static overload does not make all overloads of that spelling static.
pub(super) struct DeclaredMember {
    name: String,
    kind: SemanticKind,
    static_member: bool,
    owner_only: bool,
}

impl DeclaredMember {
    pub(super) fn from_decl(decl: &Decl) -> Option<Self> {
        let (name, kind) = match &decl.kind {
            DeclKind::Method(m) if m.explicit.is_none() => (&m.name, SemanticKind::Method),
            DeclKind::Field(f) if decl.has(Modifier::Const) => (&f.name, SemanticKind::Constant),
            DeclKind::Field(f) => (&f.name, SemanticKind::Property),
            DeclKind::Property {
                name,
                explicit: None,
                ..
            }
            | DeclKind::Event { name, .. } => (name, SemanticKind::Property),
            _ => return None,
        };
        Some(Self {
            name: name.text.clone(),
            kind,
            static_member: decl.has(Modifier::Static) || decl.has(Modifier::Const),
            // Until protected receivers have a shared access check, don't
            // offer explicitly private/protected members outside their owner.
            owner_only: decl.has(Modifier::Private) || decl.has(Modifier::Protected),
        })
    }

    pub(super) fn record_property(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            kind: SemanticKind::Property,
            static_member: false,
            owner_only: false,
        }
    }
}

impl Checker<'_, '_, '_> {
    pub(super) fn capture_member_completion(&mut self, receiver: &Type, name: &Name) -> bool {
        if name.text != PROBE_NAME
            || !self
                .member_probe
                .as_ref()
                .is_some_and(|probe| name.span == probe.span)
        {
            return false;
        }
        let receiver = receiver.non_null();
        let surface = &*super::surface::SURFACE;
        let choices = match receiver {
            Type::Yog(name) => surface.complete_group(name, |methods| {
                self.to_server || !super::surface::requires_to_server(methods)
            }),
            Type::Namespace(name) if super::names::yog_ns() == [name.as_str()] => {
                Some(surface.complete_root())
            }
            other => self.declared_members(other),
        };
        if let Some(probe) = &mut self.member_probe {
            probe.result = choices;
        }
        true
    }

    fn declared_members(&self, receiver: &Type) -> Option<Vec<CompletionName>> {
        let (on, statics) = match receiver {
            Type::Static(name, args) => (self.statics_type(name, args), true),
            Type::Own(..) => (receiver.clone(), false),
            Type::Void | Type::Dynamic | Type::Null | Type::Unknown => return None,
            other => (self.hosted(other)?, false),
        };
        let Type::Own(name, args) = on else {
            return None;
        };
        let mut choices = BTreeMap::new();
        for (key, _) in self.member_lineage(&name, &args) {
            let Some(decl) = self.own.of_key(&key) else {
                continue;
            };
            let inside_owner = matches!(&self.this, Some(Type::Own(owner, _) | Type::Static(owner, _)) if owner == &key.name);
            if statics {
                for case in &decl.cases {
                    choices.entry(case).or_insert(SemanticKind::EnumVariant);
                }
            }
            for member in decl.completion.iter().flatten() {
                if member.static_member == statics && (!member.owner_only || inside_owner) {
                    choices.entry(&member.name).or_insert(member.kind);
                }
            }
        }
        Some(
            choices
                .into_iter()
                .map(|(spelling, kind)| CompletionName {
                    spelling: spelling.clone(),
                    kind,
                })
                .collect(),
        )
    }
}
