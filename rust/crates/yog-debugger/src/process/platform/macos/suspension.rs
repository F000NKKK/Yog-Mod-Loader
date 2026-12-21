//! One debugger-owned thread suspension. New macOS systems hand back an
//! individually owned suspension token; the matching resume consumes it.
//! Older supported macOS systems (including the macOS 15 CI target) only
//! export the original suspend/resume pair. Never mix the two protocols.

use std::io::Write as _;
use std::sync::OnceLock;

use mach2::kern_return::{KERN_SUCCESS, kern_return_t};
use mach2::mach_port::mach_port_mod_refs;
use mach2::mach_types::{thread_act_t, thread_read_t};
use mach2::message::{MACH_SEND_INTERRUPTED, MACH_SEND_INVALID_DEST, MACH_SEND_TIMED_OUT};
use mach2::port::{MACH_PORT_DEAD, MACH_PORT_NULL, MACH_PORT_RIGHT_SEND, mach_port_t};

use super::sys::{check, release, this_task};
use crate::process::target::OsError;

type SuspendToken = unsafe extern "C" fn(thread_read_t, *mut mach_port_t) -> kern_return_t;
type Resume = unsafe extern "C" fn(mach_port_t) -> kern_return_t;

#[derive(Clone, Copy)]
enum Api {
    Token {
        suspend: SuspendToken,
        resume: Resume,
    },
    Legacy {
        suspend: Resume,
        resume: Resume,
    },
}

/// The newer functions are not on every supported macOS installation. Resolve
/// a complete pair once instead of unconditionally linking a new SDK symbol.
fn api() -> Option<Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    *API.get_or_init(|| {
        // SAFETY: libSystem is loaded for the process's lifetime. Each C symbol
        // is converted only after a non-null result, with its published ABI.
        unsafe {
            let suspend = libc::dlsym(libc::RTLD_DEFAULT, c"thread_suspend2".as_ptr());
            let resume = libc::dlsym(libc::RTLD_DEFAULT, c"thread_resume2".as_ptr());
            if !suspend.is_null() && !resume.is_null() {
                return Some(Api::Token {
                    suspend: std::mem::transmute::<*mut libc::c_void, SuspendToken>(suspend),
                    resume: std::mem::transmute::<*mut libc::c_void, Resume>(resume),
                });
            }
            // Legacy ABI compatibility only when the token pair is unavailable.
            let suspend = libc::dlsym(libc::RTLD_DEFAULT, c"thread_suspend".as_ptr());
            let resume = libc::dlsym(libc::RTLD_DEFAULT, c"thread_resume".as_ptr());
            if suspend.is_null() || resume.is_null() {
                return None;
            }
            Some(Api::Legacy {
                suspend: std::mem::transmute::<*mut libc::c_void, Resume>(suspend),
                resume: std::mem::transmute::<*mut libc::c_void, Resume>(resume),
            })
        }
    })
}

enum Held {
    Token {
        port: mach_port_t,
        resume: Resume,
    },
    Legacy {
        thread: thread_act_t,
        resume: Resume,
    },
}

/// Exactly one owned stop. No copying or cloning an active suspension.
pub(super) struct ThreadHold {
    held: Option<Held>,
    release: fn(mach_port_t),
}

impl ThreadHold {
    pub(super) fn acquire(thread: thread_act_t) -> Result<Self, OsError> {
        let api = api().ok_or_else(|| OsError {
            what: "stopping a thread",
            message: "neither complete Mach suspension API is available".into(),
            gone: false,
            denied: false,
        })?;
        let held = match api {
            Api::Token { suspend, resume } => {
                let mut token = MACH_PORT_NULL;
                // SAFETY: thread is a live right held by Process, and token
                // points to writable storage for the returned send right.
                check("stopping a thread", unsafe { suspend(thread, &mut token) })?;
                if token == MACH_PORT_NULL || token == MACH_PORT_DEAD {
                    return Err(OsError {
                        what: "stopping a thread",
                        message: "Mach returned no live suspension token".into(),
                        gone: true,
                        denied: false,
                    });
                }
                Held::Token {
                    port: token,
                    resume,
                }
            }
            Api::Legacy { suspend, resume } => {
                // Take a separate send reference so Drop can balance our own
                // suspend even if Process forgets or releases its thread port.
                // SAFETY: thread is a send right in this task's IPC space.
                check("retaining a stopped thread", unsafe {
                    mach_port_mod_refs(this_task(), thread, MACH_PORT_RIGHT_SEND, 1)
                })?;
                // SAFETY: the retained thread right is valid for this call.
                if let Err(error) = check("stopping a thread", unsafe { suspend(thread) }) {
                    release(thread);
                    return Err(error);
                }
                Held::Legacy { thread, resume }
            }
        };
        Ok(Self {
            held: Some(held),
            release,
        })
    }

