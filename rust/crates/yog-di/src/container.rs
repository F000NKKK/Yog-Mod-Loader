//! A validated composition root and its shared singleton graph.

use crate::graph::Graph;
use crate::{Arc, Scope};

/// A validated composition graph and its singleton owner.
///
/// Cloning the container shares exactly this root, never a global registry.
#[derive(Clone)]
pub struct Container {
    graph: Arc<Graph>,
}

impl Container {
    pub(crate) fn new(graph: Graph) -> Self {
        Self {
            graph: Arc::new(graph),
        }
    }

    /// Starts an independent scope, sharing only this container's singletons.
    #[must_use]
    pub fn scope(&self) -> Scope {
        Scope::new(Arc::clone(&self.graph))
    }
}
