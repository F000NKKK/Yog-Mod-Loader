#![doc = include_str!("../README.md")]

mod async_slot;
mod builder;
mod caught_panic;
mod composition;
mod container;
mod dependency;
mod disposal;
mod error;
mod factory;
mod graph;
mod key;
mod lifetime;
mod module;
mod scope;

pub use builder::ContainerBuilder;
pub use composition::CompositionRoot;
pub use container::Container;
pub use dependency::{
    Dependencies, Dependency, KeyedDependency, ResolveFuture, dependency, keyed_dependency,
};
pub use error::Error;
pub use key::ServiceKey;
pub use lifetime::Lifetime;
pub use module::Module;
pub use scope::Scope;
pub use yog_sync::Arc;

#[cfg(test)]
mod tests;
