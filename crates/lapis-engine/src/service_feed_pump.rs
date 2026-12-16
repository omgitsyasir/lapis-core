//! Feeds the `Service` run events (Since 0.1.0-beta.10) from the engine's own events, and
//! polls the processes of live runs every 2 s.

use std::sync::{Arc, Weak};
use std::time::Duration;

use lapis_domain::{DiagnosticLevel, DiagnosticSource};
use tokio::sync::broadcast::{Receiver, error::RecvError};
use tokio::time::{Instant, Interval, MissedTickBehavior};
use uuid::Uuid;

use crate::diagnostics::entry;
use crate::engine::Inner;
use crate::remote_codes::NOTIFICATION_DROPPED;
use crate::run_attributes::live_run;
use crate::service_feed_events::{self as notes, FeedRun, now_ms};
use crate::sync_effects::blocking;
use crate::{EngineEvent, LapisEngine};

/// How often the processes of the live runs are looked at.
const POLL: Duration = Duration::from_secs(2);

/// Subscribes before looking at what runs, so no start or end is missed, takes over the runs
/// there already are, and starts the pump.
pub(crate) async fn start(inner: &Arc<Inner>) {
    let events = LapisEngine::of(Arc::clone(inner)).subscribe();
    reconcile(inner).await;
    tokio::spawn(pump(events, Arc::downgrade(inner)));
}

async fn pump(mut events: Receiver<EngineEvent>, weak: Weak<Inner>) {
    let mut ticker: Option<Interval> = None;
    loop {
        let Some(inner) = weak.upgrade() else { return };
        let wanted = inner.services.feed.wants_pids();
        drop(inner);
        match (wanted, ticker.is_some()) {
            (true, false) => ticker = Some(interval()),
            (false, true) => ticker = None,
            _ => {}
        }
        tokio::select! {
            event = events.recv() => match event {
                Ok(EngineEvent::ShutDown) | Err(RecvError::Closed) => return,
                Ok(event) => {
                    if let Some(inner) = weak.upgrade() {
                        handle(&inner, event).await;
                    }
                }
                // What was missed is made up from what runs now.
                Err(RecvError::Lagged(_)) => {
                    if let Some(inner) = weak.upgrade() {
                        reconcile(&inner).await;
                    }
                }
            },
            () = next_tick(&mut ticker) => {
                if let Some(inner) = weak.upgrade() {
                    poll(&inner).await;
                }
            }
        }
    }
}

/// The first look comes one period after the first run starts.
fn interval() -> Interval {
    let mut ticks = tokio::time::interval_at(Instant::now() + POLL, POLL);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    ticks
}

async fn next_tick(ticker: &mut Option<Interval>) {
    match ticker {
        Some(ticker) => drop(ticker.tick().await),
        None => std::future::pending().await,
    }
}

async fn handle(inner: &Arc<Inner>, event: EngineEvent) {
    let feed = &inner.services.feed;
    let report = match event {
        EngineEvent::GameStarted { game_id, pid, .. } => started(inner, game_id, pid).await,
        EngineEvent::GameExited { game_id, summary } if !summary.detached => {
            feed.act(None, |runs| {
                let run = runs.remove(&game_id)?;
                Some(notes::run_ended(
                    game_id,
                    &run,
                    now_ms(),
                    summary.played_seconds,
                ))
            })
        }
        EngineEvent::RunAttributesChanged {
            game_id,
            run_id,
            attributes,
        } => feed.act(None, |runs| {
            // A newer run has attributes of its own.
            let run = runs.get_mut(&game_id).filter(|run| run.run_id == run_id)?;
            run.attributes = attributes;
            Some(notes::attributes_changed(game_id, run))
        }),
        EngineEvent::RichPresence {
            game_id,
            platform,
            status,
            fields,
        } => feed.act(None, |runs| {
            let run = runs.get_mut(&game_id)?;
            let note =
                notes::rich_presence(game_id, run.run_id, &platform, status.as_deref(), &fields);
            let cleared = fields.is_empty() && status.is_none();
            run.presence = (!cleared).then(|| note.params.clone());
            Some(note)
        }),
        EngineEvent::StatsUpdated {
            game_id,
            platform,
            stats,
        } => feed.act(None, |runs| {
            runs.contains_key(&game_id)
                .then(|| notes::stats_updated(game_id, &platform, &stats))
        }),
        EngineEvent::AchievementUnlocked {
            game_id,
            api_name,
            unlocked_at,
            source,
        } => {
            if !feed.runs().iter().any(|(id, _)| *id == game_id) {
                return;
            }
            let name = display_name(inner, game_id, &api_name).await;
            feed.act(None, |runs| {
                let note = notes::achievement_unlocked(
                    game_id,
                    &api_name,
                    name,
                    unlocked_at,
                    source.as_deref(),
                );
                runs.contains_key(&game_id).then_some(note)
            })
        }
        EngineEvent::GameChanged { game_id } => feed.act(None, |runs| {
            runs.contains_key(&game_id)
                .then(|| notes::game_changed(game_id))
        }),
        EngineEvent::GameExtensionSettingsChanged {
            game_id,
            extension_id,
        } => feed.act(Some(&extension_id), |runs| {
            runs.contains_key(&game_id)
                .then(|| notes::settings_changed(game_id))
        }),
        _ => Vec::new(),
    };
    log_drops(inner, report).await;
}

