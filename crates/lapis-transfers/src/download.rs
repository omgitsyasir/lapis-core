//! Running the provider into the staging folder.

use std::path::Path;
use std::time::Duration;

use lapis_domain::{TransferJob, TransferState};
use lapis_store::TransferProgressUpdate;
use tokio::time::{Instant, MissedTickBehavior};

use crate::provider::{
    AcquisitionContext, CancelSignal, Delivery, Progress, ProgressReporter, ProviderError,
};
use crate::registry::Handle;
use crate::worker::{Engine, fail, failure, reset_steps, signalled, stop};
use crate::{Result, paths};

type Acquired = std::result::Result<Delivery, ProviderError>;

/// `true` when the files are in staging and the job goes on; otherwise it has been settled.
pub(crate) async fn run(
    engine: &Engine,
    handle: &mut Handle<'_>,
    job: &mut TransferJob,
) -> Result<bool> {
    let destination = job.destination.clone().unwrap_or_default();
    let destination = Path::new(&destination);
    if job.download_completed() {
        if paths::staging_dir(destination, job.id).is_dir() {
            return Ok(true);
        }
        reset_steps(job);
    }
    let Some(provider) = engine.provider(&job.driver_key).await? else {
        let message = format!("no provider for '{}'", job.driver_key);
        let error = failure("provider.missing", message, true);
        fail(engine, handle, job, error, false).await?;
        return Ok(false);
    };
    let staging = match paths::ensure_staging(destination, job.id) {
        Ok(staging) => staging,
        Err(error) => {
            let error = failure("staging.io", error, true);
            fail(engine, handle, job, error, false).await?;
            return Ok(false);
        }
    };
    let Some(canonical_id) = job.canonical_id.clone() else {
        let error = failure("job.invalid", "the job has no game id", false);
        fail(engine, handle, job, error, false).await?;
        return Ok(false);
    };
    if let Some(step) = job.steps.first_mut() {
        step.state = TransferState::Running;
    }
    engine.save(job, None).await?;

    let progress = ProgressReporter::new(Progress {
        bytes_done: job.bytes_done,
        bytes_total: job.bytes_total,
        log_tail: job.log_tail.clone(),
        driver_state: job.driver_state.clone(),
        ..Progress::default()
    });
    let (cancel_provider, cancel) = CancelSignal::new();
    // Delta hint: only when this job replaces the game's own installed folder in place. The
    // folder is handed over read-only; the provider never writes into it.
    let update = {
        let game_id = job.game_id;
        let destination = job.destination.clone();
        engine
            .blocking(move |store| {
                let Some(game_id) = game_id else {
                    return Ok(None);
                };
                let Some(game) = store.game(game_id)? else {
                    return Ok(None);
                };
                let Some(dir) = game.install_dir.as_ref() else {
                    return Ok(None);
                };
                let updating = destination
                    .as_deref()
                    .is_some_and(|dest| paths::same_dir(Path::new(dest), dir));
                if !updating || !game.is_installed_here() {
                    return Ok(None);
                }
                Ok(Some((dir.clone(), game.version.clone())))
            })
            .await?
    };
    let context = AcquisitionContext {
        job_id: job.id,
        canonical_id,
        title: job.title.clone(),
        staging_dir: staging,
        driver_state: job.driver_state.clone(),
        attempt: job.attempt,
        existing_install_dir: update.as_ref().map(|(dir, _)| dir.clone()),
        installed_version: update.as_ref().and_then(|(_, version)| version.clone()),
        progress: progress.clone(),
        cancel,
    };
    let mut task = tokio::spawn(async move { provider.acquire(context).await });

    let every = engine.config.event_interval.max(Duration::from_millis(1));
    let mut ticker = tokio::time::interval(every);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut seen = 0;
    let mut saved_at = Instant::now();
    let mut unsaved = false;
    let finished = loop {
        tokio::select! {
            result = &mut task => break Some(result),
            _ = ticker.tick() => {
                if apply(job, &progress.snapshot(), &mut seen) {
                    engine.events.changed(job);
                    unsaved = true;
                }
                if unsaved && saved_at.elapsed() >= engine.config.progress_save_interval {
                    if let Err(error) = persist(engine, job).await {
                        // Nothing would watch the provider after this.
                        task.abort();
                        return Err(error);
                    }
                    unsaved = false;
                    saved_at = Instant::now();
                }
            }
            () = signalled(&mut handle.signal) => break None,
        }
    };

    let Some(result) = finished else {
        let signal = *handle.signal.borrow();
        cancel_provider.send_replace(true);
        apply(job, &progress.snapshot(), &mut seen);
        stop(engine, handle, job, signal).await?;
        match tokio::time::timeout(engine.config.cancel_grace, &mut task).await {
            // It finished anyway: keep the delivery, so a resume needn't fetch again.
            Ok(Ok(Ok(delivery))) => {
                apply(job, &progress.snapshot(), &mut seen);
                record(job, delivery);
                engine.save(job, None).await?;
            }
            Ok(_) => {}
            Err(_) => {
                task.abort();
                // Aborting is the expected way for this to end.
                let _ = task.await;
            }
        }
        return Ok(false);
    };

    apply(job, &progress.snapshot(), &mut seen);
    let acquired: Acquired = match result {
        Ok(acquired) => acquired,
        Err(error) => Err(ProviderError {
            code: "provider.panic".to_owned(),
            message: error.to_string(),
            retryable: true,
            action: None,
        }),
    };
    match acquired {
        Ok(delivery) => {
            record(job, delivery);
            engine.save(job, None).await?;
            Ok(true)
        }
        Err(error) => {
            let mut failed = failure(&error.code, &error.message, error.retryable);
            failed.action = error.action;
            fail(engine, handle, job, failed, false).await?;
            Ok(false)
        }
    }
}

/// Copies a new report onto the job. Returns whether there was one.
fn apply(job: &mut TransferJob, progress: &Progress, seen: &mut u64) -> bool {
    if progress.revision == *seen {
        return false;
    }
    *seen = progress.revision;
    job.bytes_done = progress.bytes_done;
    job.bytes_total = progress.bytes_total;
    job.bytes_per_second = progress.bytes_per_second;
    job.log_tail.clone_from(&progress.log_tail);
    job.driver_state.clone_from(&progress.driver_state);
    let fraction = job.progress();
    if let Some(step) = job.steps.first_mut() {
        step.progress = fraction;
    }
    true
}

async fn persist(engine: &Engine, job: &TransferJob) -> Result<()> {
    let id = job.id;
    let update = TransferProgressUpdate {
        bytes_done: job.bytes_done,
        bytes_total: job.bytes_total,
        bytes_per_second: job.bytes_per_second,
        log_tail: job.log_tail.clone(),
        driver_state: job.driver_state.clone(),
        step_progress: job.steps.first().and_then(|s| s.progress),
    };
    engine
        .blocking(move |store| Ok(store.update_transfer_progress(id, &update)?))
        .await?;
    Ok(())
}

fn record(job: &mut TransferJob, delivery: Delivery) {
    if let Some(step) = job.steps.first_mut() {
        step.state = TransferState::Completed;
        step.progress = Some(1.0);
    }
    job.bytes_per_second = None;
    job.delivered = Some(delivery.content);
    if job.expected_tree_hash.is_none() {
        job.expected_tree_hash = delivery.expected_tree_hash;
    }
}
