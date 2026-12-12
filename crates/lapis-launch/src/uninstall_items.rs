//! Adding each kind of thing to an uninstall plan, and listing each thing once.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lapis_domain::{
    GameEntity, KeptItem, KeptReason, PrefixTarget, UninstallCategory, UninstallItem,
};
use lapis_saves::{FileFilter, SaveLocation, capture, list_files};

use crate::Result;
use crate::uninstall::Doomed;
use crate::uninstall_guard::{Disk, Spot, is_plain_absolute, unsafe_path};
use crate::uninstall_plan::{Resolved, data_folder, installed_in};

/// What is being planned for.
pub(crate) struct Planner<'a> {
    pub disk: &'a Disk<'a>,
    pub game: &'a GameEntity,
    /// The Wine or Proton prefix, if the game's paths are in one.
    pub prefix: Option<PrefixTarget>,
    pub items: Vec<Doomed>,
    pub kept: Vec<KeptItem>,
}

impl Planner<'_> {
    fn add(&mut self, category: UninstallCategory, path: PathBuf, folder: bool, bytes: u64) {
        let item = UninstallItem {
            category,
            path,
            folder,
            bytes,
        };
        self.items.push(Doomed { item, blake3: None });
    }

    pub(crate) fn keep(
        &mut self,
        category: UninstallCategory,
        path: impl AsRef<Path>,
        reason: KeptReason,
    ) {
        self.kept.push(KeptItem {
            category,
            path: path.as_ref().to_string_lossy().into_owned(),
            reason,
        });
    }

    fn check(&self, path: &Path) -> Result<()> {
        self.disk.check(self.game.id, self.prefix.as_ref(), path)
    }

    /// A cache folder may be inside the install folder, never around it.
    fn check_cache(&self, path: &Path) -> Result<()> {
        self.check(path)?;
        let install = installed_in(self.game);
        if install.is_some_and(|i| Spot::of(path).holds(&Spot::of(&i))) {
            return Err(unsafe_path(path, "it holds the install folder"));
        }
        Ok(())
    }

    pub(crate) fn add_install(&mut self) -> Result<()> {
        let Some(dir) = installed_in(self.game) else {
            return Ok(());
        };
        match metadata(&dir)? {
            None => self.keep(UninstallCategory::Files, &dir, KeptReason::Missing),
            Some(m) if m.is_symlink() || !m.is_dir() => {
                return Err(unsafe_path(&dir, "it is a link or not a folder"));
            }
            Some(_) => {
                self.check(&dir)?;
                let bytes = tree_size(&dir);
                self.add(UninstallCategory::Files, dir, true, bytes);
            }
        }
        Ok(())
    }

    /// One item for each file of the folders that are the game's own.
    pub(crate) fn add_saves(&mut self, locations: &[SaveLocation]) -> Result<()> {
        let (broad, own): (Vec<SaveLocation>, Vec<SaveLocation>) =
            locations.iter().cloned().partition(|l| l.broad);
        for location in &own {
            if !list_files(location)?.0.is_empty() {
                self.check(&location.path)?;
            }
        }
        let captured = capture(&own)?;
        for (file, source) in captured.snapshot.files.into_iter().zip(captured.sources) {
            self.add(UninstallCategory::Saves, source, false, file.size);
            if let Some(added) = self.items.last_mut() {
                added.blake3 = Some(file.blake3);
            }
        }
        for location in &broad {
            for file in list_files(location)?.0 {
                if !self.items.iter().any(|d| d.item.path == file) {
                    self.keep(UninstallCategory::Saves, file, KeptReason::SharedFolder);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn add_caches(&mut self, caches: Resolved) -> Result<()> {
        let category = UninstallCategory::Caches;
        for rule in caches.unresolved {
            self.keep(category, rule, KeptReason::UnresolvedRule);
        }
        for location in caches.locations {
            let path = &location.path;
            if location.broad {
                return Err(unsafe_path(path, "it is a shared folder"));
            }
            let Some(meta) = metadata(path)? else {
                self.keep(category, path, KeptReason::Missing);
                continue;
            };
            if meta.is_symlink() {
                self.keep(category, path, KeptReason::Link);
                continue;
            }
            self.check_cache(path)?;
            if matches!(location.filter, FileFilter::Tree) {
                let bytes = match meta.is_dir() {
                    true => tree_size(path),
                    false => meta.len(),
                };
                self.add(category, path.clone(), meta.is_dir(), bytes);
                continue;
            }
            let (files, links) = list_files(&location)?;
            for file in files {
                let bytes = metadata(&file)?.map_or(0, |m| m.len());
                self.add(category, file, false, bytes);
            }
            for link in links {
                self.keep(category, link, KeptReason::Link);
            }
        }
        Ok(())
    }

    pub(crate) fn add_extra_dir(&mut self, dir: &Path) -> Result<()> {
        let category = UninstallCategory::Caches;
        if !is_plain_absolute(dir) {
            return Err(unsafe_path(dir, "it is not a full path"));
        }
        let meta = metadata(dir)?;
        if meta.as_ref().is_some_and(fs::Metadata::is_symlink) {
            self.keep(category, dir, KeptReason::Link);
            return Ok(());
        }
        self.check_cache(dir)?;
        match meta {
            None => self.keep(category, dir, KeptReason::Missing),
            Some(m) if !m.is_dir() => return Err(unsafe_path(dir, "it is not a folder")),
            Some(_) => self.add(category, dir.to_path_buf(), true, tree_size(dir)),
        }
        Ok(())
    }

    pub(crate) fn add_data_folder(&mut self, category: UninstallCategory) -> Result<()> {
        let Some(path) = data_folder(self.disk.data_dir, self.game, category) else {
            return Ok(());
        };
        match metadata(&path)? {
            None => {}
            Some(m) if m.is_symlink() || !m.is_dir() => {
                self.keep(category, path, KeptReason::Link);
            }
            Some(_) => {
                let bytes = tree_size(&path);
                self.add(category, path, true, bytes);
            }
        }
        Ok(())
    }
}

/// Of the path itself, not of what it links to; `None` when there is nothing there.
fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(unsafe_path(path, &e.to_string())),
    }
}

/// The bytes of the files below `dir`; links count nothing and what can't be read is left out.
fn tree_size(dir: &Path) -> u64 {
    let mut pending = vec![dir.to_path_buf()];
    let mut bytes = 0u64;
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(m) if m.is_dir() => pending.push(entry.path()),
                Ok(m) if m.is_file() => bytes = bytes.saturating_add(m.len()),
                _ => {}
            }
        }
    }
    bytes
}

