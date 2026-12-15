//! What the extensions went on without, such as a start without its secrets, written to the
//! engine's log.

use std::sync::Arc;

use lapis_domain::{DiagnosticLevel, DiagnosticSource};
use lapis_extensions::ExtensionNotices;

use crate::diagnostics::{Log, entry};

#[derive(Debug)]
pub(crate) struct LogNotices(pub Arc<Log>);

impl ExtensionNotices for LogNotices {
    fn warn(&self, _extension_id: &str, code: &str, message: &str) {
        // The message names the extension.
        let warning = entry(
            DiagnosticLevel::Warning,
            DiagnosticSource::Extension,
            code,
            message,
            None,
        );
        self.0.write(vec![warning]);
    }
}
