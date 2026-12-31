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
    /// Optional method shape. Closed slots retain explicit readonly input passes.
    pub declaration: Option<ObjectMethodDeclaration>,
}

/// Language-level method shape, distinct from a concrete dispatch slot.
#[derive(Debug, Clone, PartialEq, Eq, Schema)]
pub struct ObjectMethodDeclaration {
    pub generics: Vec<ObjectTypeParameter>,
    pub passes: Vec<Option<ObjectPass>>,
    pub variadic: bool,
    pub readonly: bool,
    pub asynchronous: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Schema)]
pub enum ObjectPass {
    In,
    Ref,
    Out,
    Move,
}

impl ObjectPass {
    pub fn keyword(self) -> &'static str {
        match self {
            Self::In => "in",
            Self::Ref => "ref",
            Self::Out => "out",
            Self::Move => "move",
        }
    }
}

impl ObjectMember {
    /// A closed dispatch identity can retain input borrowing, but not open
    /// method generics or ownership-changing, variadic, or async shapes.
    /// This does not imply a particular backend implements its argument codec.
    pub fn is_closed_slot(&self) -> bool {
        let closed = |ty: &str| !ty.is_empty() && !ty.contains('$');
        closed(&self.declared_by)
            && !self.name.is_empty()
            && closed(&self.result)
            && self
                .parameters
                .iter()
                .all(|(name, ty)| !name.is_empty() && closed(ty))
            && self.declaration.as_ref().is_none_or(|shape| {
                self.kind == ObjectMemberKind::Method
                    && shape.generics.is_empty()
                    && shape.passes.len() == self.parameters.len()
                    && shape.passes.contains(&Some(ObjectPass::In))
                    && shape
                        .passes
                        .iter()
                        .all(|pass| matches!(pass, None | Some(ObjectPass::In)))
                    && !shape.variadic
                    && !shape.asynchronous
            })
    }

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
            .enumerate()
            .map(|(index, (_, ty))| {
                self.declaration
                    .as_ref()
                    .and_then(|d| d.passes.get(index).copied().flatten())
                    .map_or_else(|| ty.clone(), |pass| format!("{} {ty}", pass.keyword()))
            })
            .collect::<Vec<_>>();
        let name = match &self.declaration {
            Some(d) if !d.generics.is_empty() => format!("{}<{}>", self.name, d.generics.len()),
            _ => self.name.clone(),
        };
        format!("{prefix}{name}({}):{}", args.join(","), self.result)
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
        if self.identity.is_empty()
            || self.identity.contains('$')
            || !member.is_closed_slot()
            || !self.members.contains(member)
        {
            return None;
        }
        yog_ids::object_method_address(provider, &self.identity, &member.dispatch_signature())
    }
}

/// An interface declaration as checked by the language, not a live view.
/// Generic placeholders are positional `$0`, `$1`, ... in checked types.
/// Only its own members and direct base contracts are present here.
#[derive(Debug, Clone, PartialEq, Eq, Schema)]
pub struct ObjectInterfaceTemplate {
    pub namespace: Vec<String>,
    pub name: String,
    pub identity: String,
    pub generics: Vec<ObjectTypeParameter>,
    pub bases: Vec<String>,
    pub members: Vec<ObjectMember>,
}

#[derive(Debug, Clone, PartialEq, Eq, Schema)]
pub struct ObjectTypeParameter {
    pub name: String,
    pub variance: Option<ObjectVariance>,
    /// Checked type bounds or the language constraints class, struct, new().
    pub constraints: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Schema)]
pub enum ObjectVariance {
    In,
    Out,
}
