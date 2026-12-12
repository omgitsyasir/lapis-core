//! `NtSuspendProcess` and `NtResumeProcess` on a handle whose creation time has been checked.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, NTSTATUS,
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SUSPEND_RESUME,
};

use crate::{Action, ProcError};

const STATUS_PROCESS_IS_TERMINATING: NTSTATUS = 0xC000_010A_u32 as NTSTATUS;

// SAFETY: these are the signatures `ntdll` exports. Each takes one process handle and
// returns a status; neither reads or writes memory of the caller.
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> NTSTATUS;
    fn NtResumeProcess(process: HANDLE) -> NTSTATUS;
}

pub(crate) fn signal(pid: u32, mark: u64, action: Action) -> Result<(), ProcError> {
    // Identity first, with the weakest right: a reused PID may name a process that refuses to
    // be suspended. The open handle keeps the PID from being reused until the end.
    let identity = match open(pid, PROCESS_QUERY_LIMITED_INFORMATION) {
        // What can't even be read is not a process this engine can have frozen, unless it
        // has fewer rights now than then, and then it can't resume it anyway.
        Err(ProcError::Os(error))
            if matches!(action, Action::Resume) && is(&error, ERROR_ACCESS_DENIED) =>
        {
            return Err(ProcError::WrongProcess);
        }
        opened => opened?,
    };
    check(&identity, mark)?;
    let process = open(
        pid,
        PROCESS_SUSPEND_RESUME | PROCESS_QUERY_LIMITED_INFORMATION,
    )?;
    // The handle keeps naming this process, so what is checked here is what is acted on.
    check(&process, mark)?;
    let handle: HANDLE = process.as_raw_handle();
    // SAFETY: `handle` is open for as long as `process` lives and has the right to suspend.
    let status = unsafe {
        match action {
            Action::Suspend => NtSuspendProcess(handle),
            Action::Resume => NtResumeProcess(handle),
        }
    };
    match status {
        STATUS_PROCESS_IS_TERMINATING => Err(ProcError::Gone),
        status if status < 0 => Err(ProcError::Os(io::Error::other(format!(
            "process {pid}: status {status:#010x}"
        )))),
        _ => Ok(()),
    }
}

fn check(process: &OwnedHandle, mark: u64) -> Result<(), ProcError> {
    if start_time(process)? == mark {
        Ok(())
    } else {
        Err(ProcError::WrongProcess)
    }
}

fn is(error: &io::Error, code: u32) -> bool {
    error.raw_os_error() == i32::try_from(code).ok()
}

fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Result<OwnedHandle, ProcError> {
    // SAFETY: takes no pointers; a failure is reported by a null handle.
    let handle = unsafe { OpenProcess(access, 0, pid) };
    if handle.is_null() {
        let error = io::Error::last_os_error();
        // What Windows answers for a PID no process has.
        return Err(if is(&error, ERROR_INVALID_PARAMETER) {
            ProcError::Gone
        } else {
            ProcError::Os(error)
        });
    }
    // SAFETY: a new, valid handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// The creation time as `sysinfo` reports it: seconds since the Unix epoch.
fn start_time(process: &OwnedHandle) -> Result<u64, ProcError> {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: the handle is open with the right to query, and the four pointers are to
    // distinct locals that outlive the call.
    let ok = unsafe {
        GetProcessTimes(
            process.as_raw_handle(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    };
    if ok == 0 {
        return Err(ProcError::Os(io::Error::last_os_error()));
    }
    let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    Ok((ticks / 10_000_000).saturating_sub(11_644_473_600))
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

    use super::*;

    fn reported(pid: u32) -> u64 {
        let id = Pid::from_u32(pid);
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[id]),
            true,
            ProcessRefreshKind::nothing(),
        );
        system.process(id).unwrap().start_time()
    }

    fn converted(pid: u32) -> u64 {
        start_time(&open(pid, PROCESS_QUERY_LIMITED_INFORMATION).unwrap()).unwrap()
    }

    #[test]
    fn the_start_mark_is_the_start_time_sysinfo_reports() {
        let own = std::process::id();
        assert_eq!(converted(own), reported(own));

        let mut child = Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let marks = (converted(child.id()), reported(child.id()));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(marks.0, marks.1);
    }

    #[test]
    fn resuming_any_process_with_another_mark_is_never_an_error_of_the_system() {
        // Covers those that refuse to be suspended or even read. No mark is 1, so nothing
        // is signalled.
        let mut system = System::new();
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        for pid in system.processes().keys().map(|pid| pid.as_u32()).chain([4]) {
            let result = crate::resume(pid, 1);
            assert!(
                matches!(result, Err(ProcError::Gone | ProcError::WrongProcess)),
                "{pid}: {result:?}"
            );
        }
    }
}
