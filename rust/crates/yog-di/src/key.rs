//! Local type identity, with a readable name for graph diagnostics.

use std::{
    any::{TypeId, type_name},
    hash::{Hash, Hasher},
    marker::PhantomData,
};

// The private composite type has a distinct TypeId, without changing
// the unqualified key layout or adding a lookup table.
struct KeyedIdentity<T: ?Sized, K: ?Sized>(PhantomData<fn() -> T>, PhantomData<fn() -> K>);

/// A service's type in this Rust program. Not a wire identifier or an ABI type.
#[derive(Clone, Copy, Debug)]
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

    /// Identifies a service by its type and a compile-time qualifier type.
    #[must_use]
    pub fn keyed<T: ?Sized + 'static, K: ?Sized + 'static>() -> Self {
        Self::of::<KeyedIdentity<T, K>>()
    }

    /// The diagnostic name of the type.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.name
    }
}

// The diagnostic name is not part of identity. In particular a long nested
// qualifier never requires hashing or comparing its textual spelling.
impl PartialEq for ServiceKey {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for ServiceKey {}

impl Hash for ServiceKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}
