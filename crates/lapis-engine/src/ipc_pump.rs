//! Tells connected games what happened to their run, and lets go of runs that are over.
//! What they hear of friends is `ipc_friends`.

use std::sync::{Arc, Weak};

use chrono::SecondsFormat;
use lapis_rpc::types::{AchievementUnlockedNotice, RunAttributesChangedNotice};
use lapis_rpc::{IpcServer, Notification, Token};
use tokio::sync::broadcast::{self, error::RecvError};
use uuid::Uuid;

use crate::engine::Inner;
use crate::ipc_friends::FriendNotices;
use crate::ipc_runs::Runs;
use crate::ipc_sync::{StateEvent, SyncNotifier};
use crate::run_attributes::live_run;
use crate::{EngineEvent, LapisEngine, ipc_achievement};

/// Reads its own subscription, so that it never holds up a publisher.
pub(crate) async fn pump(
    mut events: broadcast::Receiver<EngineEvent>,
    inner: Weak<Inner>,
    server: Arc<IpcServer>,
    runs: Arc<Runs>,
    notifier: Arc<SyncNotifier>,
) {
    let mut friends = FriendNotices::new(Arc::clone(&server), inner.clone());
    loop {
        let received = tokio::select! {
            event = events.recv() => event,
            () = friends.wait() => {
                friends.flush().await;
                continue;
            }
        };
        let event = match received {
            Ok(event) => event,
            // Each message checks its run again, so a missed end costs nothing.
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => return,
        };
        match event {
            EngineEvent::AchievementUnlocked {
                game_id,
                api_name,
                unlocked_at,
                ..
            } => {
                let unlocked_at = unlocked_at.to_rfc3339_opts(SecondsFormat::AutoSi, true);
                // Looked up only for a run that can be told.
                let Some(Some(token)) = current_token(&inner, game_id).await else {
                    continue;
                };
                let details = match inner.upgrade() {
                    Some(inner) => {
                        let engine = LapisEngine::of(inner);
                        ipc_achievement::details(engine, game_id, api_name.clone()).await
                    }
                    None => Default::default(),
                };
                let told = Notification::AchievementUnlocked(AchievementUnlockedNotice {
                    api_name,
                    unlocked_at,
                    details,
                });
                server.notify(&token, &told);
            }
            EngineEvent::GameSuspended { game_id } => {
                tell(&inner, &server, game_id, Notification::Suspended).await;
            }
            EngineEvent::GameResumed { game_id } => {
                tell(&inner, &server, game_id, Notification::Resumed).await;
            }
            EngineEvent::RunAttributesChanged {
                game_id,
                run_id,
                attributes,
            } => {
                // Only the run the change was made on: a newer run has its own attributes.
                let current = inner.upgrade().and_then(|i| live_run(&i, game_id));
                if current.is_some_and(|run| run.run_id == run_id) {
                    let told = Notification::RunAttributesChanged(RunAttributesChangedNotice {
                        attributes,
                    });
                    tell(&inner, &server, game_id, told).await;
                }
            }
            EngineEvent::GameStarted { game_id, .. } => notifier.started(game_id).await,
            EngineEvent::SyncStateChanged {
                state,
                remote_id,
                game_ids,
                datasets,
                error,
            } => {
                let event = StateEvent {
                    state,
                    remote_id,
                    game_ids,
                    datasets,
                    error,
                };
                notifier.state_changed(event).await;
            }
            EngineEvent::ConflictDetected {
                conflict_id,
                game_id,
                ..
            } => notifier.conflict(game_id, conflict_id).await,
            EngineEvent::GameExited { game_id, .. }
            | EngineEvent::GameStateChanged { game_id, .. } => {
                if matches!(event, EngineEvent::GameExited { .. }) {
                    // What was held for the run goes out before its connections close.
                    notifier.ended(game_id);
                }
                if let Some(current) = current_token(&inner, game_id).await {
                    server.retain(game_id, current.as_ref());
                    runs.retain(game_id, current.as_ref());
                }
            }
            EngineEvent::FriendPresenceChanged {
                user_id,
                online,
                in_game,
            } => friends.presence(user_id, online, in_game).await,
            EngineEvent::FriendRequestReceived { user_id, .. } => friends.request(user_id).await,
            EngineEvent::FriendChanged { user_id, state } => friends.changed(&user_id, state),
            _ => {}
        }
    }
}

/// `None` when it can't be known now; `Some(None)` when the game has no run.
async fn current_token(inner: &Weak<Inner>, game_id: Uuid) -> Option<Option<Token>> {
    let inner = inner.upgrade()?;
    let token = inner.launcher.ipc_token(game_id).await.ok()?;
    Some(token.map(|token| Token::new(token.expose())))
}

async fn tell(inner: &Weak<Inner>, server: &IpcServer, game_id: Uuid, told: Notification) {
    if let Some(Some(token)) = current_token(inner, game_id).await {
        server.notify(&token, &told);
    }
}
