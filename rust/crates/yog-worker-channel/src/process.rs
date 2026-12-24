//! Own the OS containment boundary of a worker or its job. A Windows Job
//! Object is closed on owner exit; on Unix a fresh process group is used.
use std::{
    io,
    ops::{Deref, DerefMut},
};
use tokio::process::{Child, Command};

/// Child with an OS-specific containment object. Callers must signal a gated
/// trusted executable only after this constructor returns if it may spawn
/// descendants immediately on startup.
pub struct ManagedChild {
    child: Child,
    #[cfg(windows)]
    job: windows::Job,
}

impl ManagedChild {
    /// Spawn and establish ownership before returning to the caller.
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        command.kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(windows)]
        let job = windows::Job::new()?;
        #[allow(unused_mut)]
        let mut child = command.spawn()?;
        #[cfg(windows)]
        if let Err(error) = job.assign(&child) {
            let _ = child.start_kill();
            return Err(error);
        }
        Ok(Self {
            child,
            #[cfg(windows)]
            job,
        })
    }

    /// Stop the contained tree, then reap the immediate child.
    pub async fn stop(&mut self) -> io::Result<()> {
        #[cfg(unix)]
        self.kill_group()?;
        #[cfg(windows)]
        self.job.terminate()?;
        self.child.wait().await?;
        Ok(())
    }

    #[cfg(unix)]
    fn kill_group(&self) -> io::Result<()> {
        if let Some(pid) = self.child.id() {
            let group = i32::try_from(pid).map_err(io::Error::other)?;
            // SAFETY: this is the positive PID of our own still-unreaped
            // child, made the leader of a fresh group on spawn.
            if unsafe { libc::kill(-group, libc::SIGKILL) } == -1 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(libc::ESRCH) {
                    return Err(error);
                }
            }
        }
        Ok(())
    }
}

impl Deref for ManagedChild {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.child
    }
}
impl DerefMut for ManagedChild {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}
impl Drop for ManagedChild {
    fn drop(&mut self) {
        #[cfg(unix)]
        let _ = self.kill_group();
        // Windows closes the owned job handle and kills all contained
        // processes, even if the owner itself was terminated unexpectedly.
    }
}

#[cfg(windows)]
mod windows {
    use std::{io, mem::size_of, ptr};
    use tokio::process::Child;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject,
        },
    };

    pub(super) struct Job(HANDLE);
    // SAFETY: a JobObject HANDLE is a kernel object handle usable across
    // threads. All methods operate on the owned handle; Drop closes it once.
    unsafe impl Send for Job {}

    impl Job {
        pub(super) fn new() -> io::Result<Self> {
            // SAFETY: null inputs create an unnamed, non-inheritable job.
            let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Self(handle);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: structure and size are correct, handle is valid.
            if unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }

        pub(super) fn assign(&self, child: &Child) -> io::Result<()> {
            let process = child
                .raw_handle()
                .ok_or_else(|| io::Error::other("worker has already exited"))?;
            // SAFETY: the job and process handles are live and owned.
            if unsafe { AssignProcessToJobObject(self.0, process) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        pub(super) fn terminate(&self) -> io::Result<()> {
            // SAFETY: job handle is owned and remains valid.
            if unsafe { TerminateJobObject(self.0, 130) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: each job owns exactly one handle. Closing the final
            // handle enforces JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
