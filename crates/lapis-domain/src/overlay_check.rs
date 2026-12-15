//! The shape rules of a manifest's overlay section.

use std::collections::HashSet;

use crate::extension::{is_bare_file_name, is_safe_relative_path};
use crate::{CoreError, ExtensionKind, ExtensionManifest, Permission};

/// First segments of a path that belong to Lapis, not to the game.
const OWN: &[&str] = &[".lapis-vanilla", ".lancommander", "lapis_tree.json"];

impl ExtensionManifest {
    pub(crate) fn check_overlay(&self) -> Result<(), CoreError> {
        let fail = |reason: String| Err(CoreError::InvalidManifest(reason));
        let Some(rules) = &self.overlay else {
            return Ok(());
        };
        if self.kind != ExtensionKind::Overlay {
            return fail("overlay rules need kind Overlay".into());
        }
        if !self.permissions.contains(&Permission::GameFiles) {
            return fail("overlay rules need the gameFiles permission".into());
        }
        if let Some(emulates) = &rules.emulates
            && !is_namespace(emulates)
        {
            return fail(format!(
                "overlay emulates '{emulates}' isn't a canonical-id namespace"
            ));
        }

        let mut targets = HashSet::new();
        for rule in &rules.replace {
            if !is_bare_file_name(&rule.target) {
                return fail(format!("unsafe overlay target '{}'", rule.target));
            }
            if !targets.insert(rule.target.to_lowercase()) {
                return fail(format!("overlay target '{}' is listed twice", rule.target));
            }
            self.check_source(&rule.source)?;
        }

        let mut added = HashSet::new();
        for rule in &rules.add {
            let first = rule.path.split('/').next().unwrap_or_default();
            if !is_safe_relative_path(&rule.path)
                || OWN.iter().any(|own| first.eq_ignore_ascii_case(own))
            {
                return fail(format!("unsafe overlay path '{}'", rule.path));
            }
            self.check_source(&rule.source)?;
            if let Some(beside) = &rule.beside
                && !is_bare_file_name(beside)
            {
                return fail(format!("unsafe overlay neighbour '{beside}'"));
            }
            let beside = rule.beside.as_ref().map(|b| b.to_lowercase());
            if !added.insert((rule.path.to_lowercase(), beside)) {
                return fail(format!("overlay path '{}' is listed twice", rule.path));
            }
        }
        Ok(())
    }

    fn check_source(&self, source: &str) -> Result<(), CoreError> {
        if self.files.iter().any(|f| f.path == source) {
            return Ok(());
        }
        Err(CoreError::InvalidManifest(format!(
            "overlay source '{source}' isn't one of its files"
        )))
    }
}

/// `^[a-z0-9-]{1,64}$`.
fn is_namespace(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
