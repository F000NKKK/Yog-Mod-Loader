//! Implementation navigation follows checked nominal inheritance, never spelling.

use std::collections::{HashMap, HashSet};

use super::Checker;
use super::model::Type;
use super::own::TypeKey;
use crate::semantic::{HierarchyNode, SymbolSource, TypeDefinition, TypeHierarchy, written_name};
use crate::token::Span;

impl Checker<'_, '_, '_> {
    pub(super) fn type_implementations(&self, source: &str, offset: usize) -> Vec<TypeDefinition> {
        let Some(target) = self.implementation_target(source, offset, false) else {
            return Vec::new();
        };
        let children = self.nominal_children();
        let mut seen = HashSet::from([target.clone()]);
        let mut pending = vec![target];
        let mut result = Vec::new();
        while let Some(key) = pending.pop() {
            for child in children.get(&key).into_iter().flatten() {
                if seen.insert(child.clone()) {
                    pending.push(child.clone());
                    if let Some(found) = self.concrete_implementation(child) {
                        result.push(found);
                    }
                }
            }
        }
        result.sort_by_key(|target| (target.source, target.span.start, target.span.end));
        result
    }

    fn concrete_implementation(&self, key: &TypeKey) -> Option<TypeDefinition> {
        let own = self.own.of_key(key)?;
        if own.interface || own.is_abstract {
            return None;
        }
        let (name, origin) = self.own.declaration(&key.name, key.arity)?;
        Some(TypeDefinition {
            source: match origin {
                SymbolSource::Current => None,
                SymbolSource::Other(index) => Some(index),
            },
            span: name.span,
            spelling: name.text.clone(),
        })
    }

    fn implementation_target(
        &self,
        source: &str,
        offset: usize,
        declaration_hierarchy: bool,
    ) -> Option<TypeKey> {
        let contains = |span: Span, spelling: &str| {
            (span.start as usize..span.end as usize).contains(&offset)
                && written_name(source, span, spelling)
        };
        let mut marks = self
            .types
            .type_definitions()
            .iter()
            .filter(|mark| contains(mark.span, &mark.spelling));
        let mark = marks.next();
        if let Some(first) = mark
            && marks.any(|other| {
                other.origin != first.origin
                    || other.target != first.target
                    || other.target_name != first.target_name
            })
        {
            return None;
        }
        let mut selected = None;
        for (key, _) in self.own.all() {
            let Some((name, origin)) = self.own.declaration(&key.name, key.arity) else {
                continue;
            };
            let declaration = origin == SymbolSource::Current && contains(name.span, &name.text);
            let reference = (declaration_hierarchy || key.arity == 0)
                && mark.is_some_and(|mark| {
                    mark.origin == origin
                        && mark.target == name.span
                        && mark.target_name == name.text
                });
            if declaration || reference {
                if selected.is_some() {
                    return None;
                }
                selected = Some(key.clone());
            }
        }
        selected
    }
    fn nominal_parents(&self, key: &TypeKey) -> Vec<TypeKey> {
        if self.own.declaration(&key.name, key.arity).is_none() {
            return Vec::new();
        }
        let mut seen = HashSet::new();
        self.bases
            .get(key)
            .into_iter()
            .flatten()
            .filter_map(|base| {
                let Type::Own(name, args) = base else {
                    return None;
                };
                let parent = TypeKey::new(name, args.len());
                (parent != *key
                    && self.own.declaration(name, args.len()).is_some()
                    && seen.insert(parent.clone()))
                .then_some(parent)
            })
            .collect()
    }

    fn nominal_children(&self) -> HashMap<TypeKey, Vec<TypeKey>> {
        let mut children: HashMap<TypeKey, Vec<TypeKey>> = HashMap::new();
        for (key, _) in self.own.all() {
            for parent in self.nominal_parents(key) {
                children.entry(parent).or_default().push(key.clone());
            }
        }
        children
    }

    fn hierarchy_node(&self, key: &TypeKey) -> Option<HierarchyNode> {
        let (name, origin) = self.own.declaration(&key.name, key.arity)?;
        Some(HierarchyNode {
            declaration: TypeDefinition {
                source: match origin {
                    SymbolSource::Current => None,
                    SymbolSource::Other(index) => Some(index),
                },
                span: name.span,
                spelling: name.text.clone(),
            },
            arity: key.arity,
        })
    }

    pub(super) fn type_hierarchy(&self, source: &str, offset: usize) -> Option<TypeHierarchy> {
        let target = self.implementation_target(source, offset, true)?;
        let nodes = |keys: &[TypeKey]| {
            let mut out: Vec<_> = keys
                .iter()
                .filter_map(|key| self.hierarchy_node(key))
                .collect();
            out.sort_by_key(|node| {
                (
                    node.declaration.source,
                    node.declaration.span.start,
                    node.declaration.span.end,
                )
            });
            out
        };
        let children = self.nominal_children();
        Some(TypeHierarchy {
            target: self.hierarchy_node(&target)?,
            supertypes: nodes(&self.nominal_parents(&target)),
            subtypes: nodes(children.get(&target).map_or(&[], Vec::as_slice)),
        })
    }
}
