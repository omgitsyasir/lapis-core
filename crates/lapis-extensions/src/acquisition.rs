//! Extensions as acquisition providers for `lapis-transfers`.

use std::sync::Arc;

use lapis_transfers::{
    AcquisitionContext, AcquisitionProvider, ProviderFuture, ProviderSource, match_driver_key,
};

use crate::SidecarHost;

const PREFIX: &str = "acquisition:";

/// One `acquisition:<k>` capability, serving driver key `<k>`.
#[derive(Debug, Clone)]
pub struct SidecarAcquisition {
    host: Arc<SidecarHost>,
    driver_key: String,
    capability_key: String,
}

impl AcquisitionProvider for SidecarAcquisition {
    fn key(&self) -> &str {
        &self.driver_key
    }

    fn acquire(&self, context: AcquisitionContext) -> ProviderFuture<'_> {
        Box::pin(self.host.run_acquire(&self.capability_key, context))
    }
}

/// The providers the enabled, trusted extensions offer right now.
#[derive(Debug, Clone)]
pub struct ExtensionProviders {
    host: Arc<SidecarHost>,
}

impl ExtensionProviders {
    pub fn new(host: Arc<SidecarHost>) -> Self {
        Self { host }
    }
}

impl ProviderSource for ExtensionProviders {
    /// Reads the registry, so it blocks. Starting the provider checks the package again.
    fn find(&self, driver_key: &str) -> Option<Arc<dyn AcquisitionProvider>> {
        let registry = self
            .host
            .manager()
            .registry(&self.host.connectivity())
            // An unreadable registry offers nothing; the job then reports no provider.
            .ok()?;
        let keys = registry
            .acquisition
            .iter()
            .filter_map(|d| d.key.strip_prefix(PREFIX));
        let key = match_driver_key(driver_key, keys)?;
        Some(Arc::new(SidecarAcquisition {
            host: Arc::clone(&self.host),
            driver_key: key.to_owned(),
            capability_key: format!("{PREFIX}{key}"),
        }))
    }
}

#[cfg(test)]
#[path = "acquisition_tests.rs"]
mod tests;
