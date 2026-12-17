//! `records.db`: the engine's local database. [`Store`] is `Send + Sync`; its calls block,
//! so async callers should run them on a blocking thread.

mod achievements;
mod action_marks;
mod alias_view;
mod blob_roots;
mod codec;
mod db;
mod device;
mod device_ops;
mod diagnostics;
mod document_avatars;
mod document_cache;
mod document_rotations;
mod document_rows;
mod editing;
mod error;
mod extension_configs;
mod extension_origins;
mod extension_scan;
mod extension_secrets;
mod extensions;
mod folders;
mod friends_ops;
mod game_rows;
mod games;
mod history;
mod identity;
mod identity_ops;
mod install_dir;
mod lock;
mod media_rows;
mod merge_alias;
mod merge_apply;
mod merge_classify;
mod merge_datasets;
mod merge_game;
mod merge_game_doc;
mod merge_lww;
mod merge_profiles;
mod merge_report;
mod merge_saves;
mod merge_sessions;
mod merge_settings;
mod migrations;
mod migrations_v14;
mod migrations_v15;
mod migrations_v16;
mod migrations_v17;
#[cfg(test)]
mod migrations_v17_fixture;
mod migrations_v18;
mod migrations_v19;
mod migrations_v20;
mod migrations_v21;
mod migrations_v22;
mod migrations_v23;
mod migrations_v24;
mod migrations_v25;
mod migrations_v26;
mod migrations_v27;
mod migrations_v28;
mod migrations_v29;
mod op_backfill;
mod op_clock;
mod op_emit;
mod op_export;
mod op_log;
mod op_origin;
mod op_received;
mod pending_forgets;
mod playtime_rows;
mod presence_cache;
mod profile_ops;
mod remote_private;
mod remote_state;
mod remotes;
mod running;
mod save_conflicts;
mod save_graph;
mod save_merge;
mod save_nodes;
mod save_ops;
mod saves;
mod sessions;
mod settings;
mod stats;
mod suspend;
mod synced_settings;
mod transfer_commit;
mod transfer_queue;
mod transfer_settle;
mod transfers;
mod uninstall;
mod version_clock;
mod wanted_blobs;

#[cfg(test)]
mod beta11_fixture;
#[cfg(test)]
mod test_support;

#[cfg(test)]
mod merge_alias_tests;
#[cfg(test)]
mod merge_datasets_tests;
#[cfg(test)]
mod merge_game_tests;
#[cfg(test)]
mod merge_order_tests;
#[cfg(test)]
mod merge_profiles_tests;

pub use achievements::Recorded;
pub use action_marks::{PendingActionRow, PendingReason};
pub use alias_view::AliasView;
pub use blob_roots::BlobRoots;
pub use db::Store;
pub use device_ops::DeviceRow;
pub use document_avatars::PeerAvatar;
pub use document_cache::{DocRow, PeerRow, PutOutcome};
pub use document_rotations::PendingRotation;
pub use error::{Result, StoreError};
pub use friends_ops::FriendFields;
pub use history::Closed;
pub use identity_ops::IdentityOpRow;
pub use install_dir::InstallDirChange;
pub use lock::EngineLock;
pub use merge_report::{DroppedValue, FastForward, InvalidOp, MergeReport};
pub use op_log::LoggedOp;
pub use op_received::ReceivedOps;
pub use pending_forgets::{ForgetCause, PendingForget, PendingForgetRow};
pub use presence_cache::PresenceCacheRow;
pub use remote_state::{PendingOps, RemoteState};
pub use remotes::RemoteRow;
pub use save_conflicts::SaveConflict;
pub use save_graph::SaveNodeRow;
pub use stats::MAX_STAT_NAMES;
pub use synced_settings::SettingsWrite;
pub use transfer_commit::{InstallCommit, NEEDS_ACTION};
pub use transfer_queue::Enqueued;
pub use transfer_settle::{GameSettle, TransferProgressUpdate};
pub use uninstall::UninstallFinish;
pub use wanted_blobs::WantedBlobs;
