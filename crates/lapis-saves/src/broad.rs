//! Which folders are shared, so that nothing in them is deleted.

use std::fs;
use std::path::{Component, Path, PathBuf};

use lapis_domain::{PrefixTarget, Runtime};

use crate::network::may_be_local;
use crate::resolve::Resolver;
use crate::{HostEnv, ResolveContext, Result, StoreUsers};

/// Where the player keeps files of their own, games among them.
const OWN: [&str; 6] = [
    "Desktop",
    "Downloads",
    "Pictures",
    "Videos",
    "Music",
    "Movies",
];

/// The folders OneDrive takes over from the profile.
const CLOUD: [&str; 6] = [
    "Documents",
    "Desktop",
    "Downloads",
    "Pictures",
    "Videos",
    "Music",
];

impl Resolver<'_> {
    /// Whether `path` is a shared folder or contains one.
    pub(crate) fn is_broad(&self, path: &Path) -> bool {
        let mut shared = self.shared_folders();
        shared.push(self.ctx.install_dir.clone());
        holds_any(&self.ctx.env, path, &shared)
    }

    /// The shared folders of this host, or of the prefix.
    fn shared_folders(&self) -> Vec<PathBuf> {
        let env = &self.ctx.env;
        let mut shared = Vec::new();
        if let Some((drive_c, target)) = &self.guest {
            shared.extend([drive_c.clone(), target.prefix.clone()]);
        } else {
            let home = &env.home;
            shared.extend([home.clone(), home.join("Documents")]);
        }
        shared.extend(OWN.iter().map(|folder| env.home.join(folder)));
        if let Ok(profile) = self.windows_folder("USERPROFILE") {
            shared.extend(OWN.iter().map(|folder| profile.join(folder)));
        }
        shared.extend(self.cloud_folders());
        // A moved one is given like a moved Documents.
        let moved = [
            "DESKTOP",
            "DOWNLOADS",
            "XDG_DESKTOP_DIR",
            "XDG_DOWNLOAD_DIR",
            "PICTURES",
            "VIDEOS",
            "MUSIC",
            "XDG_PICTURES_DIR",
            "XDG_VIDEOS_DIR",
            "XDG_MUSIC_DIR",
        ];
        shared.extend(moved.iter().filter_map(|v| env.var(v)).map(PathBuf::from));
        // Documents is shared wherever it is, whether or not it was moved.
        if let Ok(profile) = self.windows_folder("USERPROFILE") {
            shared.push(profile.join("Documents"));
        }
        shared.extend(env.var("XDG_DOCUMENTS_DIR").map(PathBuf::from));
        let cache = env.var("XDG_CACHE_HOME").map(PathBuf::from);
        shared.push(cache.unwrap_or_else(|| env.home.join(".cache")));
        let system = ["TEMP", "WINDIR", "PROGRAMFILES", "PROGRAMFILES(X86)"];
        shared.extend(system.iter().filter_map(|v| env.var(v)).map(PathBuf::from));
        let folders = [
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "LOCALLOW",
            "DOCUMENTS",
            "SAVEDGAMES",
            "PROGRAMDATA",
            "PUBLIC",
        ];
        shared.extend(folders.iter().filter_map(|f| self.windows_folder(f).ok()));
        // Beside a moved LocalAppData too.
        if let Ok(local) = self.windows_folder("LOCALAPPDATA") {
            shared.push(local.with_file_name("LocalLow"));
        }
        let linux = ["~", "$XDG_DATA_HOME", "$XDG_CONFIG_HOME", "$XDG_STATE_HOME"];
        shared.extend(linux.iter().filter_map(|f| self.variable(f).ok()));
        shared
    }

    /// Each OneDrive folder, and what it holds of the profile.
    fn cloud_folders(&self) -> Vec<PathBuf> {
        let env = &self.ctx.env;
        let mut roots = vec![env.home.join("OneDrive")];
        if let Ok(profile) = self.windows_folder("USERPROFILE") {
            roots.push(profile.join("OneDrive"));
        }
        // The last one is how `OneDrive - <organisation>` is found.
        let named = ["ONEDRIVE", "ONEDRIVECONSUMER", "ONEDRIVECOMMERCIAL"];
        roots.extend(named.iter().filter_map(|v| env.var(v)).map(PathBuf::from));
        let inside = |root: PathBuf| {
            let held: Vec<PathBuf> = CLOUD.iter().map(|f| root.join(f)).collect();
            std::iter::once(root).chain(held)
        };
        roots.into_iter().flat_map(inside).collect()
    }
}

/// Whether `path` is a filesystem root, is or holds a shared folder of the host (or of
/// `prefix`, when given), or lies in the Windows directory. Fails when `prefix` has no
/// `drive_c`.
pub fn is_shared_folder(env: &HostEnv, prefix: Option<&PrefixTarget>, path: &Path) -> Result<bool> {
    let context = |runtime| ResolveContext {
        env: env.clone(),
        runtime,
        install_dir: PathBuf::new(),
        prefix: prefix.cloned(),
        users: StoreUsers::default(),
    };
    let native = context(Runtime::Native);
    let mut shared = Resolver::new(&native)?.shared_folders();
    let mut windows: Vec<PathBuf> = env.var("WINDIR").map(PathBuf::from).into_iter().collect();
    if prefix.is_some() {
        let guest = context(Runtime::Wine);
        let resolver = Resolver::new(&guest)?;
        shared.extend(resolver.shared_folders());
        windows.extend(resolver.guest.as_ref().map(|(c, _)| c.join("windows")));
    }
    let is_root = !path.components().any(|c| matches!(c, Component::Normal(_)));
    let folded_path = folded(path);
    let in_windows = windows.iter().any(|w| folded_path.starts_with(&folded(w)));
    Ok(is_root || in_windows || holds_any(env, path, &shared))
}

/// Whether `path` is a root, or is or contains one of `shared`, as written or where each
/// really is. A short name (`DOCUME~1`), a link, a junction or a network path to this
/// computer names a folder another way.
fn holds_any(env: &HostEnv, path: &Path, shared: &[PathBuf]) -> bool {
    // Judged as written first, so that a refused network path is never looked up.
    if may_be_local(env, path) || holds_as_written(path, shared) {
        return true;
    }
    let real_shared: Vec<PathBuf> = shared
        .iter()
        .filter_map(|s| fs::canonicalize(s).ok())
        .collect();
    holds_as_written(path, &real_shared)
        || fs::canonicalize(path)
            .is_ok_and(|real| may_be_local(env, &real) || holds_as_written(&real, &real_shared))
}

fn holds_as_written(path: &Path, shared: &[PathBuf]) -> bool {
    let path = folded(path);
    let is_root = !path.iter().any(|c| !c.ends_with([':', '/', '\\']));
    is_root || shared.iter().any(|s| folded(s).starts_with(&path))
}

/// Lowercased components, so that a doubt errs towards "broad". A canonical Windows path
/// compares like one that was written.
fn folded(path: &Path) -> Vec<String> {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| {
            let text = c.as_os_str().to_string_lossy().to_lowercase();
            if let Some(share) = text.strip_prefix(r"\\?\unc\") {
                format!(r"\\{share}")
            } else if let Some(drive) = text.strip_prefix(r"\\?\") {
                drive.to_owned()
            } else {
                text
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "broad_tests.rs"]
mod tests;
