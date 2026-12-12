//! Freezing a process and its descendants one by one, from the root down, so that whatever
//! is frozen can start nothing more behind the search.

use std::io;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::kill_tree::descendants;
use crate::liveness::live_mark;
use crate::{ProcessMark, SuspendJournal};

/// A tree still growing after this many searches, or this large, is given up on.
const MAX_ROUNDS: usize = 16;
const MAX_PROCESSES: usize = 4096;

/// See [`crate::ProcessRunner::suspend_tree`].
pub(crate) fn suspend_tree(
    pid: u32,
    mark: u64,
    journal: &mut SuspendJournal<'_>,
) -> io::Result<()> {
    if !lapis_proc::SUPPORTED {
        return Err(io::ErrorKind::Unsupported.into());
    }
    if pid == 0 || pid == std::process::id() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("process {pid} must not be suspended"),
        ));
    }
    let mut frozen = Vec::new();
    let result = freeze(ProcessMark { pid, mark }, journal, &mut frozen);
    if result.is_err() {
        let mut left: Vec<ProcessMark> = frozen
            .into_iter()
            .rev()
            .filter(|&process| release(process).is_err())
            .collect();
        left.reverse();
        // The first failure is the one to report.
        let _ = journal(&left);
    }
    result
}

/// Adds to `frozen` each process as it freezes it.
fn freeze(
    root: ProcessMark,
    journal: &mut SuspendJournal<'_>,
    frozen: &mut Vec<ProcessMark>,
) -> io::Result<()> {
    journal(&[root])?;
    match lapis_proc::suspend(root.pid, root.mark) {
        Ok(()) => frozen.push(root),
        Err(error) => return Err(failure(error)),
    }
    for round in 0.. {
        let batch = unfrozen(frozen);
        if batch.is_empty() {
            break;
        }
        if round == MAX_ROUNDS || frozen.len() + batch.len() > MAX_PROCESSES {
            return Err(io::Error::other("the game keeps starting processes"));
        }
        journal(&[frozen.as_slice(), &batch].concat())?;
        for process in batch {
            match lapis_proc::suspend(process.pid, process.mark) {
                Ok(()) => frozen.push(process),
                // Gone, or its PID reused: the next search shows what is there now.
                Err(lapis_proc::ProcError::Gone | lapis_proc::ProcError::WrongProcess) => {}
                Err(error) => return Err(failure(error)),
            }
        }
    }
    Ok(())
}

/// The live descendants of `frozen` that aren't among it, parents first.
fn unfrozen(frozen: &[ProcessMark]) -> Vec<ProcessMark> {
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let processes = system.processes();
    let roots: Vec<_> = frozen
        .iter()
        .filter_map(|f| {
            let process = processes.get(&Pid::from_u32(f.pid))?;
            (live_mark(process) == Some(f.mark)).then_some(process)
        })
        .collect();
    let known = roots.len();
    let own = std::process::id();
    descendants(processes, roots, |p| {
        p.pid().as_u32() != own && live_mark(p).is_some()
    })
    .into_iter()
    .skip(known)
    .filter_map(|p| {
        let pid = p.pid().as_u32();
        live_mark(p).map(|mark| ProcessMark { pid, mark })
    })
    .filter(|process| !frozen.contains(process))
    .collect()
}

/// See [`crate::ProcessRunner::resume_tree`]. Children go first.
pub(crate) fn resume_tree(processes: &[ProcessMark]) -> io::Result<()> {
    let mut first = Ok(());
    for &process in processes.iter().rev() {
        let resumed = release(process);
        first = first.and(resumed);
    }
    first
}

/// A process that is gone needs no resuming.
fn release(process: ProcessMark) -> io::Result<()> {
    use lapis_proc::ProcError::{Gone, WrongProcess};

    match lapis_proc::resume(process.pid, process.mark) {
        Ok(()) | Err(Gone | WrongProcess) => Ok(()),
        Err(error) => Err(failure(error)),
    }
}

fn failure(error: lapis_proc::ProcError) -> io::Error {
    use lapis_proc::ProcError;

    match error {
        ProcError::Unsupported => io::ErrorKind::Unsupported.into(),
        ProcError::Gone | ProcError::WrongProcess => {
            io::Error::new(io::ErrorKind::NotFound, error.to_string())
        }
        ProcError::Os(error) => error,
    }
}

#[cfg(test)]
#[cfg(any(windows, target_os = "linux"))]
#[path = "suspend_tree_tests.rs"]
mod tests;
