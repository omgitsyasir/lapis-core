//! The logo, screenshots and trailers of a description: checked first, copied later, like the
//! rest of the artwork. A trailer's streams are only addresses and are never fetched.

use std::path::Path;

use lapis_domain::{ArtworkImage, ArtworkKind, MAX_SCREENSHOTS, MAX_TRAILERS, Screenshot, Trailer};
use lapis_extensions::{DescribedImage, DescribedMedia, DescribedScreenshot, DescribedTrailer};

use crate::Result;
use crate::error::LibraryError;
use crate::media::{self, Checked};
use crate::refresh_check::{Staging, input, web};

type Described = (
    Option<DescribedMedia>,
    Vec<DescribedScreenshot>,
    Vec<DescribedTrailer>,
);

/// The checked media of a description, files not yet copied.
#[derive(Default)]
pub(crate) struct RichMedia {
    logo: Option<Checked>,
    screenshots: Vec<(Checked, Option<Checked>)>,
    /// Without their posters, which are in the second member.
    trailers: Vec<(Trailer, Option<Checked>)>,
}

fn invalid(reason: &str) -> LibraryError {
    LibraryError::MetadataInvalid(reason.to_owned())
}

fn image(
    media: DescribedMedia,
    kind: ArtworkKind,
    staging: &Staging,
) -> Result<Checked, LibraryError> {
    let image = DescribedImage {
        kind,
        file: media.file,
        thumb_file: None,
        remote_url: media.remote_url,
        thumb_url: None,
        stream_url: None,
        stream_kind: None,
        title: None,
        sort_order: 0,
    };
    media::check_input(input(image, staging)?)
}

fn trailer(
    t: DescribedTrailer,
    staging: &Staging,
) -> Result<(Trailer, Option<Checked>), LibraryError> {
    let trailer = Trailer {
        name: t.name,
        poster: None,
        webm: web(t.webm)?,
        mp4: web(t.mp4)?,
        hls: web(t.hls)?,
    };
    if !trailer.has_stream() {
        return Err(invalid("a trailer has no stream"));
    }
    let poster = t.poster.map(|p| image(p, ArtworkKind::Video, staging));
    Ok((trailer, poster.transpose()?))
}

impl RichMedia {
    /// Checks every part. Lists over their caps keep the first items, and `skipped` says so.
    pub(crate) fn check(
        (logo, mut screenshots, mut trailers): Described,
        staging: &Staging,
        skipped: &mut Vec<String>,
    ) -> Result<Self, LibraryError> {
        if screenshots.len() > MAX_SCREENSHOTS {
            screenshots.truncate(MAX_SCREENSHOTS);
            skipped.push("screenshots".to_owned());
        }
        if trailers.len() > MAX_TRAILERS {
            trailers.truncate(MAX_TRAILERS);
            skipped.push("trailers".to_owned());
        }
        let shot = ArtworkKind::Screenshot;
        let screenshots = screenshots.into_iter().map(|s| {
            let thumb = s.thumb.map(|t| image(t, shot, staging));
            Ok((image(s.full, shot, staging)?, thumb.transpose()?))
        });
        Ok(Self {
            logo: logo
                .map(|l| image(l, ArtworkKind::Logo, staging))
                .transpose()?,
            screenshots: screenshots.collect::<Result<_, LibraryError>>()?,
            trailers: trailers
                .into_iter()
                .map(|t| trailer(t, staging))
                .collect::<Result<_, _>>()?,
        })
    }
}

/// One image with its files in `folder`.
fn one(folder: &Path, prefix: &str, checked: Checked) -> Result<ArtworkImage> {
    let Checked {
        mut image,
        file,
        thumb,
    } = checked;
    let kept =
        |source: Option<media::Source>| source.map(|s| media::keep(folder, prefix, &s)).transpose();
    image.local_path = kept(file)?;
    image.thumb_path = kept(thumb)?;
    Ok(image)
}

/// The logo, screenshots and trailers with their files in `folder`.
pub(crate) fn copy(
    folder: &Path,
    prefix: &str,
    rich: RichMedia,
) -> Result<(Option<ArtworkImage>, Vec<Screenshot>, Vec<Trailer>)> {
    let logo = rich.logo.map(|l| one(folder, prefix, l)).transpose()?;
    let mut screenshots = Vec::with_capacity(rich.screenshots.len());
    for (full, thumb) in rich.screenshots {
        screenshots.push(Screenshot {
            full: one(folder, prefix, full)?,
            thumb: thumb.map(|t| one(folder, prefix, t)).transpose()?,
        });
    }
    let mut trailers = Vec::with_capacity(rich.trailers.len());
    for (mut trailer, poster) in rich.trailers {
        trailer.poster = poster.map(|p| one(folder, prefix, p)).transpose()?;
        trailers.push(trailer);
    }
    Ok((logo, screenshots, trailers))
}

#[cfg(test)]
#[path = "refresh_media_tests.rs"]
mod tests;
