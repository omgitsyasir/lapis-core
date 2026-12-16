//! A game's artwork, and the media folder the engine keeps its files in.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use lapis_domain::{ArtworkImage, ArtworkKind, ArtworkSet, GameEntity, LogoPosition};
use lapis_fs::{BlobStore, copy_atomic, hash_file, remove_file_if_exists};
use lapis_store::StoreError;
use uuid::Uuid;

use crate::engine::Inner;
use crate::error::LibraryError;
use crate::{ArtworkInput, ArtworkRequest, LapisEngine, Result};

pub(crate) const MEDIA_FOLDER: &str = "media";
const MAX_IMAGES: usize = 256;
const IMAGE_LIMIT: u64 = 64 * 1024 * 1024;
const VIDEO_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
const IMAGE_TYPES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "ico"];
const VIDEO_TYPES: &[&str] = &["mp4", "webm"];

/// A file that passed the checks.
pub(crate) struct Source {
    path: PathBuf,
    extension: String,
}

/// An input with its files checked and not yet copied.
pub(crate) struct Checked {
    pub image: ArtworkImage,
    pub file: Option<Source>,
    pub thumb: Option<Source>,
}

impl LapisEngine {
    /// Where artwork files live. `local_path` and `thumb_path` are relative to it.
    pub fn media_root(&self) -> PathBuf {
        self.inner().media_root()
    }

    /// Replaces the game's whole artwork, copying the given files into the media folder and
    /// removing those of the game that are no longer named.
    pub async fn set_artwork(&self, id: Uuid, request: ArtworkRequest) -> Result<GameEntity> {
        self.blocking(move |inner| replace(inner, id, request))
            .await
    }
}

impl Inner {
    pub(crate) fn media_root(&self) -> PathBuf {
        self.data_dir.join(MEDIA_FOLDER)
    }
}

fn replace(inner: &Inner, id: Uuid, request: ArtworkRequest) -> Result<GameEntity> {
    // Or one call could remove the files another has copied and not yet recorded.
    let _one_at_a_time = inner.artwork.lock().unwrap_or_else(PoisonError::into_inner);
    let checked = check(request.images, request.logo_position)?;
    if inner.store.game(id)?.is_none() {
        let id = id.to_string();
        return Err(StoreError::NotFound { entity: "game", id }.into());
    }

    let folder = inner.media_root().join(id.to_string());
    let images = copy(&folder, &id.to_string(), checked)?;
    let ((), game) = inner.store.edit_game(id, move |game| {
        // The logo, screenshots and trailers are not part of this call's input.
        game.artwork.images = images;
        game.artwork.logo_position = request.logo_position;
        Ok(())
    })?;
    prune_images(&folder, &game.artwork);
    inner.changed(id);
    Ok(inner.viewed(game))
}

/// The images with their files in `folder`.
pub(crate) fn copy(
    folder: &Path,
    prefix: &str,
    checked: Vec<Checked>,
) -> Result<Vec<ArtworkImage>> {
    let kept = |source: Option<Source>| source.map(|s| keep(folder, prefix, &s)).transpose();
    let mut images = Vec::with_capacity(checked.len());
    for Checked {
        mut image,
        file,
        thumb,
    } in checked
    {
        image.local_path = kept(file)?;
        image.thumb_path = kept(thumb)?;
        images.push(image);
    }
    Ok(images)
}

/// Removes the files of a game's media folder that its artwork no longer names.
pub(crate) fn prune_images(folder: &Path, artwork: &ArtworkSet) {
    prune(folder, artwork.media_paths());
}

/// Every input, so nothing is copied unless all of them pass.
pub(crate) fn check(
    inputs: Vec<ArtworkInput>,
    logo: Option<LogoPosition>,
) -> Result<Vec<Checked>, LibraryError> {
    if inputs.len() > MAX_IMAGES {
        let what = format!("{} images, over the limit of {MAX_IMAGES}", inputs.len());
        return Err(LibraryError::TooLarge(what));
    }
    let percent = |value: f32| value.is_finite() && value > 0.0 && value <= 100.0;
    if logo.is_some_and(|l| !percent(l.width_pct) || !percent(l.height_pct)) {
        return Err(LibraryError::InvalidLogoPosition);
    }

    inputs.into_iter().map(check_input).collect()
}

