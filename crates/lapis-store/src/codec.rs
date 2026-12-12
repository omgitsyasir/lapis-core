//! How domain values are written to columns: ids and enum names as text, times as
//! fixed-width RFC 3339 UTC (so they sort as text).

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use uuid::Uuid;

use crate::{Result, StoreError};

pub(crate) fn time_to_text(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Nanos, true)
}

pub(crate) fn time_from_text(column: &'static str, text: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .map(|t| t.with_timezone(&Utc))
        .map_err(|_| StoreError::corrupt(column, text))
}

pub(crate) fn opt_time_from_text(
    column: &'static str,
    text: Option<String>,
) -> Result<Option<DateTime<Utc>>> {
    text.map(|t| time_from_text(column, &t)).transpose()
}

pub(crate) fn uuid_from_text(column: &'static str, text: &str) -> Result<Uuid> {
    Uuid::parse_str(text).map_err(|_| StoreError::corrupt(column, text))
}

/// The serde name of a unit enum variant.
pub(crate) fn enum_to_text<T: Serialize>(column: &'static str, value: &T) -> Result<String> {
    match serde_json::to_value(value)? {
        Value::String(name) => Ok(name),
        other => Err(StoreError::corrupt(column, other)),
    }
}

pub(crate) fn enum_from_text<T: DeserializeOwned>(column: &'static str, text: &str) -> Result<T> {
    serde_json::from_value(Value::String(text.to_owned()))
        .map_err(|_| StoreError::corrupt(column, text))
}

/// SQLite integers are signed.
pub(crate) fn to_sql_int(column: &'static str, value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| StoreError::corrupt(column, value))
}

pub(crate) fn from_sql_int(column: &'static str, value: i64) -> Result<u64> {
    u64::try_from(value).map_err(|_| StoreError::corrupt(column, value))
}
