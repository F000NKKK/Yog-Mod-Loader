use crate::Connection;
use std::{ffi::c_void, io, mem::size_of, ptr};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_PIPE_BUSY, HANDLE, LocalFree},
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

struct Token(HANDLE);
impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: the handle was obtained from OpenProcessToken.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

struct LocalAllocation(*mut c_void);
impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: conversion APIs allocate using LocalAlloc; LocalFree owns it.
        unsafe {
            LocalFree(self.0);
        }
    }
}

/// Build a protected DACL granting the current user exclusive full access.
fn security_descriptor() -> io::Result<LocalAllocation> {
    let mut handle = ptr::null_mut();
    // SAFETY: output handle is writable; current process pseudohandle is valid.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = Token(handle);
    let mut size = 0u32;
    // SAFETY: this is the documented size query; the output length is writable.
    unsafe {
        GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut size);
    }
    if size < size_of::<TOKEN_USER>() as u32 {
        return Err(io::Error::other("worker token has no user SID"));
    }
    // usize alignment suffices for TOKEN_USER and its embedded SID pointer.
    let mut storage = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
    // SAFETY: allocated storage has at least size bytes and is suitably aligned.
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            storage.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful TokenUser query populated this aligned record.
    let user = unsafe { &*storage.as_ptr().cast::<TOKEN_USER>() };
    let mut sid = ptr::null_mut();
    // SAFETY: SID is valid while storage is alive; output pointer is writable.
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _sid_allocation = LocalAllocation(sid.cast());
    // SAFETY: the API returns a NUL-terminated UTF-16 buffer owned by LocalAlloc.
    let len = unsafe { (0..).take_while(|i| *sid.add(*i) != 0).count() };
    let sid = String::from_utf16(unsafe { std::slice::from_raw_parts(sid, len) })
        .map_err(io::Error::other)?;
    let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid})")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut descriptor = ptr::null_mut();
    // SAFETY: SDDL is NUL terminated, descriptor output is writable.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(LocalAllocation(descriptor))
}

fn local_name(endpoint: &str) -> io::Result<()> {
    if !endpoint.starts_with(r"\\.\pipe\yog-") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "worker endpoint must be a local Yog named pipe",
        ));
    }
    Ok(())
}

fn instance(endpoint: &str, first: bool) -> io::Result<NamedPipeServer> {
    let descriptor = security_descriptor()?;
    let mut attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    // SAFETY: attrs points to a valid initialized security descriptor for the
    // duration of creation; the system copies the descriptor into the pipe.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(
                endpoint,
                (&mut attrs as *mut SECURITY_ATTRIBUTES).cast(),
            )
    }
}

pub(super) struct Listener {
    endpoint: String,
    pending: NamedPipeServer,
}

impl Listener {
    pub(super) fn bind(endpoint: &str) -> io::Result<Self> {
        local_name(endpoint)?;
        Ok(Self {
            endpoint: endpoint.into(),
            pending: instance(endpoint, true)?,
        })
    }

    pub(super) async fn accept(&mut self) -> io::Result<Connection> {
        self.pending.connect().await?;
        let next = instance(&self.endpoint, false)?;
        Ok(Box::new(std::mem::replace(&mut self.pending, next)))
    }
}

pub(super) async fn connect(endpoint: &str) -> io::Result<Connection> {
    local_name(endpoint)?;
    // The listener creates the next pipe instance immediately after accept.
    // Concurrent clients can briefly see every instance busy. Retry only
    // opening the channel, before any request has been written.
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        loop {
            match ClientOptions::new().open(endpoint) {
                Ok(client) => return Ok(Box::new(client) as Connection),
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                Err(e) => return Err(e),
            }
        }
    })
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "local pipe is busy"))?
}
