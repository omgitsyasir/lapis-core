//! The real [`WikiClient`]: PCGamingWiki over HTTPS. Only a game's Steam AppID or title ever
//! leaves the machine; nothing is logged.
//!
//! The wiki does not allow arbitrary Cargo queries, so the page lookups use what it does:
//! `api/appid.php` (redirects to the page of a Steam AppID) and `action=query&titles=` (which
//! also resolves redirects). Both are answered in the `cargoquery` shape the parser reads.

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use ureq::Agent;
use ureq::tls::TlsConfig;

use super::wiki::{CargoQuery, EMPTY_CARGO, WikiClient, WikiError};

const BASE: &str = "https://www.pcgamingwiki.com";
const MAX_BODY: u64 = 2 * 1024 * 1024;
const MAX_TITLE_CHARS: usize = 200;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub struct HttpWiki(Agent);

impl Default for HttpWiki {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpWiki {
    pub fn new() -> Self {
        // Built with no provider of its own, ureq panics without one.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = TlsConfig::builder()
            .unversioned_rustls_crypto_provider(provider)
            .build();
        let config = Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            // The AppID lookup answers with a redirect that is read, not followed.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_global(Some(RESPONSE_TIMEOUT))
            .user_agent("lapis-engine")
            .build();
        Self(config.new_agent())
    }

    fn get(&self, url: &str) -> Result<ureq::http::Response<ureq::Body>, WikiError> {
        // ureq's errors can quote the address, so only a fixed text goes on.
        self.0
            .get(url)
            .call()
            .map_err(|_| WikiError::Unavailable("the request failed".to_owned()))
    }

    fn body(&self, url: &str) -> Result<String, WikiError> {
        let response = self.get(url)?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(WikiError::Unavailable(format!("HTTP status {status}")));
        }
        read_capped(response.into_body().into_reader())
    }

    fn page_of_app_id(&self, app_id: u64) -> Result<Option<String>, WikiError> {
        let response = self.get(&format!("{BASE}/api/appid.php?appid={app_id}"))?;
        let status = response.status().as_u16();
        if !(300..400).contains(&status) {
            return Ok(None);
        }
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        Ok(page_from_location(location))
    }

    fn page_of_title(&self, title: &str) -> Result<Option<String>, WikiError> {
        let title = clean_title(title);
        if title.is_empty() {
            return Ok(None);
        }
        let url = format!(
            "{BASE}/w/api.php?action=query&titles={}&redirects=1&format=json&formatversion=2",
            encode(&title)
        );
        let json: Value = serde_json::from_str(&self.body(&url)?)
            .map_err(|_| WikiError::BadResponse("not JSON".to_owned()))?;
        let page = json
            .pointer("/query/pages/0")
            .filter(|p| p.get("missing").is_none() && p.get("invalid").is_none());
        Ok(page
            .and_then(|p| p.get("title"))
            .and_then(Value::as_str)
            .map(str::to_owned))
    }
}

impl WikiClient for HttpWiki {
    fn cargo_query(&self, query: &CargoQuery) -> Result<String, WikiError> {
        let page = match query {
            CargoQuery::BySteamAppId(id) => self.page_of_app_id(*id)?,
            CargoQuery::ByTitle(title) => self.page_of_title(title)?,
        };
        Ok(page.map_or_else(
            || EMPTY_CARGO.to_owned(),
            |page| json!({ "cargoquery": [{ "title": { "Page": page } }] }).to_string(),
        ))
    }

    fn page_wikitext(&self, page: &str) -> Result<String, WikiError> {
        let url = format!(
            "{BASE}/w/api.php?action=parse&page={}&prop=wikitext&redirects=1&format=json&formatversion=2",
            encode(&clean_title(page))
        );
        self.body(&url)
    }
}

fn read_capped(reader: impl Read) -> Result<String, WikiError> {
    let mut text = String::new();
    reader
        .take(MAX_BODY + 1)
        .read_to_string(&mut text)
        .map_err(|_| WikiError::BadResponse("unreadable body".to_owned()))?;
    if text.len() as u64 > MAX_BODY {
        return Err(WikiError::BadResponse(
            "the response is too large".to_owned(),
        ));
    }
    Ok(text)
}

/// Without what could change the query: quotes, backslashes, `|` (which separates titles)
/// and control characters; at most 200 characters.
fn clean_title(title: &str) -> String {
    title
        .chars()
        .filter(|c| !matches!(c, '"' | '\\' | '|') && !c.is_control())
        .take(MAX_TITLE_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// The page named by a `/wiki/<Page>` redirect target.
fn page_from_location(location: &str) -> Option<String> {
    let path = location
        .strip_prefix(BASE)
        .or_else(|| location.strip_prefix("https://pcgamingwiki.com"))
        .unwrap_or(location);
    let name = path.strip_prefix("/wiki/")?;
    if name.contains(['?', '#']) || name.is_empty() {
        return None;
    }
    let page = decode(name)?.replace('_', " ");
    (!page.starts_with("Special:")).then_some(page)
}

/// RFC 3986: unreserved characters stay, everything else is `%XX` per UTF-8 byte.
pub(crate) fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_keeps_unreserved_characters_only() {
        assert_eq!(encode("Half-Life 2: Ep.1~"), "Half-Life%202%3A%20Ep.1~");
        assert_eq!(encode("é"), "%C3%A9");
    }

    #[test]
    fn titles_are_cleaned_and_capped() {
        assert_eq!(clean_title("A \"b\" \\ c|d"), "A b  cd");
        assert_eq!(clean_title(&"x".repeat(500)).len(), 200);
    }

    #[test]
    fn redirect_targets_name_a_page() {
        assert_eq!(
            page_from_location("https://www.pcgamingwiki.com/wiki/Half-Life_2%3A_Episode_One")
                .as_deref(),
            Some("Half-Life 2: Episode One")
        );
        assert_eq!(
            page_from_location("/wiki/Celeste").as_deref(),
            Some("Celeste")
        );
        for bad in [
            "",
            "/w/index.php?search=x",
            "/wiki/Special:Search",
            "/wiki/A?b",
            "https://evil.example/wiki/A",
        ] {
            assert_eq!(page_from_location(bad), None, "{bad}");
        }
    }
}
