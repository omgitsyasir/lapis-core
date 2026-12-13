//! Network paths that can't be told apart from a folder of this computer by looking them up,
//! or that take in a whole share. Judged from the text alone.

use std::net::Ipv4Addr;
use std::path::Path;

use lapis_domain::Os;

use crate::HostEnv;

/// Whether `path` is a network path that may be a folder of this computer, or a whole share.
/// Only Windows reads a path so.
pub(crate) fn may_be_local(env: &HostEnv, path: &Path) -> bool {
    if env.os != Os::Windows {
        return false;
    }
    let text = path.to_string_lossy().to_lowercase().replace('\\', "/");
    let Some(rest) = text.strip_prefix("//") else {
        return false;
    };
    let long = rest.strip_prefix("?/unc/");
    let rest = match long.or_else(|| rest.strip_prefix("./unc/")) {
        Some(unc) => unc,
        // A local device path, which looking it up resolves.
        None if rest.starts_with("?/") || rest.starts_with("./") => return false,
        None => rest,
    };
    if rest.split('/').any(|s| s.trim_end_matches(' ') == "..") {
        return true;
    }
    // Windows drops trailing dots and spaces, and with them a segment of nothing else.
    let mut segments = rest
        .split('/')
        .filter(|s| !s.trim_end_matches(['.', ' ']).is_empty());
    match (segments.next(), segments.next(), segments.next()) {
        (Some(host), Some(share), Some(_)) => is_this_computer(env, host) || is_admin(share),
        _ => true,
    }
}

fn is_this_computer(env: &HostEnv, host: &str) -> bool {
    let host = host.trim_end_matches('.');
    let named = env.var("COMPUTERNAME").map(str::to_lowercase);
    let is_named = named.is_some_and(|name| {
        let domain = host.strip_prefix(name.as_str());
        domain.is_some_and(|d| d.is_empty() || d.starts_with('.'))
    });
    host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<Ipv4Addr>().is_ok_and(|a| a.is_loopback())
        // How `::1` is written where a colon can't be.
        || matches!(host, "--1.ipv6-literal.net" | "0--1.ipv6-literal.net")
        || is_named
}

/// Whether `share` is one Windows makes of a whole drive or of its own folder.
fn is_admin(share: &str) -> bool {
    let share = share.trim_end_matches(['.', ' ']);
    share == "admin$" || matches!(share.as_bytes(), [drive, b'$'] if drive.is_ascii_alphabetic())
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
