//! The stateless checks of a message's params.

use std::error::Error;
use std::fmt;

use crate::limits::{
    MAX_FRIEND_NAME, MAX_FRIEND_USER_ID, MAX_SYNC_NAME, SYNC_DATASETS, SYNC_STATES, is_stable_code,
};
use crate::notifications::{
    ConflictDetectedNotice, FriendPresenceChangedNotice, FriendRequestReceivedNotice,
    SyncStateChangedNotice,
};

/// Why params are refused; the engine answers it as `-32602`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid {
    /// The member at fault, as it is spelled on the wire.
    pub member: &'static str,
    /// What is wrong with it.
    pub reason: &'static str,
}

impl Invalid {
    pub const fn new(member: &'static str, reason: &'static str) -> Self {
        Self { member, reason }
    }
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "'{}' {}", self.member, self.reason)
    }
}

impl Error for Invalid {}

/// Params that can be checked without knowing the run.
pub trait Validate {
    /// Checks the bounds and normalises in place (a `platform` is lower-cased).
    fn validate(&mut self) -> Result<(), Invalid>;
}

/// At most `max` bytes.
pub(crate) fn bounded(member: &'static str, text: Option<&str>, max: usize) -> Result<(), Invalid> {
    match text {
        Some(text) if text.len() > max => Err(Invalid::new(member, "is too long")),
        _ => Ok(()),
    }
}

impl Validate for SyncStateChangedNotice {
    fn validate(&mut self) -> Result<(), Invalid> {
        if !SYNC_STATES.contains(&self.state.as_str()) {
            return Err(Invalid::new(
                "state",
                "is not syncing, synced, error or offline",
            ));
        }
        if let Some(dataset) = &self.dataset
            && !SYNC_DATASETS.contains(&dataset.as_str())
        {
            return Err(Invalid::new("dataset", "is not a dataset"));
        }
        bounded("remote", self.remote.as_deref(), MAX_SYNC_NAME)?;
        match (&self.code, self.state == "error") {
            (None, _) => Ok(()),
            (Some(code), true) if is_stable_code(code) => Ok(()),
            (Some(_), true) => Err(Invalid::new("code", "is not a stable code")),
            (Some(_), false) => Err(Invalid::new("code", "is only for the state error")),
        }
    }
}

impl Validate for ConflictDetectedNotice {
    fn validate(&mut self) -> Result<(), Invalid> {
        if !SYNC_DATASETS.contains(&self.dataset.as_str()) {
            return Err(Invalid::new("dataset", "is not a dataset"));
        }
        match (1..=MAX_SYNC_NAME).contains(&self.conflict_id.len()) {
            true => Ok(()),
            false => Err(Invalid::new("conflictId", "is empty or too long")),
        }
    }
}

/// A name of 1 to 64 bytes without control or bidirectional characters.
fn friend_name(member: &'static str, name: &str) -> Result<(), Invalid> {
    let bidi = |c| {
        matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
            | '\u{200E}' | '\u{200F}' | '\u{061C}')
    };
    let clean = !name.chars().any(|c: char| c.is_control() || bidi(c));
    match clean && (1..=MAX_FRIEND_NAME).contains(&name.len()) {
        true => Ok(()),
        false => Err(Invalid::new(
            member,
            "is empty, too long or holds a control or bidirectional character",
        )),
    }
}

impl Validate for FriendPresenceChangedNotice {
    fn validate(&mut self) -> Result<(), Invalid> {
        if !(1..=MAX_FRIEND_USER_ID).contains(&self.user_id.len()) {
            return Err(Invalid::new("userId", "is empty or too long"));
        }
        friend_name("displayName", &self.display_name)?;
        match &self.in_game {
            Some(game) => friend_name("inGame", &game.name),
            None => Ok(()),
        }
    }
}

impl Validate for FriendRequestReceivedNotice {
    fn validate(&mut self) -> Result<(), Invalid> {
        match &self.display_name {
            Some(name) => friend_name("displayName", name),
            None => Ok(()),
        }
    }
}
