//! Registration, activation and graph errors.

use std::fmt;

use crate::ServiceKey;

/// A dependency graph or activation failure.
#[derive(Debug, Eq, PartialEq)]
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
    /// A registered factory returned an unexpected stored type.
    TypeMismatch(ServiceKey),
    /// A registration or one of its dependencies needs asynchronous activation.
    AsyncActivationRequired(ServiceKey),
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
            Self::TypeMismatch(service) => write!(f, "type mismatch for {}", service.name()),
            Self::AsyncActivationRequired(service) => {
                write!(f, "async activation required for {}", service.name())
            }
        }
    }
}

impl std::error::Error for Error {}
