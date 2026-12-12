use lapis_domain::TransferJob;
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
// A job is what nearly every event carries.
#[allow(clippy::large_enum_variant)]
pub enum TransferEvent {
    Changed(TransferJob),
    Removed(Uuid),
}

#[derive(Debug, Clone)]
pub(crate) struct Events(broadcast::Sender<TransferEvent>);

impl Events {
    pub fn new() -> Self {
        Self(broadcast::channel(256).0)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TransferEvent> {
        self.0.subscribe()
    }

    // Sending fails only when nobody listens, which is fine.
    pub fn changed(&self, job: &TransferJob) {
        let _ = self.0.send(TransferEvent::Changed(job.clone()));
    }

    pub fn removed(&self, id: Uuid) {
        let _ = self.0.send(TransferEvent::Removed(id));
    }
}
