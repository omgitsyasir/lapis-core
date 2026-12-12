//! Which folders are shared, so that nothing in them is deleted.

use std::path::{Component, Path, PathBuf};

use crate::resolve::Resolver;

impl Resolver<'_> {
    /// Whether `path` is a shared folder or contains one.
    pub(crate) fn is_broad(&self, path: &Path) -> bool {
        let mut shared = vec![self.ctx.install_dir.clone()];
        if let Some((drive_c, target)) = &self.guest {
            shared.extend([drive_c.clone(), target.prefix.clone()]);
        } else {
            let home = &self.ctx.env.home;
            shared.extend([home.clone(), home.join("Documents")]);
        }
        // Documents is shared wherever it is, whether or not it was moved.
        if let Ok(profile) = self.windows_folder("USERPROFILE") {
            shared.push(profile.join("Documents"));
        }
        shared.extend(self.ctx.env.var("XDG_DOCUMENTS_DIR").map(PathBuf::from));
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

        let path = folded(path);
        let is_root = !path.iter().any(|c| !c.ends_with([':', '/', '\\']));
        is_root || shared.iter().any(|s| folded(s).starts_with(&path))
    }
}

/// Lowercased components, so that a doubt errs towards "broad".
fn folded(path: &Path) -> Vec<String> {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}
