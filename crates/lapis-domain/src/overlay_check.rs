//! The shape rules of a manifest's overlay section.

use std::collections::{HashMap, HashSet};

use crate::extension::{is_bare_file_name, is_safe_relative_path};
use crate::{CoreError, ExtensionKind, ExtensionManifest, MachineArch, OverlayRules, Permission};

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

        self.check_prepare(rules)?;

        // Per lowercased target: whether its rules carry `arch`, and the arches seen.
        let mut targets: HashMap<String, (bool, HashSet<Option<MachineArch>>)> = HashMap::new();
        for rule in &rules.replace {
            if !is_bare_file_name(&rule.target) {
                return fail(format!("unsafe overlay target '{}'", rule.target));
            }
            let (with_arch, seen) = targets
                .entry(rule.target.to_lowercase())
                .or_insert_with(|| (rule.arch.is_some(), HashSet::new()));
            if *with_arch != rule.arch.is_some() {
                return fail(format!(
                    "overlay target '{}' mixes rules with and without arch",
                    rule.target
                ));
            }
            if !seen.insert(rule.arch) {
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

    /// `prepare`, `prepareOptional` and `arch` are schema version 2; `prepare` runs
    /// `entryPoints[0]`, so it needs one.
    fn check_prepare(&self, rules: &OverlayRules) -> Result<(), CoreError> {
        let fail = |reason: &str| Err(CoreError::InvalidManifest(reason.into()));
        let uses_arch = rules.replace.iter().any(|rule| rule.arch.is_some());
        if self.schema_version < 2 && (rules.prepare || rules.prepare_optional || uses_arch) {
            return fail("overlay prepare, prepareOptional and arch need schema version 2");
        }
        if rules.prepare_optional && !rules.prepare {
            return fail("overlay prepareOptional needs prepare");
        }
        if rules.prepare && self.entry_points.is_empty() {
            return fail("overlay prepare needs an entry point");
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

#[cfg(test)]
#[path = "overlay_check_tests.rs"]
mod tests;
