//! Versions for the signed documents (Since 0.1.0-beta.11, `protocol/v1/lapis-identity.md` §9):
//! a tick of the store's persisted clock without an op, so a version only goes up across
//! restarts and, through the shared clock, across the user's devices once their ops merge.

use lapis_domain::Hlc;

use crate::op_clock::tick_in;
use crate::{Result, Store};

impl Store {
    /// The next clock, persisted: strictly greater than every earlier call and than every op
    /// this device has written or received. No op is written.
    pub fn next_version(&self) -> Result<Hlc> {
        self.write(|tx| Ok(tick_in(tx)?.0))
    }
}

#[cfg(test)]
#[path = "version_clock_tests.rs"]
mod tests;
