//! Signals sent through a pidfd, which stays bound to one process whatever happens to its
//! PID afterwards.

use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};

use crate::{Action, ProcError};

pub(crate) fn signal(pid: u32, mark: u64, action: Action) -> Result<(), ProcError> {
    let pid_of = i32::try_from(pid).ok().and_then(Pid::from_raw);
    let pid_of = pid_of.ok_or(ProcError::Gone)?;
    let pidfd = pidfd_open(pid_of, PidfdFlags::empty()).map_err(|error| match error {
        // The PID now names a thread of some process, which is not what was marked.
        Errno::INVAL | Errno::NOENT => ProcError::WrongProcess,
        other => failure(other),
    })?;
    // Read after the pidfd is open: a match means the pidfd names the marked process.
    match crate::linux_start_mark(pid) {
        Some(found) if found == mark => {}
        Some(_) => return Err(ProcError::WrongProcess),
        None => return Err(ProcError::Gone),
    }
    let signal = match action {
        Action::Suspend => Signal::STOP,
        Action::Resume => Signal::CONT,
    };
    pidfd_send_signal(&pidfd, signal).map_err(failure)
}

fn failure(error: Errno) -> ProcError {
    match error {
        Errno::SRCH => ProcError::Gone,
        Errno::NOSYS => ProcError::Unsupported,
        other => ProcError::Os(other.into()),
    }
}
