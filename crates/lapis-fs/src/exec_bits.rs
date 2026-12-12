//! Restores POSIX executable bits, which archives made on Windows don't carry.

use std::path::Path;

use crate::Result;

const EXTENSIONS: &[&str] = &["sh", "x86", "x86_64", "appimage", "run", "bin", "py", "pl"];

/// Whether a file looks like a program by its name and first bytes. Libraries never do.
pub fn qualifies(relative: &str, head: &[u8]) -> bool {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".so") || lower.contains(".so.") {
        return false;
    }
    let candidate = lower
        .rsplit_once('.')
        .is_none_or(|(_, extension)| EXTENSIONS.contains(&extension));
    candidate && (head.starts_with(b"\x7fELF") || head.starts_with(b"#!"))
}

/// Adds `0o755` to programs found under `root` and to the `extra` relative paths. Returns
/// what changed. `.lapis-vanilla/` and links are left alone.
#[cfg(unix)]
pub fn restore(root: &Path, extra: &[String]) -> Result<Vec<String>> {
    use std::fs::{self, File, Permissions};
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;

    use crate::error::at;
    use crate::paths::{VANILLA_DIR, read_dir, reject_links, require_root, safe_relative_path};

    require_root(root)?;
    let mut listed = Vec::new();
    for path in extra {
        let path = safe_relative_path(path)?;
        reject_links(root, &path)?;
        listed.push(path);
    }
    let mut changed = Vec::new();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        for entry in read_dir(&dir)? {
            let name = entry.name.to_string_lossy();
            if prefix.is_empty() && name == VANILLA_DIR {
                continue;
            }
            let relative = format!("{prefix}{name}");
            if entry.metadata.is_dir() {
                pending.push((entry.path, format!("{relative}/")));
                continue;
            }
            if !entry.metadata.is_file() {
                continue;
            }
            let mut wanted = listed.contains(&relative);
            if !wanted {
                let mut head = Vec::new();
                File::open(&entry.path)
                    .and_then(|f| f.take(4).read_to_end(&mut head))
                    .map_err(at(&entry.path))?;
                wanted = qualifies(&relative, &head);
            }
            let mode = entry.metadata.permissions().mode();
            if wanted && mode & 0o755 != 0o755 {
                fs::set_permissions(&entry.path, Permissions::from_mode(mode | 0o755))
                    .map_err(at(&entry.path))?;
                changed.push(relative);
            }
        }
    }
    changed.sort();
    Ok(changed)
}

/// There are no executable bits to restore here.
#[cfg(not(unix))]
pub fn restore(_root: &Path, _extra: &[String]) -> Result<Vec<String>> {
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "exec_bits_tests.rs"]
mod tests;
