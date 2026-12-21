//! The media of the player's overrides: the four single slots and the screenshot and trailer
//! lists. Inputs are checked first ([`Media::new`]), then turned into overrides with their
//! files copied ([`Media::build`]); nothing is written before [`Built::install`].

use lapis_domain::{
    MAX_SCREENSHOTS, MAX_TRAILERS, MediaOverride, ScreenshotOverride, TrailerOverride, UserDetails,
    UserDetailsError,
};

use crate::error::LibraryError;
use crate::media::{self, Source};
use crate::user_dto::MediaInputs;
use crate::{MediaOverrideInput, Result};

const SINGLES: [&str; 5] = ["icon", "cover", "background", "logo", "header"];

/// An input once checked.
pub(crate) enum Slot {
    Keep,
    None,
    Remote(String),
    File(Source),
    Stored(String),
}

struct ShotSlots {
    full: Slot,
    thumb: Slot,
}

struct TrailerSlots {
    name: Option<String>,
    poster: Slot,
    streams: [Option<String>; 3],
}

/// Every media input, checked.
pub(crate) struct Media {
    singles: Vec<Slot>,
    screenshots: Option<Vec<ShotSlots>>,
    trailers: Option<Vec<TrailerSlots>>,
}

/// The overrides, with files copied; `Keep` is settled by [`Built::install`].
pub(crate) struct Built {
    singles: Vec<Option<Option<MediaOverride>>>,
    screenshots: Option<Vec<ScreenshotOverride>>,
    trailers: Option<Vec<TrailerOverride>>,
}

fn refuse(field: &str, reason: &'static str) -> LibraryError {
    UserDetailsError {
        field: field.to_owned(),
        reason,
    }
    .into()
}

fn slot(field: &str, input: Option<MediaOverrideInput>, keep: bool) -> Result<Slot> {
    Ok(match input {
        None => Slot::None,
        Some(MediaOverrideInput::Keep) if keep => Slot::Keep,
        Some(MediaOverrideInput::Keep) => {
            return Err(refuse(field, "it can't keep a copy inside a list").into());
        }
        Some(MediaOverrideInput::Url { url }) => Slot::Remote(url),
        Some(MediaOverrideInput::File { source }) => Slot::File(media::source(source, false)?),
        Some(MediaOverrideInput::Stored { path }) => Slot::Stored(path),
    })
}

fn too_many(field: &str, len: usize, max: usize) -> Result<()> {
    if len > max {
        return Err(refuse(field, "it has too many items").into());
    }
    Ok(())
}

impl Media {
    pub(crate) fn new(inputs: MediaInputs) -> Result<Self> {
        let mut singles = Vec::with_capacity(SINGLES.len());
        for (field, input) in SINGLES.into_iter().zip(inputs.singles) {
            singles.push(slot(field, input, true)?);
        }
        let mut screenshots = None;
        if let Some(list) = inputs.screenshots {
            too_many("screenshots", list.len(), MAX_SCREENSHOTS)?;
            let mut slots = Vec::with_capacity(list.len());
            for (i, shot) in list.into_iter().enumerate() {
                slots.push(ShotSlots {
                    full: slot(&format!("screenshots[{i}].full"), Some(shot.full), false)?,
                    thumb: slot(&format!("screenshots[{i}].thumb"), shot.thumb, false)?,
                });
            }
            screenshots = Some(slots);
        }
        let mut trailers = None;
        if let Some(list) = inputs.trailers {
            too_many("trailers", list.len(), MAX_TRAILERS)?;
            let mut slots = Vec::with_capacity(list.len());
            for (i, t) in list.into_iter().enumerate() {
                slots.push(TrailerSlots {
                    name: t.name,
                    poster: slot(&format!("trailers[{i}].poster"), t.poster, false)?,
                    streams: [t.webm, t.mp4, t.hls],
                });
            }
            trailers = Some(slots);
        }
        Ok(Self {
            singles,
            screenshots,
            trailers,
        })
    }

    /// Turns every slot into an override with `resolve`, which gets the field's name.
    pub(crate) fn build(
        &self,
        resolve: &mut dyn FnMut(&str, &Slot) -> Result<Option<MediaOverride>>,
    ) -> Result<Built> {
        let mut singles = Vec::with_capacity(self.singles.len());
        for (field, slot) in SINGLES.into_iter().zip(&self.singles) {
            singles.push(match slot {
                Slot::Keep => None,
                _ => Some(resolve(field, slot)?),
            });
        }
        let mut screenshots = None;
        if let Some(list) = &self.screenshots {
            let mut out = Vec::with_capacity(list.len());
            for (i, shot) in list.iter().enumerate() {
                let field = format!("screenshots[{i}].full");
                let Some(full) = resolve(&field, &shot.full)? else {
                    return Err(refuse(&field, "it is empty").into());
                };
                let thumb = resolve(&format!("screenshots[{i}].thumb"), &shot.thumb)?;
                out.push(ScreenshotOverride { full, thumb });
            }
            screenshots = Some(out);
        }
        let mut trailers = None;
        if let Some(list) = &self.trailers {
            let mut out = Vec::with_capacity(list.len());
            for (i, t) in list.iter().enumerate() {
                let [webm, mp4, hls] = t.streams.clone();
                out.push(TrailerOverride {
                    name: t.name.clone(),
                    poster: resolve(&format!("trailers[{i}].poster"), &t.poster)?,
                    webm,
                    mp4,
                    hls,
                });
            }
            trailers = Some(out);
        }
        Ok(Built {
            singles,
            screenshots,
            trailers,
        })
    }
}

impl Built {
    /// Puts the media into `details`; a `Keep` slot takes what `old` has.
    pub(crate) fn install(self, details: &mut UserDetails, old: &UserDetails) {
        let kept = [
            &old.icon,
            &old.cover,
            &old.background,
            &old.logo,
            &old.header,
        ];
        let mut chosen = self
            .singles
            .into_iter()
            .zip(kept)
            .map(|(new, old)| match new {
                Some(new) => new,
                None => old.clone(),
            });
        details.icon = chosen.next().flatten();
        details.cover = chosen.next().flatten();
        details.background = chosen.next().flatten();
        details.logo = chosen.next().flatten();
        details.header = chosen.next().flatten();
        details.screenshots = self.screenshots;
        details.trailers = self.trailers;
    }
}

/// What the check stands in for a file not yet copied.
pub(crate) fn pending(slot: &Slot) -> Option<MediaOverride> {
    match slot {
        Slot::File(_) => Some(MediaOverride::Local {
            path: "pending/file".to_owned(),
            size_bytes: None,
        }),
        Slot::Remote(url) => Some(MediaOverride::Remote { url: url.clone() }),
        Slot::Stored(path) => Some(MediaOverride::Local {
            path: path.clone(),
            size_bytes: None,
        }),
        Slot::Keep | Slot::None => None,
    }
}

/// Whether `path` is a copy `details` names now.
pub(crate) fn is_stored(details: &UserDetails, path: &str) -> bool {
    details.local_media_paths().any(|p| p == path)
}

#[cfg(test)]
#[path = "user_media_tests.rs"]
mod tests;
