//! JNI helpers.
use crate::globals::JAVA_VM;
use jni::{Env, EnvUnowned, Outcome};

// ── JNI helpers ──────────────────────────────────────────────────────────────

/// Runs `f`, a panic in it caught and logged: one never crosses into Java
/// (it would take the game down).
pub(crate) fn guard(label: &str, f: impl FnOnce()) {
    guarded(label, (), f);
}

/// [`guard`] for what answers Java: `fallback` when `f` panicked.
pub(crate) fn guarded<T>(label: &str, fallback: T, f: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| {
        yog_logging::error!("a panic handling `{label}` (answered as nothing happened)");
        fallback
    })
}

/// Borrow a Java-owned native frame. Preserve the runtime's existing fallback
/// and log a caught panic without unwinding or replacing a pending Java exception.
pub(crate) fn with_native_env<'local, T>(
    mut unowned: EnvUnowned<'local>,
    label: &str,
    fallback: T,
    f: impl FnOnce(&mut Env<'local>) -> T,
) -> T {
    match unowned
        .with_env(|env| Ok::<_, jni::errors::Error>(f(env)))
        .into_outcome()
    {
        Outcome::Ok(value) => value,
        Outcome::Err(error) => {
            yog_logging::error!("JNI error handling `{label}`: {error}");
            fallback
        }
        Outcome::Panic(_) => {
            yog_logging::error!("a panic handling `{label}` (answered as nothing happened)");
            fallback
        }
    }
}

/// Borrow an environment for a scoped VM attachment; local references cannot
/// escape the callback's JNI frame.
pub(crate) fn with_attached_env<T>(f: impl FnOnce(&mut Env<'_>) -> T) -> Option<T> {
    JAVA_VM
        .get()?
        .attach_current_thread_for_scope(|env| Ok::<_, jni::errors::Error>(f(env)))
        .ok()
}
