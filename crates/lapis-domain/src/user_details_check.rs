use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};

use crate::{MediaOverride, UserDetails};

pub const MAX_TITLE_CHARS: usize = 512;
pub const MAX_DESCRIPTION_CHARS: usize = 65_536;
pub const MAX_LIST_ITEMS: usize = 128;
pub const MAX_ITEM_CHARS: usize = 200;
pub const MAX_LINKS: usize = 64;
pub const MAX_LABEL_CHARS: usize = 120;
pub const MAX_URL_CHARS: usize = 2048;
/// 100 years.
pub const MAX_PLAYTIME_SECONDS: u64 = 3_153_600_000;
pub const MAX_PLAY_COUNT: u64 = 1_000_000;

/// Why a value was refused, and which field it was in.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{field} can't be used: {reason}")]
pub struct UserDetailsError {
    pub field: String,
    pub reason: &'static str,
}

pub(crate) fn refuse<T>(field: &str, reason: &'static str) -> Result<T, UserDetailsError> {
    Err(UserDetailsError {
        field: field.to_owned(),
        reason,
    })
}

/// Trims `title` and refuses it when blank, over 512 chars or holding a control char.
pub fn check_title(title: &str) -> Result<String, UserDetailsError> {
    let title = title.trim();
    if title.is_empty() {
        return refuse("title", "it is empty");
    }
    short_text("title", title, MAX_TITLE_CHARS)?;
    Ok(title.to_owned())
}

pub(crate) fn short_text(field: &str, text: &str, max: usize) -> Result<(), UserDetailsError> {
    if text.chars().count() > max {
        return refuse(field, "it is too long");
    }
    if text.chars().any(char::is_control) {
        return refuse(field, "it has a control character");
    }
    Ok(())
}

fn url_shape(field: &str, url: &str, schemes: &[&str]) -> Result<(), UserDetailsError> {
    if url.chars().count() > MAX_URL_CHARS {
        return refuse(field, "it is too long");
    }
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return refuse(field, "it has whitespace or a control character");
    }
    let lower = url.to_ascii_lowercase();
    let ok = schemes
        .iter()
        .any(|s| lower.starts_with(s) && lower.len() > s.len());
    if ok {
        Ok(())
    } else {
        refuse(field, "its scheme isn't allowed")
    }
}

/// Refuses a remote image URL that isn't http or https.
pub fn check_media_url(field: &str, url: &str) -> Result<(), UserDetailsError> {
    url_shape(field, url, &["http://", "https://"])
}

fn check_list(field: &str, list: &Option<Vec<String>>) -> Result<(), UserDetailsError> {
    let Some(items) = list else { return Ok(()) };
    if items.len() > MAX_LIST_ITEMS {
        return refuse(field, "it has too many items");
    }
    for (i, item) in items.iter().enumerate() {
        short_text(&format!("{field}[{i}]"), item, MAX_ITEM_CHARS)?;
    }
    Ok(())
}

pub(crate) fn check_media(
    field: &str,
    media: &Option<MediaOverride>,
) -> Result<(), UserDetailsError> {
    match media {
        None => Ok(()),
        Some(MediaOverride::Remote { url }) => check_media_url(field, url),
        Some(MediaOverride::Local { path, .. }) => {
            let bad = path.is_empty()
                || path.starts_with('/')
                || path.contains('\\')
                || path.split('/').any(|part| part == "..")
                || path.chars().any(char::is_control);
            if bad {
                refuse(field, "its path isn't relative to the media folder")
            } else {
                Ok(())
            }
        }
    }
}

fn trim_list(list: Option<Vec<String>>) -> Option<Vec<String>> {
    list.map(|items| {
        let mut kept: Vec<String> = Vec::new();
        for item in items {
            let item = item.trim();
            let known = kept.iter().any(|k| k.to_lowercase() == item.to_lowercase());
            if !item.is_empty() && !known {
                kept.push(item.to_owned());
            }
        }
        kept
    })
}

fn trim_text(text: Option<String>) -> Option<String> {
    text.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty())
}

impl UserDetails {
    /// Trims text, drops blank and duplicate (case-insensitive) list items.
    pub fn normalized(mut self) -> Self {
        self.sort_title = trim_text(self.sort_title);
        self.description = trim_text(self.description);
        self.developers = trim_list(self.developers);
        self.publishers = trim_list(self.publishers);
        self.genres = trim_list(self.genres);
        self.tags = trim_list(self.tags);
        for link in &mut self.links {
            link.label = link.label.trim().to_owned();
            link.url = link.url.trim().to_owned();
        }
        self.normalize_media();
        self
    }

    /// Refuses a value no client should store. `now` bounds the last-played override.
    pub fn check(&self, now: DateTime<Utc>) -> Result<(), UserDetailsError> {
        if let Some(sort) = &self.sort_title {
            short_text("sortTitle", sort, MAX_TITLE_CHARS)?;
        }
        if let Some(text) = &self.description {
            if text.chars().count() > MAX_DESCRIPTION_CHARS {
                return refuse("description", "it is too long");
            }
            let bad = |c: char| c.is_control() && !matches!(c, '\n' | '\r' | '\t');
            if text.chars().any(bad) {
                return refuse("description", "it has a control character");
            }
        }
        check_list("developers", &self.developers)?;
        check_list("publishers", &self.publishers)?;
        check_list("genres", &self.genres)?;
        check_list("tags", &self.tags)?;
        if self.links.len() > MAX_LINKS {
            return refuse("links", "it has too many items");
        }
        for (i, link) in self.links.iter().enumerate() {
            let label = format!("links[{i}].label");
            if link.label.trim().is_empty() {
                return refuse(&label, "it is empty");
            }
            short_text(&label, &link.label, MAX_LABEL_CHARS)?;
            let schemes = ["http://", "https://", "file://"];
            url_shape(&format!("links[{i}].url"), &link.url, &schemes)?;
        }
        if let Some(date) = self.released_on
            && !(1900..=2200).contains(&date.year())
        {
            return refuse("releasedOn", "the year is out of range");
        }
        if let Some(at) = self.last_played_override {
            let floor = Utc.timestamp_opt(0, 0).single().unwrap_or(at);
            if at < floor || at > now + Duration::days(1) {
                return refuse("lastPlayedOverride", "it is out of range");
            }
        }
        if self.playtime_seconds_override > Some(MAX_PLAYTIME_SECONDS) {
            return refuse("playtimeSecondsOverride", "it is too large");
        }
        if self.play_count_override > Some(MAX_PLAY_COUNT) {
            return refuse("playCountOverride", "it is too large");
        }
        check_media("icon", &self.icon)?;
        check_media("cover", &self.cover)?;
        check_media("background", &self.background)?;
        check_media("header", &self.header)?;
        self.check_rich_media()
    }
}
