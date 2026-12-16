//! What the storage calls give back.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// What one kind of data takes on disk.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StorageCategory {
    /// Bytes of the files, links not followed.
    pub bytes: u64,
    /// What there is to count in the category; what it counts depends on the category.
    pub items: u32,
}

impl StorageCategory {
    /// Saturates instead of wrapping.
    pub(crate) fn of(bytes: u64, items: usize) -> Self {
        Self {
            bytes,
            items: u32::try_from(items).unwrap_or(u32::MAX),
        }
    }
}

/// The six rows of the storage view. A folder is counted in one of them only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StorageCategories {
    pub games: StorageCategory,
    pub snapshots: StorageCategory,
    pub transfers: StorageCategory,
    pub extensions: StorageCategory,
    pub media: StorageCategory,
    pub library: StorageCategory,
}

/// The result of one walk over the data and install folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageUsage {
    /// When the walk finished.
    pub measured_at: DateTime<Utc>,
    pub categories: StorageCategories,
}
