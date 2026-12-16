//! The host's language: a BCP 47 tag, checked by shape only.

use crate::CoreError;

/// Accepts `^[A-Za-z]{2,8}(-[A-Za-z0-9]{1,8})*$`: a primary subtag of 2 to 8 letters, then
/// any number of subtags of 1 to 8 letters or digits. Whether the subtags are registered is
/// not checked.
pub fn validate_language_tag(tag: &str) -> Result<(), CoreError> {
    let refuse = || CoreError::InvalidLanguageTag(tag.to_owned());
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or_default();
    if !(2..=8).contains(&primary.len()) || !primary.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(refuse());
    }
    for subtag in parts {
        if !(1..=8).contains(&subtag.len()) || !subtag.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(refuse());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "language_tag_tests.rs"]
mod tests;
