//! The events of an engine, kept for tests that wait with `run_until`.

use std::sync::{Arc, Mutex};

use crate::LapisEngine;

/// Every event of an engine from now on.
#[derive(Clone, Default)]
pub(crate) struct Recorder(Arc<Mutex<Vec<crate::EngineEvent>>>);

impl Recorder {
    pub(crate) fn new(engine: &LapisEngine) -> Self {
        let recorder = Self::default();
        let (mut events, held) = (engine.subscribe(), Arc::clone(&recorder.0));
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(event) => held.lock().unwrap().push(event),
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(_) => return,
                }
            }
        });
        recorder
    }

    pub(crate) fn all(&self) -> Vec<crate::EngineEvent> {
        self.0.lock().unwrap().clone()
    }

    pub(crate) fn count(&self, wanted: impl Fn(&crate::EngineEvent) -> bool) -> usize {
        self.all().iter().filter(|e| wanted(e)).count()
    }

    /// The states the extension's process went through, in order.
    pub(crate) fn states(&self) -> Vec<crate::DaemonState> {
        let all = self.all();
        let states = all.iter().filter_map(|e| match e {
            crate::EngineEvent::ExtensionProcessChanged { state, .. } => Some(*state),
            _ => None,
        });
        states.collect()
    }

    pub(crate) fn reached(&self, state: crate::DaemonState) -> bool {
        self.states().contains(&state)
    }
}
