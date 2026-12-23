//! Local type identity, with a readable name for graph diagnostics.

use std::any::{TypeId, type_name};

/// A service's type in this Rust program. Not a wire identifier or an ABI type.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ServiceKey {
    id: TypeId,
    name: &'static str,
}

impl ServiceKey {
    /// Identifies a concrete type or trait object.
    #[must_use]
    pub fn of<T: ?Sized + 'static>() -> Self {
        Self {
            id: TypeId::of::<T>(),
            name: type_name::<T>(),
        }
    }

    /// The diagnostic name of the type.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }
}
