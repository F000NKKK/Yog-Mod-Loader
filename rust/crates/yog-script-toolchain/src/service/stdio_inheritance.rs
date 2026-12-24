//! A Windows child may keep its inherited redirected standard handles even
//! when it spawns a descendant with different stdio. The supervisor must
//! never keep the original CLI caller's anonymous pipes open.
use std::io;
use windows_sys::Win32::{
    Foundation::{HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation},
    Storage::FileSystem::{FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType},
    System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
};

/// Clear only inheritance on this process's redirected standard handles.
/// This does not close or replace them. Rust's Command duplicates the
/// explicitly requested Stdio handles for the intended child.
pub(crate) fn protect() -> io::Result<()> {
    for selector in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: selectors are documented standard handle identifiers.
        let handle = unsafe { GetStdHandle(selector) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            continue;
        }
        // SAFETY: the live standard handle is borrowed, not owned.
        let kind = unsafe { GetFileType(handle) };
        if !matches!(kind, FILE_TYPE_PIPE | FILE_TYPE_DISK) {
            continue;
        }
        // SAFETY: only this process's handle inheritance flag is changed;
        // I/O access and the underlying object are unchanged.
        if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