/// Drops what is listed already, by itself or as part of a folder. What is written below a
/// folder that goes first, but is elsewhere, is reached through a link that goes with that
/// folder: deleting it would find nothing, so it is kept.
pub(crate) fn listed_once(
    items: Vec<Doomed>,
    kept: Vec<KeptItem>,
    spots: &[Spot],
) -> (Vec<Doomed>, Vec<KeptItem>) {
    let folders: Vec<(usize, &Spot)> = items
        .iter()
        .zip(spots)
        .enumerate()
        .filter(|(_, (d, _))| d.item.folder)
        .map(|(index, (_, spot))| (index, spot))
        .collect();
    let order = |index: usize| (delete_order(items[index].item.category), index);
    let cut_off: Vec<bool> = spots
        .iter()
        .enumerate()
        .map(|(index, spot)| {
            folders.iter().any(|&(other, folder)| {
                order(other) < order(index) && folder.names(spot) && !folder.really_holds(spot)
            })
        })
        .collect();
    let mut listed: Vec<Doomed> = Vec::new();
    let mut linked: Vec<KeptItem> = Vec::new();
    for (index, (doomed, spot)) in items.iter().zip(spots).enumerate() {
        let covered = folders
            .iter()
            .filter(|f| !cut_off[f.0])
            .any(|&(other, folder)| {
                // Of two folders that are the same, the first stays.
                let same = doomed.item.folder && spot.really_holds(folder);
                other != index && folder.really_holds(spot) && (!same || other < index)
            });
        if covered {
            continue;
        }
        if cut_off[index] {
            linked.push(KeptItem {
                category: doomed.item.category,
                path: doomed.item.path.to_string_lossy().into_owned(),
                reason: KeptReason::Link,
            });
        } else if !listed.iter().any(|d| d.item.path == doomed.item.path) {
            listed.push(doomed.clone());
        }
    }
    let mut still_kept: Vec<KeptItem> = Vec::new();
    for entry in kept {
        let path = Path::new(&entry.path);
        // By its parent: a link goes with the folder it is in, wherever it leads.
        let covered = entry.reason != KeptReason::UnresolvedRule
            && path.is_absolute()
            && path.parent().map(Spot::of).is_some_and(|parent| {
                folders
                    .iter()
                    .any(|&(other, folder)| !cut_off[other] && folder.really_holds(&parent))
            });
        if !covered && !still_kept.contains(&entry) {
            still_kept.push(entry);
        }
    }
    for entry in linked {
        if !still_kept.contains(&entry) {
            still_kept.push(entry);
        }
    }
    (listed, still_kept)
}

pub(crate) fn delete_order(category: UninstallCategory) -> u8 {
    match category {
        UninstallCategory::Files => 0,
        UninstallCategory::Saves => 1,
        UninstallCategory::Caches => 2,
        UninstallCategory::ConfigProfiles => 3,
        UninstallCategory::Media => 4,
        UninstallCategory::Snapshots => 5,
    }
}
