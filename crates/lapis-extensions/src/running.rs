//! Which extensions have a sidecar process alive right now, so they aren't removed under it.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::process::{ExitFuture, SidecarPipes, SidecarProcess};

/// Live sidecar processes, counted by lowercased extension id.
#[derive(Debug, Default)]
pub(crate) struct Running(Arc<Mutex<HashMap<String, usize>>>);

fn locked(counts: &Mutex<HashMap<String, usize>>) -> MutexGuard<'_, HashMap<String, usize>> {
    // Every change is a whole count, so a panic leaves the map usable.
    counts.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Running {
    /// Counts `process` for `id` until it is dropped.
    pub fn track(&self, id: &str, process: Box<dyn SidecarProcess>) -> Box<dyn SidecarProcess> {
        let id = id.to_lowercase();
        *locked(&self.0).entry(id.clone()).or_default() += 1;
        Box::new(Tracked {
            process,
            _guard: Guard {
                counts: Arc::clone(&self.0),
                id,
            },
        })
    }

    pub fn is_running(&self, id: &str) -> bool {
        locked(&self.0)
            .get(&id.to_lowercase())
            .is_some_and(|count| *count > 0)
    }
}

#[derive(Debug)]
struct Guard {
    counts: Arc<Mutex<HashMap<String, usize>>>,
    id: String,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut counts = locked(&self.counts);
        if let Some(count) = counts.get_mut(&self.id) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counts.remove(&self.id);
            }
        }
    }
}

/// A sidecar process that is counted while it lives. The process drops (and is killed)
/// before the count goes down.
#[derive(Debug)]
struct Tracked {
    process: Box<dyn SidecarProcess>,
    _guard: Guard,
}

impl SidecarProcess for Tracked {
    fn take_pipes(&mut self) -> Option<SidecarPipes> {
        self.process.take_pipes()
    }

    fn wait(&mut self) -> ExitFuture<'_> {
        self.process.wait()
    }

    fn kill_tree(&mut self) -> io::Result<()> {
        self.process.kill_tree()
    }

    fn wait_tree(&mut self) -> ExitFuture<'_> {
        self.process.wait_tree()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fake_sidecar;

    #[test]
    fn a_process_counts_until_it_is_dropped() {
        let running = Running::default();
        let first = running.track("Ext", Box::new(fake_sidecar().0));
        let second = running.track("ext", Box::new(fake_sidecar().0));
        assert!(running.is_running("EXT"));
        drop(first);
        assert!(running.is_running("ext"));
        drop(second);
        assert!(!running.is_running("ext"));
        assert!(!running.is_running("other"));
    }
}
