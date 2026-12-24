use crate::{ContainerBuilder, Error};

/// An isolated feature's typed registrations. Loading a module describes a
/// graph, never resolves a service or starts an activation.
pub trait Module {
    /// Add this module's registrations to its staging composition root.
    ///
    /// # Errors
    /// Registration or module configuration failed.
    fn load(&self, builder: &mut ContainerBuilder) -> Result<(), Error>;
}
