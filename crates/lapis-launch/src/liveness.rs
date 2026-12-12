//! Whether a recorded process is still the one running.

use chrono::{DateTime, TimeDelta, Utc};
use lapis_domain::PlaySession;
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

/// Tells the live process `pid` from any other that has had that PID. It is only good for
/// comparing: what it counts differs between platforms. `None` when the process isn't running.
pub(crate) fn start_mark(pid: u32) -> Option<u64> {
    look_up(pid, live_mark)
}

/// Whether the game of an open session is still running.
pub(crate) fn session_alive(session: &PlaySession) -> bool {
    let Some(pid) = session.pid else {
        return false;
    };
    match session.process_started {
        Some(mark) => is_alive(pid, Some(mark)),
        None => look_up(pid, |p| live_mark(p).map(|_| p.start_time())).is_some_and(|started| {
            unmarked_alive(started, session.started_at, System::boot_time())
        }),
    }
}

/// Whether a process that is running can be that of a session with no start mark: one that
/// started well after the session did, or a restart since, means the PID was reused.
/// `process_started` and `boot` count seconds since 1970, and a `boot` of 0 is unknown.
fn unmarked_alive(process_started: u64, session_started: DateTime<Utc>, boot: u64) -> bool {
    let time = |seconds| {
        let seconds = i64::try_from(seconds).ok()?;
        DateTime::from_timestamp(seconds, 0)
    };
    let latest = session_started + TimeDelta::seconds(60);
    let reused = time(process_started).is_some_and(|started| started > latest);
    let restarted = boot > 0 && time(boot).is_some_and(|boot| boot > session_started);
    !reused && !restarted
}

fn look_up<T>(pid: u32, read: impl FnOnce(&Process) -> Option<T>) -> Option<T> {
    let id = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[id]),
        true,
        ProcessRefreshKind::nothing(),
    );
    read(system.process(id)?)
}

/// [`start_mark`] of a process already looked up.
pub(crate) fn live_mark(process: &Process) -> Option<u64> {
    let gone = matches!(
        process.status(),
        ProcessStatus::Zombie | ProcessStatus::Dead
    );
    if gone { None } else { mark_of(process) }
}

/// `sysinfo`'s start time moves with the wall clock here, see [`lapis_proc`].
#[cfg(target_os = "linux")]
fn mark_of(process: &Process) -> Option<u64> {
    lapis_proc::linux_start_mark(process.pid().as_u32())
}

/// Elsewhere the start time is fixed when the process is created.
#[cfg(not(target_os = "linux"))]
fn mark_of(process: &Process) -> Option<u64> {
    Some(process.start_time())
}

/// A different mark means the PID has been reused.
pub(crate) fn is_alive(pid: u32, recorded: Option<u64>) -> bool {
    start_mark(pid).is_some_and(|actual| recorded.is_none_or(|recorded| recorded == actual))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unmarked_process_is_dead_when_it_or_the_host_started_later() {
        let session = DateTime::from_timestamp(10_000, 0).unwrap();
        for (started, boot, alive) in [
            (9_000, 100, true),
            (10_060, 100, true),
            (10_061, 100, false),
            (9_000, 10_001, false),
            (9_000, 10_000, true),
            (9_000, 0, true),
        ] {
            let found = unmarked_alive(started, session, boot);
            assert_eq!(found, alive, "{started} {boot}");
        }
    }
}
