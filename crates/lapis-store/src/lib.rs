//! `records.db`: the engine's local database. [`Store`] is `Send + Sync`; its calls block,
//! so async callers should run them on a blocking thread.

mod achievements;
mod blob_roots;
mod codec;
mod db;
mod device;
mod diagnostics;
mod editing;
mod error;
mod extension_configs;
mod extension_origins;
mod extension_scan;
mod extension_secrets;
mod extensions;
mod folders;
mod game_rows;
mod games;
mod history;
mod identity;
mod install_dir;
mod lock;
mod migrations;
mod migrations_v15;
mod migrations_v16;
mod migrations_v17;
#[cfg(test)]
mod migrations_v17_fixture;
mod migrations_v18;
mod migrations_v19;
mod op_backfill;
mod op_clock;
mod op_emit;
mod op_log;
mod op_received;
mod playtime_rows;
mod profile_ops;
mod running;
mod save_nodes;
mod save_ops;
mod saves;
mod sessions;
mod settings;
mod stats;
mod suspend;
mod transfer_commit;
mod transfer_queue;
mod transfer_settle;
mod transfers;
mod uninstall;

#[cfg(test)]
mod test_support;

pub use achievements::Recorded;
pub use blob_roots::BlobRoots;
pub use db::Store;
pub use error::{Result, StoreError};
pub use history::Closed;
pub use install_dir::InstallDirChange;
pub use lock::EngineLock;
pub use op_log::LoggedOp;
pub use op_received::ReceivedOps;
pub use stats::MAX_STAT_NAMES;
pub use transfer_commit::{InstallCommit, NEEDS_ACTION};
pub use transfer_queue::Enqueued;
pub use transfer_settle::{GameSettle, TransferProgressUpdate};
pub use uninstall::UninstallFinish;
