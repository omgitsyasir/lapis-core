//! Validation and normalisation of the logo, screenshot and trailer overrides.

use crate::user_details_check::{check_media, refuse, short_text};
use crate::{
    MAX_ITEM_CHARS, MAX_SCREENSHOTS, MAX_TRAILERS, TrailerOverride, UserDetails, UserDetailsError,
    check_media_url,
};

fn blank_to_none(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

fn check_stream(field: &str, url: &Option<String>) -> Result<(), UserDetailsError> {
    match url {
        Some(url) => check_media_url(field, url),
        None => Ok(()),
    }
}

fn check_trailer(i: usize, trailer: &TrailerOverride) -> Result<(), UserDetailsError> {
    if let Some(name) = &trailer.name {
        short_text(&format!("trailers[{i}].name"), name, MAX_ITEM_CHARS)?;
    }
    check_media(&format!("trailers[{i}].poster"), &trailer.poster)?;
    check_stream(&format!("trailers[{i}].webm"), &trailer.webm)?;
    check_stream(&format!("trailers[{i}].mp4"), &trailer.mp4)?;
    check_stream(&format!("trailers[{i}].hls"), &trailer.hls)?;
    if trailer.webm.is_none() && trailer.mp4.is_none() && trailer.hls.is_none() {
        return refuse(&format!("trailers[{i}]"), "it has no stream");
    }
    Ok(())
}

impl UserDetails {
    pub(crate) fn normalize_media(&mut self) {
        for trailer in self.trailers.iter_mut().flatten() {
            trailer.name = blank_to_none(trailer.name.take());
            trailer.webm = blank_to_none(trailer.webm.take());
            trailer.mp4 = blank_to_none(trailer.mp4.take());
            trailer.hls = blank_to_none(trailer.hls.take());
        }
    }

    pub(crate) fn check_rich_media(&self) -> Result<(), UserDetailsError> {
        check_media("logo", &self.logo)?;
        if let Some(shots) = &self.screenshots {
            if shots.len() > MAX_SCREENSHOTS {
                return refuse("screenshots", "it has too many items");
            }
            for (i, shot) in shots.iter().enumerate() {
                let full = Some(shot.full.clone());
                check_media(&format!("screenshots[{i}].full"), &full)?;
                check_media(&format!("screenshots[{i}].thumb"), &shot.thumb)?;
            }
        }
        if let Some(trailers) = &self.trailers {
            if trailers.len() > MAX_TRAILERS {
                return refuse("trailers", "it has too many items");
            }
            for (i, trailer) in trailers.iter().enumerate() {
                check_trailer(i, trailer)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "user_media_tests.rs"]
mod tests;
