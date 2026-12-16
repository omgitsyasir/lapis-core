//! The `settings.*` error codes (`docs/reference/errors/settings.md`): a host name or key that
//! is not allowed, and settings over the limits. Both carry `data.paths`.

use lapis_domain::HostSettingsProblem;
use serde_json::json;

use crate::EngineError;

impl EngineError {
    /// A host name or key that is not allowed; `paths` are the JSON pointers at fault.
    pub(crate) fn settings_invalid(paths: &[String], why: impl ToString) -> Self {
        Self::new("settings.invalid", why).with_data(Some(json!({ "paths": paths })))
    }

    /// Settings over the limits; `paths` are the JSON pointers at fault.
    pub(crate) fn settings_too_large(paths: &[String], why: impl ToString) -> Self {
        Self::new("settings.tooLarge", why).with_data(Some(json!({ "paths": paths })))
    }
}

impl From<HostSettingsProblem> for EngineError {
    fn from(problem: HostSettingsProblem) -> Self {
        match &problem {
            HostSettingsProblem::Invalid { paths } => Self::settings_invalid(paths, &problem),
            HostSettingsProblem::TooLarge { paths } => Self::settings_too_large(paths, &problem),
        }
    }
}
