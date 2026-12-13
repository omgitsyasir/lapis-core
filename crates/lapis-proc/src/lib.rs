//! What needs `unsafe`: suspending and resuming one process, on Windows and Linux, and on
//! Windows making a named pipe that only the current user can open.
//!
//! A process is named by its PID and start mark, and the mark is checked on a handle to the
//! very process that is then acted on, so a reused PID is never touched. The mark is the one
//! `lapis-launch` records: `sysinfo`'s start time on Windows, [`linux_start_mark`] on Linux.

use std::io;

#[cfg(any(target_os = "linux", test))]
mod proc_stat;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as platform;

#[cfg(windows)]
#[allow(unsafe_code)]
mod pipe;
#[cfg(windows)]
pub use pipe::{create_user_pipe, pipe_trustees};

#[cfg(windows)]
#[allow(unsafe_code)]
mod windows;
#[cfg(windows)]
use windows as platform;

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::{Action, ProcError};

    pub(crate) fn signal(_pid: u32, _mark: u64, _action: Action) -> Result<(), ProcError> {
        Err(ProcError::Unsupported)
    }
}

/// Whether [`suspend`] and [`resume`] work on this platform.
pub const SUPPORTED: bool = cfg!(any(windows, target_os = "linux"));

#[derive(Debug, thiserror::Error)]
pub enum ProcError {
    #[error("suspending processes is not supported here")]
    Unsupported,

    #[error("the process is gone")]
    Gone,

    #[error("the PID now belongs to another process")]
    WrongProcess,

    #[error(transparent)]
    Os(#[from] io::Error),
}

#[derive(Debug, Clone, Copy)]
enum Action {
    Suspend,
    Resume,
}

/// Freezes the process `pid` with the start mark `mark`. Windows counts suspensions, so each
/// call needs its own [`resume`].
pub fn suspend(pid: u32, mark: u64) -> Result<(), ProcError> {
    signal(pid, mark, Action::Suspend)
}

/// Lets a suspended process run again.
pub fn resume(pid: u32, mark: u64) -> Result<(), ProcError> {
    signal(pid, mark, Action::Resume)
}

fn signal(pid: u32, mark: u64, action: Action) -> Result<(), ProcError> {
    if !SUPPORTED {
        return Err(ProcError::Unsupported);
    }
    if pid == 0 {
        return Err(ProcError::Gone);
    }
    platform::signal(pid, mark, action)
}

/// The start mark of the Linux process `pid`; `None` when its `stat` can't be read.
#[cfg(target_os = "linux")]
pub fn linux_start_mark(pid: u32) -> Option<u64> {
    proc_stat::start_mark(std::path::Path::new("/proc"), pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_zero_names_no_process() {
        for result in [suspend(0, 0), resume(0, 0)] {
            assert!(
                matches!(result, Err(ProcError::Gone | ProcError::Unsupported)),
                "{result:?}"
            );
        }
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn a_wrong_mark_or_a_missing_process_is_refused() {
        // Resuming a process that isn't suspended would be harmless even if it got through.
        let own = resume(std::process::id(), 1);
        assert!(matches!(own, Err(ProcError::WrongProcess)), "{own:?}");
        let missing = resume(u32::MAX - 7, 1);
        assert!(matches!(missing, Err(ProcError::Gone)), "{missing:?}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_pid_that_now_names_a_thread_is_another_process() {
        let (ids, id) = std::sync::mpsc::channel();
        let (done, wait) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            // Links to `<pid>/task/<tid>`.
            let own = std::fs::read_link("/proc/thread-self").unwrap();
            let tid: u32 = own.file_name().unwrap().to_str().unwrap().parse().unwrap();
            ids.send(tid).unwrap();
            let _ = wait.recv();
        });
        let result = resume(id.recv().unwrap(), 1);
        drop(done);
        thread.join().unwrap();
        assert!(matches!(result, Err(ProcError::WrongProcess)), "{result:?}");
    }
}
