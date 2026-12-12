//! An entry of the engine's persistent log.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticLevel {
    Info,
    Warning,
    Error,
}

/// The part of the engine an entry is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticSource {
    Engine,
    Recovery,
    Extension,
    Launch,
    Transfer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    /// Grows with every entry.
    pub id: u64,
    /// The engine that wrote it.
    pub run_id: Uuid,
    pub time: DateTime<Utc>,
    pub level: DiagnosticLevel,
    pub source: DiagnosticSource,
    /// Stable and machine-readable.
    pub code: String,
    /// For people; its wording may change.
    pub message: String,
    pub game: Option<Uuid>,
}

/// An entry to be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewDiagnostic {
    pub level: DiagnosticLevel,
    pub source: DiagnosticSource,
    pub code: String,
    pub message: String,
    pub game: Option<Uuid>,
}

/// Which entries to read; `None` leaves that unrestricted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiagnosticFilter {
    pub run_id: Option<Uuid>,
    pub game: Option<Uuid>,
    pub min_level: Option<DiagnosticLevel>,
    pub source: Option<DiagnosticSource>,
    pub limit: Option<u32>,
}
