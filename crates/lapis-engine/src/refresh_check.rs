//! Whether what a metadata provider sent can be used, decided before anything of it is copied
//! or written. Every part is untrusted: one that fails rejects the whole description.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use lapis_domain::{DlcEntry, GameMetadata, GameVersion, LaunchAction, SavePathRule};
use lapis_extensions::{DescribedAchievement, DescribedDlc, DescribedImage, Description};
use lapis_fs::safe_relative_path;

use crate::editing::{check_actions, check_save_paths};
use crate::error::LibraryError;
use crate::media::Checked;
use crate::refresh_hints::{Hints, check_hints};
use crate::refresh_media::RichMedia;
use crate::refresh_wide::too_wide;
use crate::{AchievementInput, ArtworkInput, DlcInput, achievements, dlc, media};

const MAX_ACTIONS: usize = 64;
const MAX_SAVE_RULES: usize = 256;

/// Where a provider puts its image files.
#[derive(Debug, Clone)]
pub(crate) struct Staging {
    /// As the provider is told.
    pub dir: PathBuf,
    /// Its real place, found before the provider ran, so that it can't move it.
    pub real: PathBuf,
}

/// A description that passed, with its files checked and not yet copied.
pub(crate) struct Proposal {
    pub metadata: Option<GameMetadata>,
    pub artwork: Vec<Checked>,
    pub media: RichMedia,
    pub actions: Vec<LaunchAction>,
    pub save_paths: Vec<SavePathRule>,
    pub available_version: Option<GameVersion>,
    pub dlc: Vec<(DlcEntry, Option<Checked>)>,
    pub achievements: Vec<achievements::Entry>,
    /// The api names of the achievements that said whether they are hidden.
    pub hidden_sent: HashSet<String>,
    /// What was left out without refusing the rest.
    pub skipped: Vec<String>,
    /// Suggested rules, stored and never applied.
    pub hints: Hints,
}

/// Checks what the provider of `capability` sent.
pub(crate) fn check(
    description: Description,
    staging: &Staging,
    capability: &str,
) -> Result<Proposal, LibraryError> {
    inspect(description, staging, capability).map_err(|error| match error {
        LibraryError::MetadataInvalid(_) => error,
        other => LibraryError::MetadataInvalid(other.to_string()),
    })
}

fn inspect(
    description: Description,
    staging: &Staging,
    capability: &str,
) -> Result<Proposal, LibraryError> {
    let mut metadata = description.metadata;
    if let Some(metadata) = &mut metadata {
        metadata.store_url = web(metadata.store_url.take())?;
        metadata.website = web(metadata.website.take())?;
    }
    check_launch(&description.actions)?;
    let mut skipped = Vec::new();
    let save_paths = check_rules(description.save_paths, &mut skipped)?;
    let (save_hints, config_hints) = (description.save_path_hints, description.config_path_hints);
    let hints = check_hints(capability, save_hints, config_hints, &mut skipped);

    let images = description.artwork.into_iter();
    let images = images.map(|i| input(i, staging));
    let artwork = media::check(images.collect::<Result<_, _>>()?, None)?;
    let media = RichMedia::check(
        (
            description.logo,
            description.screenshots,
            description.trailers,
        ),
        staging,
        &mut skipped,
    )?;
    let entries = description.dlc.into_iter();
    let entries = entries.map(|d| dlc_input(d, staging));
    let dlc = dlc::check(entries.collect::<Result<_, _>>()?)?;
    let stated = description
        .achievements
        .iter()
        .filter(|a| a.hidden.is_some());
    let hidden_sent = stated.map(|a| a.api_name.clone()).collect();
    let entries = description.achievements.into_iter();
    let entries = entries.map(|a| achievement_input(a, staging));
    let achievements = achievements::check(entries.collect::<Result<_, _>>()?)?;

    Ok(Proposal {
        metadata,
        artwork,
        media,
        actions: description.actions,
        save_paths,
        available_version: description.available_version.and_then(named),
        dlc,
        achievements,
        hidden_sent,
        skipped,
        hints,
    })
}

/// A version that says something; empty text says nothing.
fn named(mut version: GameVersion) -> Option<GameVersion> {
    let GameVersion {
        build_id,
        branch,
        label,
        ..
    } = &mut version;
    for text in [build_id, branch, label] {
        text.take_if(|t| t.is_empty());
    }
    (version != GameVersion::default()).then_some(version)
}

fn invalid(reason: impl Into<String>) -> LibraryError {
    LibraryError::MetadataInvalid(reason.into())
}

