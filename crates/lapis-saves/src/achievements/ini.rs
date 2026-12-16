//! A small, tolerant INI reader shared by the INI layouts.

use super::{FileUnlock, ParseError, check_size, too_many, unix_time, usable_name};

/// One `[section]` and its `key=value` lines; keys are lower-cased, values trimmed.
#[derive(Debug, Default)]
pub(crate) struct Section {
    pub(crate) name: String,
    pub(crate) entries: Vec<(String, String)>,
}

impl Section {
    /// The values of those of `keys` present, in the order of `keys`, compared without case.
    fn value(&self, keys: &[&str]) -> impl Iterator<Item = &str> {
        keys.iter().filter_map(|wanted| {
            let wanted = wanted.to_lowercase();
            let found = self.entries.iter().find(|(key, _)| *key == wanted);
            found.map(|(_, value)| value.as_str())
        })
    }
}

/// UTF-8 (BOM optional) or UTF-16 LE with its BOM.
pub(crate) fn decode(bytes: &[u8]) -> Result<String, ParseError> {
    if let Some(utf8) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return String::from_utf8(utf8.to_vec()).map_err(|_| ParseError::NotUtf8);
    }
    if let Some(utf16) = bytes.strip_prefix(b"\xFF\xFE") {
        if utf16.len() % 2 != 0 {
            return Err(ParseError::NotUtf8);
        }
        let (pairs, _) = utf16.as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        return String::from_utf16(&units).map_err(|_| ParseError::NotUtf8);
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| ParseError::NotUtf8)
}

/// The sections in order; lines before the first header go to a section with no name.
pub(crate) fn sections(text: &str) -> Result<Vec<Section>, ParseError> {
    let mut sections = vec![Section::default()];
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            too_many(sections.len())?;
            sections.push(Section {
                name: name.trim().to_owned(),
                entries: Vec::new(),
            });
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(ParseError::Ini {
                line: index + 1,
                reason: "neither a [section] nor key=value",
            });
        };
        if let Some(section) = sections.last_mut() {
            section
                .entries
                .push((key.trim().to_lowercase(), value.trim().to_owned()));
        }
    }
    Ok(sections)
}

/// Which keys of a layout say "unlocked" and "when".
#[derive(Debug)]
pub(crate) struct IniFlavor {
    pub(crate) achieved_keys: &'static [&'static str],
    pub(crate) time_keys: &'static [&'static str],
    pub(crate) skip_sections: &'static [&'static str],
}

impl IniFlavor {
    /// Each section not skipped is one achievement named by the section.
    pub(crate) fn parse(&self, bytes: &[u8]) -> Result<Vec<FileUnlock>, ParseError> {
        check_size(bytes)?;
        let text = decode(bytes)?;
        let mut unlocks = Vec::new();
        for section in sections(&text)? {
            let skipped = self
                .skip_sections
                .iter()
                .any(|skip| skip.eq_ignore_ascii_case(&section.name));
            if skipped || !usable_name(&section.name) {
                continue;
            }
            let unlocked = section
                .value(self.achieved_keys)
                .any(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let unlocked_at = section
                .value(self.time_keys)
                .find_map(|v| v.parse::<i64>().ok())
                .and_then(unix_time);
            unlocks.push(FileUnlock {
                api_name: section.name,
                unlocked,
                unlocked_at,
            });
        }
        Ok(unlocks)
    }
}

#[cfg(test)]
#[path = "ini_tests.rs"]
mod tests;
