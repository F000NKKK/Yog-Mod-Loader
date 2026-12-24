//! Registration, activation and graph errors.

use std::fmt;

use crate::ServiceKey;

/// A dependency graph or activation failure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error {
    /// More than one factory for a service type.
    DuplicateService(ServiceKey),
    /// The requested service, optionally with its declaring consumer.
    MissingService {
        /// The absent service.
        service: ServiceKey,
        /// Factory that requires it, if known.
        required_by: Option<ServiceKey>,
    },
    /// A path which starts and ends with the same service.
    Cycle(Vec<ServiceKey>),
    /// A singleton depends, directly or indirectly, on a scoped service.
    CaptiveDependency(Vec<ServiceKey>),
    /// A fallible user factory could not finish.
    Factory {
        /// The factory's service.
        service: ServiceKey,
        /// A meaningful description of the failure.
        message: String,
    },
    /// An explicitly registered disposer reported a failure.
    Disposer {
        service: ServiceKey,
        message: String,
    },
    /// A registered factory returned an unexpected stored type.
    TypeMismatch(ServiceKey),
    /// A registration or one of its dependencies needs asynchronous activation.
    AsyncActivationRequired(ServiceKey),
    /// A caller tried to resolve from a closing or disposed scope.
    ScopeDisposed,
    /// The root has begun asynchronous disposal and cannot create scopes.
    ContainerDisposed,
    /// Scopes or cloned roots still own the singleton graph.
    ContainerInUse,
    /// A transient handle is caller-owned, not a cached lifetime value.
    TransientDisposer(ServiceKey),
    /// A service has already been assigned a disposal callback.
    DuplicateDisposer(ServiceKey),
    /// Disposal attempted every remaining service; these callbacks failed.
    DisposalFailed(Vec<(ServiceKey, Error)>),
}

impl Error {
    /// Reports an activation error from a fallible factory.
    #[must_use]
    pub fn factory<T: ?Sized + 'static>(message: impl Into<String>) -> Self {
        Self::Factory {
            service: ServiceKey::of::<T>(),
            message: message.into(),
        }
    }

    /// Reports an error from a fallible lifetime disposal callback.
    #[must_use]
    pub fn disposer<T: ?Sized + 'static>(message: impl Into<String>) -> Self {
        Self::Disposer {
            service: ServiceKey::of::<T>(),
            message: message.into(),
        }
    }
}

fn display_path(f: &mut fmt::Formatter<'_>, path: &[ServiceKey]) -> fmt::Result {
    for (index, service) in path.iter().enumerate() {
        if index != 0 {
            f.write_str(" -> ")?;
        }
        f.write_str(service.name())?;
    }
    Ok(())
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateService(service) => write!(f, "duplicate service {}", service.name()),
            Self::MissingService {
                service,
                required_by,
            } => {
                write!(f, "missing service {}", service.name())?;
                if let Some(consumer) = required_by {
                    write!(f, ", required by {}", consumer.name())?;
                }
                Ok(())
            }
            Self::Cycle(path) => {
                f.write_str("dependency cycle: ")?;
                display_path(f, path)
            }
            Self::CaptiveDependency(path) => {
                f.write_str("singleton captures scoped dependency: ")?;
                display_path(f, path)
            }
            Self::Factory { service, message } => {
                write!(f, "factory for {}: {message}", service.name())
            }
            Self::Disposer { service, message } => {
                write!(f, "disposer for {}: {message}", service.name())
            }
            Self::TypeMismatch(service) => write!(f, "type mismatch for {}", service.name()),
            Self::AsyncActivationRequired(service) => {
                write!(f, "async activation required for {}", service.name())
            }
            Self::ScopeDisposed => f.write_str("scope is disposed"),
            Self::ContainerDisposed => f.write_str("container is disposed"),
            Self::ContainerInUse => f.write_str("container still has active scopes or clones"),
            Self::TransientDisposer(service) => write!(
                f,
                "transient service {} has no cached lifetime",
                service.name()
            ),
            Self::DuplicateDisposer(service) => {
                write!(f, "duplicate disposer for {}", service.name())
            }
            Self::DisposalFailed(failures) => {
                f.write_str("lifetime disposal failed")?;
                for (service, error) in failures {
                    write!(f, "; {}: {error}", service.name())?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for Error {}
