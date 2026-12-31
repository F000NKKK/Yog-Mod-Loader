//! Dependency-side lookup of live interface contracts. Both backends must
//! resolve against the exact closed view and declaring slot, not a short
//! method name or the position of a member in a package's metadata.

use std::collections::{BTreeMap, BTreeSet};

mod declarations;

use yog_data::Schema;
use yog_event::bus::{
    AddressKind, ImportMetadata, ObjectInterface, ObjectInterfaceTemplate, ObjectLease,
    ObjectMember, ObjectResultContract,
};

/// Indexed, checked contract declarations for one resolved dependency.
/// The provider is supplied by the dependency resolver, not the snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectImports {
    provider: String,
    views: BTreeMap<String, ObjectInterface>,
    templates: BTreeMap<String, ObjectInterfaceTemplate>,
    results: BTreeMap<String, ObjectResultContract>,
}

impl ObjectImports {
    pub fn from_metadata(provider: &str, metadata: &ImportMetadata) -> Result<Self, String> {
        if !yog_ids::valid_namespace(provider) {
            return Err(format!("invalid object import provider: {provider}"));
        }
        let mut views = BTreeMap::new();
        let mut slots = BTreeMap::new();
        for view in metadata.object_interfaces.as_deref().unwrap_or_default() {
            validate_view(view)?;
            for member in &view.members {
                let slot = member.dispatch_signature();
                if let Some(previous) = slots.insert(slot.clone(), member)
                    && previous != member
                {
                    return Err(format!("conflicting declaration of object member {slot}"));
                }
            }
            if views.insert(view.identity.clone(), view.clone()).is_some() {
                return Err(format!("duplicate object interface {}", view.identity));
            }
        }
        let mut templates = BTreeMap::new();
        for template in metadata.object_templates.as_deref().unwrap_or_default() {
            validate_template(template)?;
            if templates
                .insert(template.identity.clone(), template.clone())
                .is_some()
            {
                return Err(format!(
                    "duplicate object interface template {}",
                    template.identity
                ));
            }
        }
        let mut results = BTreeMap::new();
        for result in metadata.object_results.as_deref().unwrap_or_default() {
            let address = &result.address;
            let (owner, name) = yog_ids::split(address);
            if owner != provider
                || yog_ids::join(owner, name) != *address
                || name.is_empty()
                || name.contains(':')
                || !views.contains_key(&result.identity)
            {
                return Err(format!("invalid live object result {address}"));
            }
            let mut matching = metadata
                .contracts
                .iter()
                .filter(|contract| contract.descriptor.address == *address);
            let export = matching
                .next()
                .ok_or_else(|| format!("missing object export {address}"))?;
            let reply = if result.nullable {
                Option::<ObjectLease>::shape().describe()
            } else {
                ObjectLease::shape().describe()
            };
            if matching.next().is_some()
                || export.descriptor.kind != AddressKind::Service
                || export.descriptor.reply.as_ref() != Some(&reply)
            {
                return Err(format!("incompatible object export {address}"));
            }
            if results.insert(address.clone(), result.clone()).is_some() {
                return Err(format!("duplicate object result {address}"));
            }
        }
        Ok(Self {
            provider: provider.to_owned(),
            views,
            templates,
            results,
        })
    }

    pub fn views(&self) -> impl Iterator<Item = &ObjectInterface> {
        self.views.values()
    }

    pub fn view(&self, identity: &str) -> Option<&ObjectInterface> {
        self.views.get(identity)
    }

    /// Logical object-returning exports must use the shared ownership path.
    pub fn results(&self) -> impl Iterator<Item = &ObjectResultContract> {
        self.results.values()
    }

    /// Reconstruct the verified factory result spelling using the same
    /// token validation as interface declarations. The project checker
    /// separately resolves the exact closed nominal identity.
    pub fn result_source(&self, address: &str) -> Result<String, String> {
        let result = self.result(address).ok_or("unknown object factory")?;
        let mut source = declarations::ty(&result.identity, &[])?;
        if result.nullable {
            source.push('?');
        }
        Ok(source)
    }

    pub fn result(&self, address: &str) -> Option<&ObjectResultContract> {
        self.results.get(address)
    }

    /// Source declarations are indexed separately from closed dispatch views.
    pub fn templates(&self) -> impl Iterator<Item = &ObjectInterfaceTemplate> {
        self.templates.values()
    }

    pub fn template(&self, identity: &str) -> Option<&ObjectInterfaceTemplate> {
        self.templates.get(identity)
    }

