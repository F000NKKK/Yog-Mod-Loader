//! The game's log: where the runtime's records and mods' (the `log/record` event) go.
use std::sync::atomic::{AtomicU64, Ordering};

static LOST_TRANSPORT: AtomicU64 = AtomicU64::new(0);

use yog_abi::YogStr;

thread_local! {
    /// Set while a record is on its way to Java: a record the call itself
    /// logs (a JNI failure) is counted instead of looping.
    static LOGGING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Enqueues a record in the game's asynchronous `YogLog` provider.
/// An unavailable or recursively failing transport is counted, never written inline.
pub(super) fn host_log(level: yog_logging::Level, message: &str) {
    let sent = !LOGGING.with(|busy| busy.replace(true)) && {
        let r: Option<()> = unsafe {
            host!(
                "dev/yog/YogLog",
                "log",
                [I(level as i32), S(YogStr::from_str(message))]
            )
        };
        LOGGING.with(|busy| busy.set(false));
        r.is_some()
    };
    if !sent {
        LOST_TRANSPORT.fetch_add(1, Ordering::Relaxed);
    }
}
