//! Own the validated application DI scope for one native mod generation.
//! No application-specific registrations are defined by the SDK.

use std::{
    num::NonZeroUsize,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
};
use yog_di::{CompositionRoot, ContainerBuilder, Error};
use yog_script_runtime::Scheduler;
use yog_sync::Mutex;

use super::registry::{Mod, Registry};

struct GenerationServices {
    root: CompositionRoot,
    empty: bool,
}

static SERVICES: Mutex<Option<GenerationServices>> = Mutex::new(None);

/// Build the complete graph before publishing any application handlers.
/// Even if the author's registration fails, retain the graph until the
/// host has drained and purged the partial generation.
pub(super) fn register<M: Mod>(registry: &mut Registry) -> Result<(), Error> {
    let mut builder = ContainerBuilder::new();
    M::configure_services(&mut builder)?;
    let empty = builder.is_empty();
    let root = CompositionRoot::build(builder)?;
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        // Preserve the established world-before-mod registration order.
        crate::storage::__know_world(registry);
        M::register_with_services(registry, root.scope()?)
    }));
    *SERVICES.lock() = Some(GenerationServices { root, empty });
    match outcome {
        Ok(result) => result,
        Err(panic) => resume_unwind(panic),
    }
}

/// The host has drained all callbacks, and SDK-held service handles have
/// been dropped. Dispose cached lifetimes before allowing native unload.
/// Failure retains the composition owner; the host must pin the library.
pub(super) fn dispose() -> bool {
    let Some(mut services) = SERVICES.lock().take() else {
        return true;
    };
    if services.empty {
        // No service instance or disposer can have been activated.
        return true;
    }
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let mut scheduler = match Scheduler::new(NonZeroUsize::MIN) {
            Ok(scheduler) => scheduler,
            Err(error) => {
                crate::error!("failed to create mod disposal scheduler: {error}");
                return false;
            }
        };
        let disposed = match scheduler.block_on(services.root.dispose_async()) {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                crate::error!("mod service disposal failed: {error}");
                false
            }
            Err(error) => {
                crate::error!("mod disposal executor failed: {error}");
                false
            }
        };
        match scheduler.shutdown_join() {
            Ok(()) => disposed,
            Err(error) => {
                crate::error!("mod disposal executor join failed: {error}");
                false
            }
        }
    }));
    if matches!(outcome, Ok(true)) {
        true
    } else {
        *SERVICES.lock() = Some(services);
        false
    }
}