/// An address on the web; an empty one is none.
pub(crate) fn web(url: Option<String>) -> Result<Option<String>, LibraryError> {
    let Some(url) = url.filter(|u| !u.is_empty()) else {
        return Ok(None);
    };
    let lower = url.to_ascii_lowercase();
    let http = lower.starts_with("http://") || lower.starts_with("https://");
    if !http || url.chars().any(char::is_control) {
        return Err(invalid("an address is not an http or https one"));
    }
    Ok(Some(url))
}

fn check_launch(actions: &[LaunchAction]) -> Result<(), LibraryError> {
    if actions.len() > MAX_ACTIONS {
        return Err(invalid("it has more than 64 actions"));
    }
    for action in actions {
        if !action.env.is_empty() {
            return Err(invalid("an action sets environment variables"));
        }
        inside_install(&action.executable)?;
        if let Some(dir) = action.working_dir.as_deref() {
            working_dir(dir)?;
        }
    }
    check_actions(actions)
}

fn without_dot(mut path: &str) -> &str {
    while let Some(rest) = path.strip_prefix("./").or_else(|| path.strip_prefix(".\\")) {
        path = rest;
    }
    path
}

/// As the launcher reads it: empty or `.` is the install folder, and a trailing separator
/// changes nothing.
fn working_dir(dir: &str) -> Result<(), LibraryError> {
    // A root is not an empty path.
    if dir.starts_with(['/', '\\']) {
        return inside_install(dir);
    }
    match without_dot(dir.trim_end_matches(['/', '\\'])) {
        "" | "." => Ok(()),
        dir => inside_install(dir),
    }
}

fn inside_install(path: &str) -> Result<(), LibraryError> {
    safe_relative_path(without_dot(path))
        .map(drop)
        .map_err(|_| invalid("an action leads outside the install folder"))
}

/// The rules that may be written; those too wide to trust go into `skipped`.
fn check_rules(
    rules: Vec<SavePathRule>,
    skipped: &mut Vec<String>,
) -> Result<Vec<SavePathRule>, LibraryError> {
    if rules.len() > MAX_SAVE_RULES {
        return Err(invalid("it has more than 256 save paths"));
    }
    check_save_paths(&rules)?;
    let fixed = |path: &str| {
        path.starts_with(['/', '\\'])
            || path.contains(':')
            || path.split(['/', '\\']).any(|s| s == "..")
    };
    if rules
        .iter()
        .any(|r| fixed(&r.path) || r.working_dir.as_deref().is_some_and(fixed))
    {
        return Err(invalid("a save path is not a portable one"));
    }
    let (wide, kept): (Vec<_>, Vec<_>) = rules.into_iter().partition(too_wide);
    skipped.extend(wide.iter().map(|r| format!("savePaths:{}", r.path)));
    Ok(kept)
}

pub(crate) fn input(
    image: DescribedImage,
    staging: &Staging,
) -> Result<ArtworkInput, LibraryError> {
    let file = |file: Option<String>| file.map(|f| staged(&f, staging)).transpose();
    Ok(ArtworkInput {
        kind: image.kind,
        source: file(image.file)?,
        thumb_source: file(image.thumb_file)?,
        remote_url: web(image.remote_url)?,
        thumb_url: web(image.thumb_url)?,
        stream_url: web(image.stream_url)?,
        stream_kind: image.stream_kind,
        title: image.title,
        sort_order: image.sort_order,
    })
}

/// The path of a file the provider staged, which must really be below the staging folder.
pub(crate) fn staged(file: &str, staging: &Staging) -> Result<PathBuf, LibraryError> {
    let outside = || invalid("an image file is not inside the staging folder");
    let relative = safe_relative_path(file).map_err(|_| outside())?;
    let path = staging.dir.join(relative);
    let real = fs::canonicalize(&path).map_err(|_| invalid("an image file is missing"))?;
    if !real.starts_with(&staging.real) {
        return Err(outside());
    }
    Ok(path)
}

fn dlc_input(dlc: DescribedDlc, staging: &Staging) -> Result<DlcInput, LibraryError> {
    Ok(DlcInput {
        canonical_id: dlc.canonical_id,
        name: dlc.name,
        description: dlc.description,
        owned: false,
        installed: false,
        size_bytes: dlc.size_bytes,
        released_on: dlc.released_on,
        header: dlc.header.map(|h| input(h, staging)).transpose()?,
    })
}

fn achievement_input(
    achievement: DescribedAchievement,
    staging: &Staging,
) -> Result<AchievementInput, LibraryError> {
    let icon = |i: Option<DescribedImage>| i.map(|i| input(i, staging)).transpose();
    Ok(AchievementInput {
        api_name: achievement.api_name,
        name: achievement.name,
        description: achievement.description,
        hidden: achievement.hidden.unwrap_or_default(),
        global_percent: achievement.global_percent,
        icon: icon(achievement.icon)?,
        icon_locked: icon(achievement.icon_locked)?,
    })
}
