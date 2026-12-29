// A native mod fixture independent of the SDK, exercising the actual runtime ABI.
use std::ffi::{CStr, c_char, c_void};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(not(legacy))]
use std::sync::OnceLock;

#[cfg(not(legacy))]
static MARKER: OnceLock<PathBuf> = OnceLock::new();

fn append(path: &Path, message: &str) -> bool {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| writeln!(file, "{message}"))
        .is_ok()
}

#[unsafe(no_mangle)]
pub extern "C" fn yog_abi_version() -> u32 {
    if cfg!(legacy) { 60000 } else { 60001 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn yog_mod_register(_api: *const c_void, marker: *const c_char) {
    let path = PathBuf::from(unsafe { CStr::from_ptr(marker) }.to_string_lossy().as_ref());
    let _ = append(&path, "register");
    #[cfg(not(legacy))]
    let _ = MARKER.set(path);
}

#[cfg(not(legacy))]
#[unsafe(no_mangle)]
pub extern "C" fn yog_mod_teardown() -> bool {
    MARKER.get().is_some_and(|path| append(path, "teardown")) && !cfg!(fail_teardown)
}
