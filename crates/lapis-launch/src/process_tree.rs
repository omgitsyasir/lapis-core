//! Listing a process and its descendants, for a run's `runPidsChanged`. Found through parent
//! links like [`crate::kill_tree`].

use std::io;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::kill_tree::descendants;
use crate::liveness::live_mark;

/// A tree larger than this is cut.
const MAX_PROCESSES: usize = 4096;

/// See [`crate::ProcessRunner::tree_pids`]: the root first, then its live descendants parents
/// before children, this process left out, at most 4096. One look at the process table.
pub(crate) fn tree_pids(pid: u32, mark: Option<u64>) -> io::Result<Vec<u32>> {
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let processes = system.processes();
    let root = processes
        .get(&Pid::from_u32(pid))
        .filter(|root| live_mark(root).is_some_and(|actual| mark.is_none_or(|m| m == actual)))
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    let own = std::process::id();
    let tree = descendants(processes, vec![root], |p| live_mark(p).is_some());
    Ok(tree
        .into_iter()
        .map(|process| process.pid().as_u32())
        .filter(|&found| found != own || found == pid)
        .take(MAX_PROCESSES)
        .collect())
}

#[cfg(all(test, any(windows, target_os = "linux")))]
#[path = "process_tree_tests.rs"]
mod tests;
