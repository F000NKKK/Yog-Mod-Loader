//! Dependency-side lookup of live interface contracts. Both backends must
//! resolve against the exact closed view and declaring slot, not a short
//! method name or the position of a member in a package's metadata.

use std::collections::{BTreeMap, BTreeSet};

use yog_event::bus::{ImportMetadata, ObjectInterface, ObjectMember};

/// Indexed, checked contract declarations for one resolved dependency.
/// The provider is supplied by the dependency resolver, not the snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectImports {
    provider: String,
    views: BTreeMap<String, ObjectInterface>,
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
        Ok(Self {
            provider: provider.to_owned(),
            views,
        })
    }

    pub fn views(&self) -> impl Iterator<Item = &ObjectInterface> {
        self.views.values()
    }

    pub fn view(&self, identity: &str) -> Option<&ObjectInterface> {
        self.views.get(identity)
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
    if view.identity.is_empty() {
        return Err("empty object interface identity".into());
    }
    let mut slots = BTreeSet::new();
    for member in &view.members {
        if member.declared_by.is_empty()
            || member.name.is_empty()
            || member.result.is_empty()
            || member
                .parameters
                .iter()
                .any(|(name, ty)| name.is_empty() || ty.is_empty())
        {
            return Err(format!("incomplete object member in {}", view.identity));
        }
        if !slots.insert(member.dispatch_signature()) {
            return Err(format!("duplicate object member in {}", view.identity));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