/// The name of the achievement from its stored definition, when there is one.
async fn display_name(inner: &Arc<Inner>, game_id: Uuid, api_name: &str) -> Option<String> {
    let api_name = api_name.to_owned();
    let found = blocking(inner, move |inner| {
        Ok(inner.store.achievement_definition(game_id, &api_name)?)
    })
    .await;
    let definition = found.ok().flatten()?;
    Some(definition.name).filter(|name| !name.is_empty())
}

/// A run began: its row is made and `runStarted` goes out. Nothing for a run that is over
/// already, or that has a row.
async fn started(inner: &Arc<Inner>, game_id: Uuid, pid: Option<u32>) -> Vec<String> {
    let Some(live) = live_run(inner, game_id) else {
        return Vec::new();
    };
    let mut pids = inner.launcher.run_pids(game_id).await.unwrap_or_default();
    if pids.is_empty() {
        pids = pid.into_iter().collect();
    }
    let run = FeedRun {
        run_id: live.run_id,
        started_at_ms: now_ms(),
        pids,
        attributes: live.attributes,
        presence: None,
    };
    inner.services.feed.act(None, |runs| {
        if runs.contains_key(&game_id) {
            return None;
        }
        let note = notes::run_started(game_id, &run);
        runs.insert(game_id, run);
        Some(note)
    })
}

/// Makes the table match the runs there are: a row of a run that is over ends, a run
/// without a row starts.
pub(crate) async fn reconcile(inner: &Arc<Inner>) {
    let feed = &inner.services.feed;
    let live = inner.launcher.live_games();
    let mut report = Vec::new();
    for (game_id, run) in feed.runs() {
        if live.contains(&game_id) {
            continue;
        }
        let seconds = u64::try_from(now_ms() - run.started_at_ms).unwrap_or(0) / 1000;
        report.extend(feed.act(None, |runs| {
            let run = runs.remove(&game_id)?;
            Some(notes::run_ended(game_id, &run, now_ms(), seconds))
        }));
    }
    for game_id in live {
        report.extend(started(inner, game_id, None).await);
    }
    log_drops(inner, report).await;
}

/// `runPidsChanged` for each run whose set of processes changed: the full set, only when it
/// differs; an empty answer (the run is ending) says nothing.
pub(crate) async fn poll(inner: &Arc<Inner>) {
    let mut report = Vec::new();
    for (game_id, run) in inner.services.feed.runs() {
        let Ok(pids) = inner.launcher.run_pids(game_id).await else {
            continue;
        };
        let sorted = |pids: &[u32]| {
            let mut pids = pids.to_vec();
            pids.sort_unstable();
            pids
        };
        if pids.is_empty() || sorted(&pids) == sorted(&run.pids) {
            continue;
        }
        report.extend(inner.services.feed.act(None, |runs| {
            let held = runs.get_mut(&game_id).filter(|r| r.run_id == run.run_id)?;
            held.pids = pids;
            Some(notes::pids_changed(game_id, held))
        }));
    }
    log_drops(inner, report).await;
}

/// Says, once a second at most for each service, that its queue was full.
async fn log_drops(inner: &Arc<Inner>, extensions: Vec<String>) {
    for extension in extensions {
        let text = format!("service {extension} is not keeping up: events were dropped");
        let note = entry(
            DiagnosticLevel::Warning,
            DiagnosticSource::Extension,
            NOTIFICATION_DROPPED,
            text,
            None,
        );
        inner.log.record(vec![note]).await;
    }
}

#[cfg(test)]
#[path = "service_feed_pump_tests.rs"]
mod tests;
