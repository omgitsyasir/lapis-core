//! Transfers of game files to this computer. [`TransferManager`] persists a job before
//! anything moves, runs an [`AcquisitionProvider`] into a staging folder, verifies what
//! arrived and swaps it into place.

mod carry_over;
mod commit;
mod delivery_check;
mod discard;
mod download;
mod error;
mod events;
mod finalize;
mod manager;
mod paths;
mod provider;
mod recovery;
mod registry;
mod request;
mod source;
mod worker;

#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

pub use error::{ManagerError, Result};
pub use events::TransferEvent;
pub use manager::TransferManager;
pub use paths::job_folders;
pub use provider::{
    AcquisitionContext, AcquisitionProvider, CancelSignal, Delivery, Progress, ProgressReporter,
    ProviderError, ProviderFuture,
};
pub use recovery::RecoveryReport;
pub use request::{TransferConfig, TransferRequest};
pub use source::{LayeredProviders, ProviderSource, StaticProviders, match_driver_key};
