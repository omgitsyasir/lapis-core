//! A package that is replaced while its process runs: the process stops first and, once the
//! package is in place (or the replace failed), starts again as the start rules say.

use std::sync::Arc;

use lapis_extensions::DaemonState;

use crate::engine::Inner;
use crate::{remote_open, services};

/// What ran for the extension when its package was about to be replaced.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Held {
    remote: bool,
    service: bool,
}

/// Stops the processes of extension `id`, of whichever kind.
pub(crate) async fn suspend(inner: &Arc<Inner>, id: &str) -> Held {
    let live = |state: DaemonState| state != DaemonState::Stopped;
    let held = Held {
        remote: inner.remotes.daemon(id).is_some_and(|d| live(d.state())),
        service: inner.services.daemon(id).is_some_and(|d| live(d.state())),
    };
    if held.remote {
        remote_open::stop_extension(inner, id).await;
    }
    if held.service {
        services::stop_extension(inner, id).await;
    }
    held
}

/// Starts again what `held` stopped: a `Remote` with instances; a `Service` that starts at
/// open or had been started by a call. Whatever may not run now stays down.
pub(crate) async fn resume(inner: &Arc<Inner>, id: &str, held: Held) {
    if held.remote {
        let _ = remote_open::start_extension(inner, id).await;
    }
    if held.service {
        let _ = services::ensure_running(inner, id).await;
    }
}
