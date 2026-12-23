//! The ownership policy of a registered service.

/// Which owner retains a factory's shared service handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lifetime {
    /// A fresh instance on each resolution.
    Transient,
    /// One instance for each scope.
    Scoped,
    /// One instance shared by all scopes of the same container.
    Singleton,
}
