//! Name and type candidates at the exact parsed editor probe.
use std::collections::BTreeMap;

use super::{Checker, Type, names};
use crate::ast::Name;
use crate::completion::{CompletionDeclaration, PROBE_NAME, ProbeMode};
use crate::semantic::SymbolSource;
use crate::{CompletionName, SemanticKind, token::Span};

impl Checker<'_, '_, '_> {
    fn is_completion_probe(&self, name: &str, span: Span, mode: ProbeMode) -> bool {
        name == PROBE_NAME
            && self
                .member_probe
                .as_ref()
                .is_some_and(|p| p.span == span && p.mode == mode)
    }

    pub(super) fn capture_unqualified_completion(&mut self, name: &str, span: Span) -> bool {
        if !self.is_completion_probe(name, span, ProbeMode::Unqualified) {
            return false;
        }
        let statics = self.member_probe.as_ref().is_some_and(|p| p.static_context);
        let mut choices = Vec::new();
        if let Some(Type::Own(owner, args)) = &self.this {
            if !statics {
                choices.extend(
                    self.declared_members(&Type::Own(owner.clone(), args.clone()))
                        .unwrap_or_default(),
                );
            }
            choices.extend(
                self.declared_members(&Type::Static(owner.clone(), args.clone()))
                    .unwrap_or_default(),
            );
        }
        let members: std::collections::HashSet<_> =
            choices.iter().map(|name| name.spelling.clone()).collect();
        for (name, methods) in &self.own.methods {
            if members.contains(name) {
                continue;
            }
            for (index, method) in methods.iter().enumerate() {
                let mut candidate = CompletionName::new(name.clone(), SemanticKind::Method);
                candidate.declaration =
                    self.own
                        .file_method_origin(name, index)
                        .map(|origin| CompletionDeclaration {
                            source: match origin {
                                SymbolSource::Current => None,
                                SymbolSource::Other(index) => Some(index),
                            },
                            header: method.signature,
                            name: method.name.span,
                        });
                choices.push(candidate);
            }
        }
        choices.extend(self.visible_type_completion());
        self.set_completion(choices);
        true
    }

    fn set_completion(&mut self, choices: Vec<CompletionName>) {
        if let Some(probe) = &mut self.member_probe {
            probe.result = Some(choices);
        }
    }

    pub(super) fn capture_type_completion(&mut self, path: &[Name]) -> bool {
        let Some((last, prefix)) = path.split_last() else {
            return false;
        };
        let mode = if prefix.is_empty() {
            ProbeMode::Unqualified
        } else {
            ProbeMode::Member
        };
        if !self.is_completion_probe(&last.text, last.span, mode) {
            return false;
        }
        let choices = if prefix.is_empty() {
            self.visible_type_completion()
        } else {
            match self.qualified(prefix, last.span) {
                Type::Namespace(ns) => self.namespace_completion(&names::split(&ns), true),
                _ => Vec::new(),
            }
        };
        self.set_completion(choices);
        true
    }

    pub(super) fn capture_using_completion(&mut self, path: &[Name], statics: bool) {
        let Some((last, prefix)) = path.split_last() else {
            return;
        };
        let mode = if prefix.is_empty() {
            ProbeMode::Unqualified
        } else {
            ProbeMode::Member
        };
        if self.is_completion_probe(&last.text, last.span, mode) {
            let ns: Vec<_> = prefix.iter().map(|name| name.text.clone()).collect();
            let choices = self.namespace_completion(&ns, statics);
            self.set_completion(choices);
        }
    }

    fn visible_type_completion(&self) -> Vec<CompletionName> {
        let parameters: std::collections::BTreeSet<_> = self
            .type_params
            .iter()
            .flat_map(|scope| scope.keys().map(String::as_str))
            .collect();
        let mut choices =
            self.type_completion(|name| self.own_in_reach(name) && !parameters.contains(name));
        choices.extend(
            parameters
                .into_iter()
                .map(|name| CompletionName::new(name.to_owned(), SemanticKind::TypeParameter)),
        );
        choices.extend(
            self.directives
                .aliases
                .keys()
                .map(|name| CompletionName::new(name.clone(), SemanticKind::Type)),
        );
        if self.directives.usings.contains(&names::yog_ns()) {
            choices.extend(super::surface::SURFACE.complete_root());
        }
        choices.extend(self.namespace_completion(&[], false));
        choices
    }

    fn type_completion(&self, visible: impl Fn(&str) -> bool) -> Vec<CompletionName> {
        let mut choices = BTreeMap::new();
        for (key, ty) in self.own.all().filter(|(key, _)| visible(&key.name)) {
            let mut item = CompletionName::new(
                key.name.clone(),
                if ty.is_enum {
                    SemanticKind::Enum
                } else {
                    SemanticKind::Type
                },
            );
            item.documentation = ty.documentation.clone();
            if !ty.generics.is_empty() {
                item.label_suffix = Some(format!("<{}>", ty.generics.join(", ")));
            }
            choices.insert((key.name.clone(), key.arity), item);
        }
        choices.into_values().collect()
    }

    pub(super) fn namespace_completion(
        &self,
        ns: &[String],
        include_types: bool,
    ) -> Vec<CompletionName> {
        let mut children = BTreeMap::new();
        for path in self.own.namespaces.values() {
            if path.starts_with(ns)
                && let Some(child) = path.get(ns.len())
                && child != PROBE_NAME
            {
                children.insert(
                    child.clone(),
                    CompletionName::new(child.clone(), SemanticKind::Type),
                );
            }
        }
        if ns.is_empty() {
            for name in [
                yog_script_ids::system::ROOT.to_owned(),
                names::yog_ns()[0].clone(),
            ] {
                children.insert(name.clone(), CompletionName::new(name, SemanticKind::Type));
            }
        }
        let mut choices: Vec<_> = children.into_values().collect();
        if include_types {
            choices.extend(self.type_completion(|name| {
                self.own.namespaces.get(name).is_some_and(|path| path == ns)
            }));
            if ns == names::yog_ns() {
                choices.extend(super::surface::SURFACE.complete_root());
            }
        }
        choices
    }
}