    /// Reconstruct the authored interface declaration without a live binding.
    /// The caller resolves dependencies and avoids redeclaring SDK-owned types.
    pub fn declaration(&self, identity: &str) -> Result<crate::interop::GeneratedFile, String> {
        let template = self
            .template(identity)
            .ok_or("unknown object interface template")?;
        declarations::emit(template)
    }

    /// Lookup uses the exact compiler-selected declaring interface and
    /// signature. The receiver's view remains distinct from that slot.
    pub fn member(&self, receiver: &str, slot: &str) -> Option<&ObjectMember> {
        self.view(receiver)?
            .members
            .iter()
            .find(|member| member.dispatch_signature() == slot)
    }

    pub fn address(&self, receiver: &str, slot: &str) -> Option<String> {
        let member = self.member(receiver, slot)?;
        self.view(receiver)?.address(&self.provider, member)
    }
}

fn validate_view(view: &ObjectInterface) -> Result<(), String> {
    if !closed_type(&view.identity) {
        return Err("empty or open object interface identity".into());
    }
    let mut slots = BTreeSet::new();
    for member in &view.members {
        if member.declaration.is_some()
            || !closed_type(&member.declared_by)
            || member.name.is_empty()
            || !closed_type(&member.result)
            || member
                .parameters
                .iter()
                .any(|(name, ty)| name.is_empty() || !closed_type(ty))
        {
            return Err(format!("incomplete object member in {}", view.identity));
        }
        if !slots.insert(member.dispatch_signature()) {
            return Err(format!("duplicate object member in {}", view.identity));
        }
    }
    Ok(())
}

fn closed_type(ty: &str) -> bool {
    !ty.is_empty() && !ty.contains('$')
}

/// Template variables are positional and scoped to their owner. This is a
/// metadata boundary check, not a second language parser; the analyzer
/// remains the source of truth for semantic types and constraints.
fn template_type(ty: &str, arity: usize) -> bool {
    !ty.is_empty()
        && ty.split('$').skip(1).all(|variable| {
            let digits = variable.bytes().take_while(u8::is_ascii_digit).count();
            let token = &variable[..digits];
            !token.is_empty()
                && (token.len() == 1 || !token.starts_with('0'))
                && token.parse::<usize>().is_ok_and(|index| index < arity)
                && variable[digits..]
                    .chars()
                    .next()
                    .is_none_or(|c| matches!(c, ',' | '>' | '?' | '[' | ')'))
        })
}

fn validate_template(template: &ObjectInterfaceTemplate) -> Result<(), String> {
    let invalid = || format!("invalid object interface template {}", template.identity);
    let arity = template.generics.len();
    let mut nominal = template
        .namespace
        .iter()
        .map(String::as_str)
        .chain(std::iter::once(template.name.as_str()))
        .map(|name| {
            if yog_script_analyze::spelling::is_keyword(name) {
                format!("@{name}")
            } else {
                name.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(".");
    if arity > 0 {
        nominal.push('<');
        nominal.push_str(
            &(0..arity)
                .map(|i| format!("${i}"))
                .collect::<Vec<_>>()
                .join(","),
        );
        nominal.push('>');
    }
    let mut parameters = BTreeSet::new();
    if template.identity != nominal
        || template.name.is_empty()
        || template.namespace.iter().any(String::is_empty)
        || template.generics.iter().any(|p| {
            p.name.is_empty()
                || !parameters.insert(&p.name)
                || p.constraints
                    .iter()
                    .any(|bound| !template_type(bound, arity))
        })
        || template
            .bases
            .iter()
            .any(|base| !template_type(base, arity))
    {
        return Err(invalid());
    }
    let mut slots = BTreeSet::new();
    for member in &template.members {
        let member_arity = arity + member.declaration.as_ref().map_or(0, |d| d.generics.len());
        if let Some(declaration) = &member.declaration {
            let mut method_parameters = BTreeSet::new();
            if declaration.passes.len() != member.parameters.len()
                || declaration.generics.iter().any(|g| {
                    g.name.is_empty()
                        || g.variance.is_some()
                        || !method_parameters.insert(&g.name)
                        || g.constraints
                            .iter()
                            .any(|bound| !template_type(bound, member_arity))
                })
                || (declaration.variadic && member.parameters.is_empty())
                || (!declaration.generics.is_empty()
                    && member.kind != yog_event::bus::ObjectMemberKind::Method)
            {
                return Err(invalid());
            }
        }
        if member.declared_by != template.identity
            || member.name.is_empty()
            || !template_type(&member.result, member_arity)
            || member
                .parameters
                .iter()
                .any(|(name, ty)| name.is_empty() || !template_type(ty, member_arity))
            || !slots.insert(member.signature())
        {
            return Err(invalid());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
