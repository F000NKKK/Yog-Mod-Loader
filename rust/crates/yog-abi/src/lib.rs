//! Yog stable C ABI — the ONLY types that cross the mod/runtime boundary.
//!
//! Rules this file must never break:
//!  - Every type is `#[repr(C)]`.
//!  - No Rust trait objects, no generics, no std types in public structs.
//!  - Adding is a minor change: new fields go at the END of structs, new
//!    callback types and functions are new names; increment `ABI_MINOR`.
//!  - Anything else is a major change: removing (clean out what's obsolete
//!    then, here, in the runtime, the hosts' JNI, yog-api), reordering,
//!    changing a type or a meaning; increment `ABI_MAJOR`, `ABI_MINOR` = 0.
//!
//! Mods and the runtime are compiled independently; the runtime loads a mod
//! of its major version and a minor no newer than its own ([`compatible`]):
//! such a mod sees a prefix of every table, all of it there.

mod tables;

use std::os::raw::c_void;

mod primitives;
pub use primitives::*;
pub use tables::api::*;
pub use tables::bus::*;
pub use tables::gfx::*;
pub use tables::handlers::*;
pub use tables::mirror::*;
#[cfg(test)]
mod tests;

// ── Version ──────────────────────────────────────────────────────────────────

pub const ABI_MAJOR: u32 = 6;
pub const ABI_MINOR: u32 = 2;
/// `ABI_MAJOR * 10_000 + ABI_MINOR`.  Checked at mod load time.
pub const ABI_VERSION: u32 = ABI_MAJOR * 10_000 + ABI_MINOR;

/// Whether a mod built for ABI `version` runs on this one: the same major,
/// a minor no newer (what it knows is all here; later additions it doesn't use).
pub const fn compatible(version: u32) -> bool {
    version / 10_000 == ABI_MAJOR && version <= ABI_VERSION
}

// ── Optional native lifecycle export ─────────────────────────────────────────

/// Optional generation teardown, run after host dispatch has quiesced and the
/// host has purged its references, while the mod's library is still mapped.
/// A true result certifies that mod-owned resources and background execution
/// have stopped. False instructs the runtime to keep the retired code mapped.
/// Mods from ABI 6.0 may omit this export.
pub type ModTeardownFn = unsafe extern "C" fn() -> bool;
pub const MOD_TEARDOWN_SYMBOL: &[u8] = b"yog_mod_teardown";

/// Checked registration (ABI 6.2). True admits the generation; false rejects
/// it and retires its generation-tagged callbacks. This export requires
/// `yog_mod_teardown`, even when registration itself fails. Older mods use
/// the original void `yog_mod_register` export.
pub type ModRegisterFn = unsafe extern "C" fn(*const YogApi, *const std::ffi::c_char) -> bool;
pub const MOD_REGISTER_SYMBOL: &[u8] = b"yog_mod_register_v2";
