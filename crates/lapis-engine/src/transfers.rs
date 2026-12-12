//! Installing games.

use lapis_domain::TransferJob;
use uuid::Uuid;

use crate::{EnqueueResult, LapisEngine, Result, TransferRequestDto};

impl LapisEngine {
    /// Queues the game's files; a game with an active job keeps that one.
    pub async fn enqueue(&self, request: TransferRequestDto) -> Result<EnqueueResult> {
        self.run(|inner| async move { Ok(inner.transfers.enqueue(request.into()).await?.into()) })
            .await
    }

    pub async fn pause(&self, id: Uuid) -> Result<TransferJob> {
        self.run(|inner| async move { Ok(inner.transfers.pause(id).await?) })
            .await
    }

    pub async fn resume(&self, id: Uuid) -> Result<TransferJob> {
        self.run(|inner| async move { Ok(inner.transfers.resume(id).await?) })
            .await
    }

    pub async fn cancel(&self, id: Uuid) -> Result<TransferJob> {
        self.run(|inner| async move { Ok(inner.transfers.cancel(id).await?) })
            .await
    }

    /// Removes the job and what it staged; a finished install stays.
    pub async fn discard(&self, id: Uuid) -> Result<()> {
        self.run(|inner| async move { Ok(inner.transfers.discard(id).await?) })
            .await
    }

    pub async fn job(&self, id: Uuid) -> Result<Option<TransferJob>> {
        self.run(|inner| async move { Ok(inner.transfers.job(id).await?) })
            .await
    }

    /// The newest first.
    pub async fn jobs(&self, limit: u32) -> Result<Vec<TransferJob>> {
        self.run(|inner| async move { Ok(inner.transfers.jobs(limit).await?) })
            .await
    }
}

#[cfg(test)]
#[path = "transfers_tests.rs"]
mod tests;
