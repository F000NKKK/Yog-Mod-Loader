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
    if cfg!(legacy) {
        60000
    } else if cfg!(any(checked, reject, no_teardown)) {
        60002
    } else {
        60001
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn yog_mod_register(_api: *const c_void, marker: *const c_char) {
    let path = PathBuf::from(unsafe { CStr::from_ptr(marker) }.to_string_lossy().as_ref());
    let _ = append(&path, "register");
    #[cfg(not(legacy))]
    let _ = MARKER.set(path);
}

#[cfg(not(any(legacy, no_teardown)))]
#[unsafe(no_mangle)]
pub extern "C" fn yog_mod_teardown() -> bool {
    #[cfg(any(checked, reject))]
    return checked_api::teardown();
    #[cfg(not(any(checked, reject)))]
    return MARKER.get().is_some_and(|path| append(path, "teardown")) && !cfg!(fail_teardown);
}

// The exact stable prefix as an independently built consumer of the C ABI.
#[cfg(any(checked, reject, no_teardown))]
mod checked_api {
    use super::*;
    #[repr(C)]
    struct Str {
        ptr: *const u8,
        len: u32,
    }
    impl Str {
        fn new(s: &str) -> Self {
            Self {
                ptr: s.as_ptr(),
                len: s.len() as u32,
            }
        }
    }
    #[repr(C)]
    struct Bytes {
        ptr: *const u8,
        len: usize,
    }
    type Handler = unsafe extern "C" fn(*mut c_void, Bytes, *const c_void) -> u32;
    #[repr(C)]
    struct Bus {
        abi: u32,
        size: u32,
        ctx: *mut c_void,
        resolve: unsafe extern "C" fn(*mut c_void, Str) -> u32,
        call: unsafe extern "C" fn(*mut c_void, u32, Bytes, *const c_void) -> u32,
        emit: unsafe extern "C" fn(*mut c_void, u32, Bytes, *const c_void) -> u32,
        on: unsafe extern "C" fn(*mut c_void, u32, i32, *mut c_void, Handler),
        provide: unsafe extern "C" fn(*mut c_void, u32, *mut c_void, Handler) -> u32,
        provided: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    }
    #[repr(C)]
    struct Api {
        abi: u32,
        size: u32,
        bus: *const Bus,
    }
    static BUS: OnceLock<usize> = OnceLock::new();
    const SERVICE: &str = "fixture:checked/service";
    const EVENT: &str = "fixture:checked/event";
    unsafe extern "C" fn handle(_: *mut c_void, _: Bytes, _: *const c_void) -> u32 {
        0
    }

    #[unsafe(no_mangle)]
    unsafe extern "C" fn yog_mod_register_v2(api: *const Api, marker: *const c_char) -> bool {
        let path = PathBuf::from(unsafe { CStr::from_ptr(marker) }.to_string_lossy().as_ref());
        if !append(&path, "checked") {
            return false;
        }
        let _ = MARKER.set(path);
        let bus = unsafe { &*(*api).bus };
        let _ = BUS.set(bus as *const Bus as usize);
        unsafe {
            let at = (bus.resolve)(bus.ctx, Str::new(SERVICE));
            let event = (bus.resolve)(bus.ctx, Str::new(EVENT));
            (bus.on)(bus.ctx, event, 0, std::ptr::null_mut(), handle);
            (bus.provide)(bus.ctx, at, std::ptr::null_mut(), handle) == 0 && !cfg!(reject)
        }
    }

    #[cfg(not(no_teardown))]
    pub(super) fn teardown() -> bool {
        let Some(bus) = BUS.get() else {
            return false;
        };
        let bus = unsafe { &*(*bus as *const Bus) };
        let removed =
            unsafe { !(bus.provided)(bus.ctx, (bus.resolve)(bus.ctx, Str::new(SERVICE))) };
        removed
            && MARKER
                .get()
                .is_some_and(|path| append(path, "teardown-after-purge"))
    }
}
