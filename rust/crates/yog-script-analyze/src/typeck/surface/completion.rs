//! Editor names derived directly from the Yog service/event/type surface.

use std::collections::BTreeMap;

use super::{GROUP_SEP, Surface, YogMethod};
use crate::{CompletionName, SemanticKind};

impl Surface {
    pub(crate) fn complete_root(&self) -> Vec<CompletionName> {
        let direct = |name: &&String| !name.contains(GROUP_SEP);
        let mut choices = BTreeMap::new();
        for name in self.groups.keys().chain(self.structs.keys()).filter(direct) {
            choices.insert(name.clone(), SemanticKind::Type);
        }
        for name in self.enums.keys().filter(direct) {
            choices.insert(name.clone(), SemanticKind::Enum);
        }
        names(choices)
    }

    pub(crate) fn complete_group(
        &self,
        receiver: &str,
        callable: impl Fn(&[YogMethod]) -> bool,
    ) -> Option<Vec<CompletionName>> {
        let mut choices = BTreeMap::new();
        if let Some(record) = self.structs.get(receiver) {
            choices.extend(
                record
                    .fields
                    .iter()
                    .map(|field| (yog_codegen::pascal(field.name), SemanticKind::Property)),
            );
        } else if let Some(enumeration) = self.enums.get(receiver) {
            choices.extend(
                enumeration
                    .variants
                    .iter()
                    .map(|variant| (yog_codegen::pascal(variant.name), SemanticKind::EnumVariant)),
            );
        } else {
            let group = self.groups.get(receiver)?;
            for (name, methods) in &group.methods {
                if callable(methods) {
                    choices.insert(name.clone(), SemanticKind::Method);
                }
            }
            for event in group.events.keys() {
                choices.insert(event.clone(), SemanticKind::Property);
            }
            for (parent, name) in self
                .groups
                .keys()
                .filter_map(|key| key.rsplit_once(GROUP_SEP))
            {
                if parent == receiver {
                    choices.insert(name.to_owned(), SemanticKind::Type);
                }
            }
        }
        Some(names(choices))
    }
}

fn names(choices: BTreeMap<String, SemanticKind>) -> Vec<CompletionName> {
    choices
        .into_iter()
        .map(|(spelling, kind)| CompletionName::new(spelling, kind))
        .collect()
}
