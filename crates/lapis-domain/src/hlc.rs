//! The hybrid logical clock of `protocol/v1/lapis-sync.md` §2.2: `<wall>-<counter>`, with the
//! wall as Unix milliseconds in 16 digits and the counter in 6, so string order is clock order.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The largest counter; one more moves the wall on by a millisecond.
pub const HLC_MAX_COUNTER: u32 = 999_999;
/// The largest wall that fits 16 digits.
pub const HLC_MAX_WALL: u64 = 9_999_999_999_999_999;
/// How far ahead of the local clock a received clock may pull this device's.
pub const HLC_SKEW_LIMIT_MS: u64 = 300_000;

const WALL_DIGITS: usize = 16;
const COUNTER_DIGITS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HlcError {
    #[error("'{0}' is not a clock of the form 0000000000000000-000000")]
    Parse(String),

    #[error("the clock's wall time is past what 16 digits hold")]
    Overflow,
}

/// A point of the clock. Ordered by wall time, then counter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hlc {
    pub wall: u64,
    pub counter: u32,
}

/// What [`Hlc::receive`] made of a remote clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Received {
    pub clock: Hlc,
    /// The remote clock was more than [`HLC_SKEW_LIMIT_MS`] ahead and was held back.
    pub skewed: bool,
}

impl Hlc {
    pub const fn new(wall: u64, counter: u32) -> Self {
        Self { wall, counter }
    }

    /// The clock of a local event at physical time `pt_ms`.
    pub fn tick(self, pt_ms: u64) -> Result<Hlc, HlcError> {
        if pt_ms > self.wall {
            return checked(pt_ms, 0);
        }
        self.bump()
    }

    /// The clock after receiving `remote` at physical time `pt_ms`. A remote wall more than
    /// five minutes ahead is capped at `pt + 5 min` and its counter ignored.
    pub fn receive(self, remote: Hlc, pt_ms: u64) -> Result<Received, HlcError> {
        let limit = pt_ms.saturating_add(HLC_SKEW_LIMIT_MS);
        let skewed = remote.wall > limit;
        let lm = remote.wall.min(limit);
        let wall = self.wall.max(lm).max(pt_ms);
        // A capped remote stands for no real event, so its counter doesn't count.
        let uses_remote = !skewed && wall == lm;
        let counter = match (wall == self.wall, uses_remote) {
            (true, true) => Some(self.counter.max(remote.counter)),
            (true, false) => Some(self.counter),
            (false, true) => Some(remote.counter),
            (false, false) => None,
        };
        let clock = match counter {
            Some(counter) => Hlc::new(wall, counter).bump()?,
            None => checked(wall, 0)?,
        };
        Ok(Received { clock, skewed })
    }

    /// One counter step; past the maximum, the next millisecond with the counter at zero.
    fn bump(self) -> Result<Hlc, HlcError> {
        if self.counter >= HLC_MAX_COUNTER {
            checked(self.wall.saturating_add(1), 0)
        } else {
            checked(self.wall, self.counter + 1)
        }
    }
}

fn checked(wall: u64, counter: u32) -> Result<Hlc, HlcError> {
    if wall > HLC_MAX_WALL {
        return Err(HlcError::Overflow);
    }
    Ok(Hlc { wall, counter })
}

impl fmt::Display for Hlc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:0w$}-{:0c$}",
            self.wall,
            self.counter,
            w = WALL_DIGITS,
            c = COUNTER_DIGITS
        )
    }
}

impl FromStr for Hlc {
    type Err = HlcError;

    fn from_str(text: &str) -> Result<Self, HlcError> {
        let bad = || HlcError::Parse(text.to_owned());
        let bytes = text.as_bytes();
        if bytes.len() != WALL_DIGITS + 1 + COUNTER_DIGITS || bytes[WALL_DIGITS] != b'-' {
            return Err(bad());
        }
        let (wall, counter) = (&text[..WALL_DIGITS], &text[WALL_DIGITS + 1..]);
        if !wall
            .bytes()
            .chain(counter.bytes())
            .all(|b| b.is_ascii_digit())
        {
            return Err(bad());
        }
        Ok(Hlc {
            wall: wall.parse().map_err(|_| bad())?,
            counter: counter.parse().map_err(|_| bad())?,
        })
    }
}

impl Serialize for Hlc {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Hlc {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
#[path = "hlc_tests.rs"]
mod tests;
