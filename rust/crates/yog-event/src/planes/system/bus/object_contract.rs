//! Canonical interface contracts shared by the compiler and dependency metadata.

use yog_data::Schema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Schema)]
pub enum ObjectMemberKind {
    Method,
    PropertyGet,
    PropertySet,
    IndexGet,
    IndexSet,
}

/// One callable member of a closed interface, in declared parameter order.
#[derive(Debug, Clone, PartialEq, Eq, Schema)]
pub struct ObjectMember {
    /// Closed interface that actually declares this slot, not the receiver view.
    pub declared_by: String,
    pub kind: ObjectMemberKind,
    pub name: String,
    pub parameters: Vec<(String, String)>,
    pub result: String,
}

impl ObjectMember {
    /// A property accessor cannot collide with an authored method.
    pub fn signature(&self) -> String {
        let prefix = match self.kind {
            ObjectMemberKind::Method => "",
            ObjectMemberKind::PropertyGet => "get:",
            ObjectMemberKind::PropertySet => "set:",
            ObjectMemberKind::IndexGet => "index:get:",
            ObjectMemberKind::IndexSet => "index:set:",
        };
        let args = self
            .parameters
            .iter()
            .map(|(_, ty)| ty.as_str())
            .collect::<Vec<_>>();
        format!("{prefix}{}({}):{}", self.name, args.join(","), self.result)
    }

    /// Interface-qualified dispatch identity, independent of inheritance order.
    pub fn dispatch_signature(&self) -> String {
        format!("{}::{}", self.declared_by, self.signature())
    }
}

/// A checked, fully closed interface view, including its inherited members.
#[derive(Debug, Clone, PartialEq, Eq, Schema)]
pub struct ObjectInterface {
    pub identity: String,
    pub members: Vec<ObjectMember>,
}

impl ObjectInterface {
    pub fn address(&self, provider: &str, member: &ObjectMember) -> Option<String> {
        if !self.members.contains(member) {
            return None;
        }
        yog_ids::object_method_address(provider, &self.identity, &member.dispatch_signature())
    }
}
