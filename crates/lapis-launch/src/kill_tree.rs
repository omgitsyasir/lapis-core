//! Killing a process and its descendants. Found through parent links, not a job object or
//! process group: either would tie the game's life to the engine's.

use std::collections::{HashMap, HashSet};
use std::io;

use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::liveness;

/// Descendants go first, so that none is re-parented out of reach. Fails only when `pid`
/// itself is still running and can't be killed.
pub(crate) fn kill_tree(pid: u32) -> io::Result<()> {
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let processes = system.processes();
    let Some(root) = processes.get(&Pid::from_u32(pid)) else {
        return Ok(());
    };

    let tree = descendants(processes, vec![root], |_| true);

    for process in tree.iter().skip(1).rev() {
        process.kill();
    }
    if !root.kill() && liveness::start_mark(pid).is_some() {
        return Err(io::Error::other(format!(
            "process {pid} could not be killed"
        )));
    }
    Ok(())
}

/// `roots` followed by their descendants, breadth first, so every process comes after its
/// parent. A descendant that `keep` turns down is left out, with all it started.
pub(crate) fn descendants<'a>(
    processes: &'a HashMap<Pid, Process>,
    roots: Vec<&'a Process>,
    keep: impl Fn(&Process) -> bool,
) -> Vec<&'a Process> {
    let mut seen: HashSet<Pid> = roots.iter().map(|p| p.pid()).collect();
    let mut tree = roots;
    let mut next = 0;
    while let Some(&parent) = tree.get(next) {
        next += 1;
        for process in processes.values() {
            // A child older than its parent names an earlier process that had that PID.
            if process.thread_kind().is_none()
                && process.parent() == Some(parent.pid())
                && process.start_time() >= parent.start_time()
                && !seen.contains(&process.pid())
                && keep(process)
            {
                seen.insert(process.pid());
                tree.push(process);
            }
        }
    }
    tree
}

#[cfg(test)]
#[path = "kill_tree_tests.rs"]
mod tests;
