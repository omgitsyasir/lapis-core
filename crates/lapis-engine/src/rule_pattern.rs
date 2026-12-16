//! The shape checks every file pattern rule shares: achievement sources and config paths.

/// The longest pattern, in characters.
const MAX_PATTERN_CHARS: usize = 1024;

pub(crate) fn segments(path: &str) -> Vec<&str> {
    path.split(['/', '\\']).collect()
}

pub(crate) fn has_wildcard(segment: &str) -> bool {
    segment.contains(['*', '?'])
}

/// Checks that `path` names files from a fixed start. `store_message` is the reason given
/// for a store variable, which names what the rule is for.
pub(crate) fn check_pattern(path: &str, store_message: &'static str) -> Result<(), &'static str> {
    if path.trim().is_empty() {
        return Err("it is blank");
    }
    if path.chars().count() > MAX_PATTERN_CHARS {
        return Err("it is longer than 1024 characters");
    }
    if path.contains('\0') {
        return Err("it holds a NUL character");
    }
    if path.contains("{Store") {
        return Err(store_message);
    }
    let segments = segments(path);
    let (first, rest) = segments.split_first().ok_or("it is blank")?;
    if has_wildcard(first) {
        return Err("its first segment has a wildcard");
    }
    if !is_anchor(first) {
        return Err("it doesn't start at {InstallDir}, a variable, ~, a drive or /");
    }
    if rest.last().is_none_or(|last| last.is_empty()) {
        return Err("it doesn't end in a file name");
    }
    for segment in rest {
        match *segment {
            "" => return Err("it has an empty segment"),
            "." | ".." => return Err("it has a '.' or '..' segment"),
            s if s.contains("**") => return Err("'**' is not supported"),
            _ => {}
        }
    }
    Ok(())
}

/// `{InstallDir}`, `%VAR%`, `~`, `$VAR`, `${VAR}`, a drive (`C:`) or the root (empty).
pub(crate) fn is_anchor(first: &str) -> bool {
    let bytes = first.as_bytes();
    let drive = bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let percent = first.len() > 2 && first.starts_with('%') && first.ends_with('%');
    let percent = percent && first.matches('%').count() == 2;
    let dollar = first.len() > 1 && first.starts_with('$');
    first.is_empty() || first == "~" || first == "{InstallDir}" || percent || dollar || drive
}
