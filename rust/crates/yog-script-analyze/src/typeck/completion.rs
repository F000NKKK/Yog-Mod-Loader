//! Typed completion only at the synthetic member of the editor's scratch AST.

use std::collections::BTreeMap;

use super::{Allowed, Checker, Editor, Type, check_with_editor};
use crate::ast::{Decl, DeclKind, File, Modifier, Name};
use crate::completion::{CompletionDeclaration, MemberProbe, PROBE_NAME, ProbeMode};
use crate::semantic::SymbolSource;
use crate::{CompletionName, Env, SemanticKind, token::Span};

pub(crate) fn complete_members(
    path: &str,
    file: &File,
    env: Env<'_>,
    report: &mut yog_analysis::Report<'_>,
    span: Span,
    mode: ProbeMode,
) -> Option<Vec<CompletionName>> {
    let nanites = crate::is_nanites(path);
    check_with_editor(
        file,
        Allowed {
            nanites,
            to_server: env.to_server,
            content: env.content.map(<[_]>::to_vec),
        },
        (env.game.filter(|_| nanites), env.others),
        report,
        Editor::Completion(MemberProbe {
            span,
            mode,
            static_context: false,
            result: None,
        }),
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
    documentation: Option<String>,
    declaration: Option<CompletionDeclaration>,
}

impl DeclaredMember {
    pub(super) fn from_decl(decl: &Decl, origin: Option<SymbolSource>) -> Option<Self> {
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
            documentation: crate::semantic::markdown(&decl.doc),
            declaration: match (&decl.kind, origin) {
                (DeclKind::Method(method), Some(origin)) => Some(CompletionDeclaration {
                    source: match origin {
                        SymbolSource::Current => None,
                        SymbolSource::Other(index) => Some(index),
                    },
                    header: method.signature,
                    name: method.name.span,
                }),
                _ => None,
            },
        })
    }

    pub(super) fn record_property(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            kind: SemanticKind::Property,
            static_member: false,
            owner_only: false,
            documentation: None,
            declaration: None,
        }
    }
}

impl Checker<'_, '_, '_> {
    pub(super) fn capture_attribute_completion(&mut self, path: &[Name]) -> bool {
        let Some(last) = path.last() else {
            return false;
        };
        if last.text != PROBE_NAME
            || !self
                .member_probe
                .as_ref()
                .is_some_and(|p| p.mode == ProbeMode::Member && p.span == last.span)
        {
            return false;
        }
        let namespace: Vec<_> = path[..path.len() - 1]
            .iter()
            .map(|n| n.text.clone())
            .collect();
        let candidates: Vec<_> = self
            .own
            .all()
            .filter(|(key, ty)| {
                key.arity == 0
                    && !ty.is_abstract
                    && self.own.is_a(&key.name, yog_script_ids::system::ATTRIBUTE)
            })
            .filter(|(key, _)| {
                if namespace.is_empty() {
                    self.own_in_reach(&key.name)
                } else {
                    self.own.namespaces.get(&key.name) == Some(&namespace)
                }
            })
            .map(|(key, ty)| (key.name.clone(), ty.documentation.clone(), ty.ctor.clone()))
            .collect();
        let mut choices = Vec::new();
        for (name, documentation, params) in candidates {
            let context = self.context_of(&name, &[]);
            let sig = self.in_context(&context, |c| c.ctor_signature(&params));
            let mut item = CompletionName::new(name.clone(), SemanticKind::Decorator);
            item.documentation = documentation;
            let display = super::signature::display_signature(name.clone(), &params, &sig, 0, None);
            item.label_suffix = Some(display.label[name.len()..].to_owned());
            item.detail = Some(display.label);
            choices.push(item);
        }
        self.member_probe.as_mut().unwrap().result = Some(choices);
        true
    }

    pub(super) fn capture_member_completion(&mut self, receiver: &Type, name: &Name) -> bool {
        if name.text != PROBE_NAME
            || !self
                .member_probe
                .as_ref()
                .is_some_and(|probe| probe.mode == ProbeMode::Member && name.span == probe.span)
        {
            return false;
        }
        let receiver = receiver.non_null();
        let surface = &*super::surface::SURFACE;
        let choices = match receiver {
            Type::Yog(name) => surface.complete_group(name, |methods| {
                self.to_server || !super::surface::requires_to_server(methods)
            }),
            Type::Namespace(name) => {
                Some(self.namespace_completion(&super::names::split(name), true))
            }
            Type::Game(name) => self.lookup.as_ref().and_then(|lookup| {
                lookup
                    .class(name)
                    .map(|class| super::game::complete_methods(lookup, class))
            }),
            other => self.declared_members(other),
        };
        if let Some(probe) = &mut self.member_probe {
            probe.result = choices;
        }
        true
    }

    pub(super) fn declared_members(&self, receiver: &Type) -> Option<Vec<CompletionName>> {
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
            let mut local: BTreeMap<&str, Vec<CompletionName>> = BTreeMap::new();
            if statics {
                for case in &decl.cases {
                    local
                        .entry(case)
                        .or_default()
                        .push(CompletionName::new(case.clone(), SemanticKind::EnumVariant));
                }
            }
            for member in decl.completion.iter().flatten() {
                if member.static_member == statics && (!member.owner_only || inside_owner) {
                    local.entry(&member.name).or_default().push(CompletionName {
                        spelling: member.name.clone(),
                        kind: member.kind,
                        documentation: member.documentation.clone(),
                        declaration: member.declaration,
                        detail: None,
                        label_suffix: None,
                    });
                }
            }
            for (name, mut candidates) in local {
                if candidates.len() > 1
                    && !candidates.iter().all(|candidate| {
                        candidate.kind == SemanticKind::Method && candidate.declaration.is_some()
                    })
                {
                    let mut first = candidates.remove(0);
                    first.declaration = None;
                    if candidates.iter().any(|candidate| {
                        candidate.kind != first.kind
                            || candidate.documentation != first.documentation
                    }) {
                        first.documentation = None;
                    }
                    candidates = vec![first];
                }
                choices.entry(name).or_insert(candidates);
            }
        }
        Some(choices.into_values().flatten().collect())
    }
}
