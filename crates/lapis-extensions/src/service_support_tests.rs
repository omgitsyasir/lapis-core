//! A `Service` package for tests.

use lapis_domain::{ExtensionManifest, ServiceManifest, ServiceStart};

use crate::test_support::{LISTED_FILES, listed};

/// A `Service` package: listed in the registry as `service:<id>`. Its one file is also its
/// (never started) entry point.
pub(crate) fn service_listed(id: &str, start: ServiceStart) -> ExtensionManifest {
    let mut service = listed(id);
    service.kind = lapis_domain::ExtensionKind::Service;
    service.provides = vec![format!("service:{}", id.to_lowercase())];
    service.entry_points = vec![LISTED_FILES[0].0.into()];
    service.remote = None;
    service.service = Some(ServiceManifest {
        start,
        events: Vec::new(),
    });
    service
}
