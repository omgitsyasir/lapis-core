//! The host's language: a BCP 47 tag the host sets, kept for what reads it later.

use lapis_domain::{host_language_key, validate_language_tag};

use crate::{LapisEngine, Result};

impl LapisEngine {
    /// The language tag last set with [`set_host_language`](Self::set_host_language), as
    /// given; `None` until one is set.
    pub async fn host_language(&self) -> Result<Option<String>> {
        self.blocking(|inner| Ok(inner.store.setting(&host_language_key())?))
            .await
    }

    /// Sets the host's language. `tag` must look like a BCP 47 tag (`en`, `en-US`,
    /// `zh-Hant-TW`), else `engine.invalidLanguageTag` and nothing changes. Stored as given.
    /// A tag equal to the stored one changes nothing: no write, no notification. No engine
    /// event; a change is told to every running `Remote` and `Service` process as the
    /// `language` member of `hostParamsChanged.hostParams` (never restarting one), and
    /// processes started later get it in `initialize.hostParams`. Since 0.1.0-beta.10 for the
    /// notification.
    pub async fn set_host_language(&self, tag: &str) -> Result<()> {
        validate_language_tag(tag)?;
        let tag = tag.to_owned();
        self.blocking(move |inner| {
            let key = host_language_key();
            inner.remotes.host_params.change_language(inner, &tag, || {
                if inner.store.setting(&key)?.as_deref() == Some(tag.as_str()) {
                    return Ok(false);
                }
                inner.store.set_setting(&key, &tag)?;
                Ok(true)
            })
        })
        .await
    }
}

#[cfg(test)]
#[path = "host_language_tests.rs"]
mod tests;
