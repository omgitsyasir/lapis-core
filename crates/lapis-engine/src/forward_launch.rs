//! The launcher's events, as the engine reports them.

use lapis_domain::{DiagnosticLevel, DiagnosticSource, GameState, ProcessorStatus};
use lapis_launch::LaunchEvent;
use uuid::Uuid;

use super::Tracker;
use crate::EngineEvent;
use crate::companion::failure as failure_of;
use crate::diagnostics::entry;
use crate::notices::exit_entries;
use crate::sync_effects::reapply;

impl Tracker {
    /// What was held back while the game ran: its config profile ops, and a save history
    /// another device moved on. Runs on its own task, which holds shutdown off.
    fn merge_held_back(&self, game_id: Uuid) {
        let Some(inner) = self.late.get() else {
            return;
        };
        tokio::spawn(async move {
            let Ok(_permit) = inner.enter() else { return };
            let _ = reapply(&inner, Some(game_id)).await;
        });
    }

    pub(super) async fn launch(&mut self, event: LaunchEvent) {
        match event {
            LaunchEvent::Started {
                game_id,
                session_id,
                pid,
            } => {
                self.publish(EngineEvent::GameStarted {
                    game_id,
                    session_id,
                    pid,
                });
                // Not read back: a short game may already be over.
                self.moved(game_id, Some(GameState::Running));
            }
            LaunchEvent::Exited { game_id, summary } => {
                let noted = exit_entries(game_id, &summary);
                self.publish(EngineEvent::GameExited { game_id, summary });
                self.log.record(noted).await;
                self.check(game_id).await;
                self.merge_held_back(game_id);
            }
            LaunchEvent::Forgotten { game_id } => {
                self.check(game_id).await;
                self.publish(EngineEvent::GameChanged { game_id });
            }
            LaunchEvent::RunAttributesChanged {
                game_id,
                run_id,
                attributes,
            } => {
                self.publish(EngineEvent::RunAttributesChanged {
                    game_id,
                    run_id,
                    attributes,
                });
            }
            LaunchEvent::Suspended { game_id } => {
                self.publish(EngineEvent::GameSuspended { game_id });
                self.moved(game_id, Some(GameState::Suspended));
            }
            LaunchEvent::Resumed { game_id } => {
                self.publish(EngineEvent::GameResumed { game_id });
                self.moved(game_id, Some(GameState::Running));
            }
            LaunchEvent::CompanionFailed { game_id, reason } => {
                self.log.record(vec![failure_of(game_id, reason)]).await;
            }
            LaunchEvent::ProcessorStarted {
                game_id,
                tool_id,
                trigger,
            } => {
                self.publish(EngineEvent::ProcessorStarted {
                    game_id,
                    tool_id,
                    trigger,
                });
                self.publish(EngineEvent::GameChanged { game_id });
            }
            LaunchEvent::ProcessorFinished { game_id, record } => {
                let failed = record.status == ProcessorStatus::Failed;
                let message = record.message.clone().unwrap_or_default();
                self.publish(EngineEvent::ProcessorFinished { game_id, record });
                self.publish(EngineEvent::GameChanged { game_id });
                if failed {
                    let (level, source) = (DiagnosticLevel::Warning, DiagnosticSource::Launch);
                    let noted = entry(level, source, "processor.failed", message, Some(game_id));
                    self.log.record(vec![noted]).await;
                }
            }
        }
    }
}