pub(crate) fn check_input(input: ArtworkInput) -> Result<Checked, LibraryError> {
    let given = |url: &Option<String>| url.as_ref().is_some_and(|u| !u.trim().is_empty());
    if input.source.is_none() && !given(&input.remote_url) && !given(&input.stream_url) {
        return Err(LibraryError::InvalidSource {
            path: None,
            reason: "it names no file, URL or stream",
        });
    }
    let video = input.kind == ArtworkKind::Video;
    Ok(Checked {
        file: input.source.map(|p| source(p, video)).transpose()?,
        thumb: input.thumb_source.map(|p| source(p, false)).transpose()?,
        image: ArtworkImage {
            remote_url: input.remote_url,
            thumb_url: input.thumb_url,
            stream_url: input.stream_url,
            stream_kind: input.stream_kind,
            title: input.title,
            sort_order: input.sort_order,
            ..ArtworkImage::new(input.kind)
        },
    })
}

pub(crate) fn source(path: PathBuf, video_allowed: bool) -> Result<Source, LibraryError> {
    let invalid = |reason| LibraryError::InvalidSource {
        path: Some(path.clone()),
        reason,
    };
    let metadata = fs::symlink_metadata(&path).map_err(|_| invalid("there is no such file"))?;
    if !metadata.is_file() {
        return Err(invalid("it is not a regular file, or is a link"));
    }
    let extension = path
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let limit = if IMAGE_TYPES.contains(&extension.as_str()) {
        IMAGE_LIMIT
    } else if video_allowed && VIDEO_TYPES.contains(&extension.as_str()) {
        VIDEO_LIMIT
    } else {
        return Err(LibraryError::UnsupportedType(path));
    };
    if metadata.len() > limit {
        let what = format!("'{}' is over {limit} bytes", path.display());
        return Err(LibraryError::TooLarge(what));
    }
    Ok(Source { path, extension })
}

/// Puts the file in `folder`, named by its hash, and returns its stored path under `prefix`.
pub(crate) fn keep(folder: &Path, prefix: &str, source: &Source) -> Result<String> {
    let (_, hash) = hash_file(&source.path).map_err(LibraryError::from)?;
    let name = format!("{hash}.{}", source.extension);
    let target = folder.join(&name);
    let there = fs::symlink_metadata(&target).is_ok_and(|m| m.is_file())
        && hash_file(&target).is_ok_and(|(_, found)| found == hash);
    if !there {
        copy_atomic(&source.path, &target).map_err(LibraryError::from)?;
        if hash_file(&target).map_err(LibraryError::from)?.1 != hash {
            remove_file_if_exists(&target).map_err(LibraryError::from)?;
            return Err(LibraryError::InvalidSource {
                path: Some(source.path.clone()),
                reason: "it changed while being copied",
            }
            .into());
        }
    }
    Ok(format!("{prefix}/{name}"))
}

/// Like [`keep`], and the copy also goes into the blob store, so the override can travel as a
/// blob reference (`protocol/v1/lapis-sync.md` §4). Returns the stored path and the size.
pub(crate) fn keep_user(
    data_dir: &Path,
    folder: &Path,
    prefix: &str,
    source: &Source,
) -> Result<(String, u64)> {
    let path = keep(folder, prefix, source)?;
    let name = path.rsplit('/').next().unwrap_or_default();
    let (_, size) = BlobStore::in_data_dir(data_dir)
        .put_file(&folder.join(name))
        .map_err(LibraryError::from)?;
    Ok((path, size))
}

/// Removes the files of `folder` that none of the stored `paths` names; folders stay. The
/// record is already written, so one that can't be removed is only left behind.
pub(crate) fn prune<'a>(folder: &Path, paths: impl Iterator<Item = &'a str>) {
    let named: HashSet<&str> = paths.filter_map(|path| path.rsplit('/').next()).collect();
    // A link here would lead outside the media folder.
    if !fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let kept = entry
            .file_name()
            .to_str()
            .is_some_and(|n| named.contains(n));
        if !kept && entry.file_type().is_ok_and(|t| !t.is_dir()) {
            let _ = remove_file_if_exists(&entry.path());
        }
    }
}

#[cfg(test)]
#[path = "media_tests.rs"]
mod tests;
