//! Translates PCGamingWiki path templates into the portable [`SavePathRule`] form that
//! `resolve_rules` expands. Pure: no IO.

use lapis_domain::{Os, SavePathKind, SavePathRule};

/// Why a template was not turned into a rule.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PcgwSkip {
    #[error("unsupported variable '{0}'")]
    UnsupportedVariable(String),
    #[error("placeholder '<{0}>' cannot be filled in")]
    Placeholder(String),
    #[error("wildcards are not supported")]
    Wildcard,
    #[error("empty path")]
    Empty,
}

/// Variables that become a portable prefix (compared lowercase, `/`-separated).
const VARIABLES: &[(&str, &str)] = &[
    ("game", "{InstallDir}"),
    ("appdata", "%APPDATA%"),
    ("localappdata", "%LOCALAPPDATA%"),
    ("userprofile", "%USERPROFILE%"),
    ("userprofile/documents", "%DOCUMENTS%"),
    ("documents", "%DOCUMENTS%"),
    ("userprofile/appdata/locallow", "%LOCALLOW%"),
    ("programdata", "%PROGRAMDATA%"),
    ("public", "%PUBLIC%"),
    ("uid", "{StoreUserId}"),
    ("xdgdatahome", "$XDG_DATA_HOME"),
    ("xdgconfighome", "$XDG_CONFIG_HOME"),
    ("linuxhome", "~"),
];

/// Registry roots, written the way `SavePathKind::Registry` rules spell them.
const REGISTRY: &[(&str, &str)] = &[
    ("hkcu", "HKEY_CURRENT_USER"),
    ("hklm", "HKEY_LOCAL_MACHINE"),
    ("wow64", "HKEY_LOCAL_MACHINE/SOFTWARE/Wow6432Node"),
];

/// Translates one PCGamingWiki path for `os`.
pub fn pcgw_rule(template: &str, os: Os) -> Result<SavePathRule, PcgwSkip> {
    let text = strip_markup(template.trim());
    let mut out = String::new();
    let mut kind = SavePathKind::File;
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("{{") {
            let (inner, after) = balanced(rest).ok_or(PcgwSkip::Empty)?;
            let (name, arg) = inner.split_once('|').unwrap_or((inner, ""));
            if !name.trim().eq_ignore_ascii_case("p") {
                return Err(PcgwSkip::UnsupportedVariable(name.trim().to_owned()));
            }
            let var = arg.trim().replace('\\', "/").to_ascii_lowercase();
            if let Some((_, root)) = REGISTRY.iter().find(|(n, _)| *n == var) {
                if !out.is_empty() {
                    return Err(PcgwSkip::UnsupportedVariable(var));
                }
                kind = SavePathKind::Registry;
                out.push_str(root);
            } else if let Some((_, portable)) = VARIABLES.iter().find(|(n, _)| *n == var) {
                out.push_str(portable);
            } else {
                return Err(PcgwSkip::UnsupportedVariable(arg.trim().to_owned()));
            }
            rest = after;
        } else if c == '<' {
            let end = rest
                .find('>')
                .ok_or_else(|| PcgwSkip::Placeholder(rest[1..].to_owned()))?;
            let name = &rest[1..end];
            let lower = name.to_ascii_lowercase();
            let user_id =
                lower.contains("id") && (lower.contains("user") || lower.contains("steam"));
            if !user_id {
                return Err(PcgwSkip::Placeholder(name.to_owned()));
            }
            out.push_str("{StoreUserId}");
            rest = &rest[end + 1..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    if out.contains(['*', '?']) {
        return Err(PcgwSkip::Wildcard);
    }
    let path = out.replace('\\', "/");
    let path = path.trim_end_matches('/').to_owned();
    if path.is_empty() {
        return Err(PcgwSkip::Empty);
    }
    Ok(SavePathRule {
        path,
        kind,
        os: vec![os],
        ..Default::default()
    })
}

/// Splits one table cell holding several paths (`<br>`, `<br/>` or newlines).
pub fn split_pcgw_cell(cell: &str) -> Vec<String> {
    let mut text = cell.replace("\r\n", "\n");
    for tag in ["<br />", "<br/>", "<br>", "<BR>", "<BR/>", "<BR />"] {
        text = text.replace(tag, "\n");
    }
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `{{ ... }}` at the start of `text`: its inside and what follows.
fn balanced(text: &str) -> Option<(&str, &str)> {
    let bytes = text.as_bytes();
    let (mut depth, mut i) = (0usize, 0usize);
    while i + 1 < bytes.len() {
        match &bytes[i..i + 2] {
            b"{{" => {
                depth += 1;
                i += 2;
            }
            b"}}" => {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    return Some((&text[2..i - 2], &text[i..]));
                }
            }
            _ => i += 1,
        }
    }
    None
}

/// Removes `<ref>...</ref>`, `<ref ... />` and `{{note|...}}`.
fn strip_markup(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let lower = rest
            .get(..6)
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if lower.starts_with("<ref") {
            let close = rest.find('>').map_or(rest.len(), |i| i + 1);
            let self_closing = rest[..close].ends_with("/>");
            rest = &rest[close..];
            if !self_closing {
                let end = rest.to_ascii_lowercase().find("</ref>");
                rest = end.map_or("", |i| &rest[i + "</ref>".len()..]);
            }
        } else if lower.starts_with("{{note") {
            rest = balanced(rest).map_or("", |(_, after)| after);
        } else {
            let c = rest.chars().next().unwrap_or(' ');
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

#[cfg(test)]
#[path = "pcgw_tests.rs"]
mod tests;