    pub(super) fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub(super) fn resume(&mut self) -> Result<(), OsError> {
        let Some(held) = self.held.take() else {
            return Ok(());
        };
        match held {
            Held::Token { port, resume } => {
                // SAFETY: the token is owned and being moved exactly once.
                let kr = unsafe { resume(port) };
                match kr {
                    // These Mach transport errors mean the send was not
                    // completed. Retain the right for a retry, but avoid ever
                    // retrying a token that was moved to the kernel.
                    MACH_SEND_TIMED_OUT | MACH_SEND_INTERRUPTED => {
                        self.held = Some(Held::Token { port, resume });
                    }
                    MACH_SEND_INVALID_DEST => (self.release)(port),
                    _ => {}
                }
                // Kernel replies (including failures) or ambiguous receive
                // errors must not use/deallocate the transferred name again.
                check("resuming a thread", kr)
            }
            Held::Legacy { thread, resume } => {
                // SAFETY: the separate send right belongs to this hold.
                let kr = unsafe { resume(thread) };
                let result = check("resuming a thread", kr);
                if kr == KERN_SUCCESS || result.as_ref().is_err_and(|e| e.gone) {
                    (self.release)(thread);
                } else {
                    // Legacy resume does not move a right. Keep our stop
                    // recorded on a recoverable failure, for detach/Drop.
                    self.held = Some(Held::Legacy { thread, resume });
                }
                result
            }
        }
    }
}

impl Drop for ThreadHold {
    fn drop(&mut self) {
        if let Err(error) = self.resume()
            && !error.gone
        {
            // Drop cannot report an error to its caller. Do not panic on a
            // closed stderr, especially while already unwinding.
            let _ = writeln!(
                std::io::stderr(),
                "[yog-debugger] releasing a suspended thread: {error}"
            );
        }
        // Best effort: do not leak a still-owned unsent token/send reference
        // if even the final resume failed. A moved token is never here.
        if let Some(held) = self.held.take() {
            match held {
                Held::Token { port, .. } => (self.release)(port),
                Held::Legacy { thread, .. } => (self.release)(thread),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mach2::kern_return::{KERN_FAILURE, KERN_TERMINATED};
    use std::cell::RefCell;
    use std::collections::VecDeque;

    #[derive(Default)]
    struct Calls {
        returns: VecDeque<kern_return_t>,
        resumed: Vec<mach_port_t>,
        released: Vec<mach_port_t>,
    }

    thread_local! {
        static CALLS: RefCell<Calls> = RefCell::new(Calls::default());
    }

    unsafe extern "C" fn fake_resume(port: mach_port_t) -> kern_return_t {
        CALLS.with(|calls| {
            let mut calls = calls.borrow_mut();
            calls.resumed.push(port);
            calls.returns.pop_front().unwrap_or(KERN_SUCCESS)
        })
    }

    fn fake_release(port: mach_port_t) {
        CALLS.with(|calls| calls.borrow_mut().released.push(port));
    }

    fn record(held: Held, returns: &[kern_return_t]) -> ThreadHold {
        CALLS.with(|calls| {
            *calls.borrow_mut() = Calls {
                returns: returns.iter().copied().collect(),
                ..Calls::default()
            };
        });
        ThreadHold {
            held: Some(held),
            release: fake_release,
        }
    }

    fn token(returns: &[kern_return_t]) -> ThreadHold {
        record(
            Held::Token {
                port: 11,
                resume: fake_resume,
            },
            returns,
        )
    }

    fn legacy(returns: &[kern_return_t]) -> ThreadHold {
        record(
            Held::Legacy {
                thread: 22,
                resume: fake_resume,
            },
            returns,
        )
    }

    fn assert_calls(resumed: &[mach_port_t], released: &[mach_port_t]) {
        CALLS.with(|calls| {
            let calls = calls.borrow();
            assert_eq!(calls.resumed, resumed);
            assert_eq!(calls.released, released);
        });
    }

    #[test]
    fn consumed_token_is_never_resumed_or_released_again() {
        let mut hold = token(&[KERN_SUCCESS]);
        hold.resume().unwrap();
        assert!(!hold.is_held());
        hold.resume().unwrap();
        drop(hold);
        assert_calls(&[11], &[]);
    }

    #[test]
    fn consumed_token_kernel_failure_is_reported_without_reusing_the_name() {
        let mut hold = token(&[KERN_FAILURE]);
        assert!(hold.resume().is_err());
        assert!(!hold.is_held());
        drop(hold);
        assert_calls(&[11], &[]);
    }

    #[test]
    fn recoverable_unsent_token_remains_owned_until_resume() {
        let mut hold = token(&[MACH_SEND_INTERRUPTED, KERN_SUCCESS]);
        assert!(hold.resume().is_err());
        assert!(hold.is_held());
        drop(hold);
        assert_calls(&[11, 11], &[]);
    }

    #[test]
    fn missing_token_destination_releases_only_the_unsent_right() {
        let mut hold = token(&[MACH_SEND_INVALID_DEST]);
        assert!(hold.resume().unwrap_err().gone);
        assert!(!hold.is_held());
        drop(hold);
        assert_calls(&[11], &[11]);
    }

    #[test]
    fn dropping_a_live_token_calls_resume_once() {
        drop(token(&[KERN_SUCCESS]));
        assert_calls(&[11], &[]);
    }

    #[test]
    fn legacy_stop_retries_recoverable_failure_then_releases_its_reference() {
        let mut hold = legacy(&[KERN_FAILURE, KERN_SUCCESS]);
        assert!(hold.resume().is_err());
        assert!(hold.is_held());
        drop(hold);
        assert_calls(&[22, 22], &[22]);
    }

    #[test]
    fn legacy_gone_thread_releases_its_reference_without_retry() {
        let mut hold = legacy(&[KERN_TERMINATED]);
        assert!(hold.resume().unwrap_err().gone);
        drop(hold);
        assert_calls(&[22], &[22]);
    }
}
