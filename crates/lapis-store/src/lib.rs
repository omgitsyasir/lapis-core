//! `records.db`: the engine's local database. [`Store`] is `Send + Sync`; its calls block,
//! so async callers should run them on a blocking thread.

mod codec;
mod db;
mod error;
mod extensions;
mod games;
mod migrations;
mod saves;
mod sessions;
mod settings;
mod transfers;

#[cfg(test)]
mod test_support;

pub use db::Store;
pub use error::{Result, StoreError};
