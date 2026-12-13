//! GitHub's REST API, and the rules for every request made to it: which hosts are spoken to,
//! who is shown the token, and how much is read. No error holds a token, a response body or
//! a URL.

use std::fmt;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::http::Ureq;
use crate::{ExtensionError, Release, ReleaseAsset, ReleaseSource, ReleaseToken, RepoRef, Result};

const API: &str = "https://api.github.com";
const API_HOST: &str = "api.github.com";
const API_ACCEPT: &str = "application/vnd.github+json";
const ASSET_ACCEPT: &str = "application/octet-stream";
const MAX_REDIRECTS: usize = 5;
const MAX_PAGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_PAGES: usize = 10;
const PER_PAGE: usize = 100;
const MAX_ASSET_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// One `GET`, with everything it sends.
#[derive(Clone)]
pub(crate) struct Request {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
}

impl fmt::Debug for Request {
    /// Without the query, which signs some addresses, and without the token.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let url = self.url.split(['?', '#']).next().unwrap_or_default();
        let headers: Vec<_> = self
            .headers
            .iter()
            .map(|(name, value)| match *name {
                "Authorization" => (*name, "<redacted>"),
                _ => (*name, value.as_str()),
            })
            .collect();
        f.debug_struct("Request")
            .field("url", &url)
            .field("headers", &headers)
            .finish()
    }
}

pub(crate) struct Response {
    pub status: u16,
    /// Names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: Box<dyn Read>,
}

impl Response {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(found, _)| found == name)
            .map(|(_, value)| value.as_str())
    }
}

/// One request and its answer. It must not follow redirects.
pub(crate) trait Transport: fmt::Debug + Send + Sync {
    fn get(&self, request: &Request) -> io::Result<Response>;
}

/// Releases read from github.com.
#[derive(Debug)]
pub struct GitHubReleases {
    transport: Box<dyn Transport>,
}

impl GitHubReleases {
    pub fn new() -> Self {
        Self::with_transport(Box::new(Ureq::new()))
    }

    pub(crate) fn with_transport(transport: Box<dyn Transport>) -> Self {
        Self { transport }
    }

    /// Follows redirects by hand, so that each hop is checked and only the API sees the token.
    fn fetch(&self, url: &str, accept: &str, token: Option<&ReleaseToken>) -> Result<Response> {
        let mut url = url.to_owned();
        for _ in 0..=MAX_REDIRECTS {
            let host = github_host(&url)?;
            let mut headers = vec![("Accept", accept.to_owned())];
            if host == API_HOST {
                headers.push(("X-GitHub-Api-Version", "2022-11-28".to_owned()));
                if let Some(token) = token {
                    headers.push(("Authorization", format!("Bearer {}", token.secret())));
                }
            }
            let response = self
                .transport
                .get(&Request { url, headers })
                .map_err(|e| failed(format!("{host} can't be reached: {}", e.kind())))?;
            if !matches!(response.status, 301 | 302 | 303 | 307 | 308) {
                return check_status(response);
            }
            let location = response
                .header("location")
                .ok_or_else(|| failed("a redirect leads nowhere"))?;
            url = match location.strip_prefix('/') {
                Some(path) if !path.starts_with('/') => format!("https://{host}/{path}"),
                _ => location.to_owned(),
            };
        }
        Err(failed("too many redirects"))
    }

    fn json<T: DeserializeOwned>(&self, url: &str, token: Option<&ReleaseToken>) -> Result<T> {
        let response = self.fetch(url, API_ACCEPT, token)?;
        let mut bytes = Vec::new();
        response
            .body
            .take(MAX_PAGE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| failed(format!("the answer stopped: {}", e.kind())))?;
        if bytes.len() as u64 > MAX_PAGE_BYTES {
            return Err(failed("the answer is too large"));
        }
        serde_json::from_slice(&bytes).map_err(|_| failed("the answer can't be read"))
    }
}

impl Default for GitHubReleases {
    fn default() -> Self {
        Self::new()
    }
}

impl ReleaseSource for GitHubReleases {
    fn list(&self, repo: &RepoRef, token: Option<&ReleaseToken>) -> Result<Vec<Release>> {
        let mut releases = Vec::new();
        for page in 1..=MAX_PAGES {
            let url = format!("{API}/repos/{repo}/releases?per_page={PER_PAGE}&page={page}");
            let found: Vec<WireRelease> = self.json(&url, token)?;
            let last = found.len() < PER_PAGE;
            releases.extend(found.into_iter().map(Release::from));
            if last {
                break;
            }
        }
        Ok(releases)
    }

    fn by_tag(&self, repo: &RepoRef, tag: &str, token: Option<&ReleaseToken>) -> Result<Release> {
        // No tag is named so, and encoded or not they would walk the path.
        if matches!(tag, "" | "." | "..") {
            return Err(ExtensionError::ReleaseNotFound);
        }
        let url = format!("{API}/repos/{repo}/releases/tags/{}", encode(tag));
        Ok(self.json::<WireRelease>(&url, token)?.into())
    }

    fn download(
        &self,
        asset: &ReleaseAsset,
        token: Option<&ReleaseToken>,
        writer: &mut dyn Write,
        cancel: &AtomicBool,
    ) -> Result<()> {
        if asset.size > MAX_ASSET_BYTES {
            return Err(failed("the asset is larger than 2 GiB"));
        }
        // The browser address costs no API quota, but takes no token.
        let url = match token {
            Some(_) => &asset.api_url,
            None => &asset.browser_url,
        };
        let mut body = self.fetch(url, ASSET_ACCEPT, token)?.body;
        let mut buffer = vec![0; 64 * 1024];
        let mut written = 0u64;
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err(failed("cancelled"));
            }
            let read = match body.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(failed(format!("the download stopped: {}", e.kind()))),
            };
            written += read as u64;
            if written > asset.size {
                break;
            }
            writer.write_all(&buffer[..read])?;
        }
        if written != asset.size {
            return Err(failed("the asset's size does not match the release"));
        }
        Ok(())
    }
}

fn failed(reason: impl Into<String>) -> ExtensionError {
    ExtensionError::DownloadFailed(reason.into())
}

fn check_status(response: Response) -> Result<Response> {
    let used_up = response.header("x-ratelimit-remaining") == Some("0");
    Err(match response.status {
        200 => return Ok(response),
        403 | 429 if used_up => ExtensionError::RateLimited,
        401 => ExtensionError::Unauthorized,
        404 => ExtensionError::ReleaseNotFound,
        status => failed(format!("GitHub answered {status}")),
    })
}

/// The host of an `https` address of GitHub's, with no user name and the default port.
/// Anything unusual is refused rather than interpreted.
fn github_host(url: &str) -> Result<String> {
    let refused = || failed("refused an address that isn't GitHub over https");
    if url.chars().any(|c| !c.is_ascii_graphic() || c == '\\') {
        return Err(refused());
    }
    let rest = url.strip_prefix("https://").ok_or_else(refused)?;
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    let host = host.to_ascii_lowercase();
    // A user name or another port leaves an `@` or a `:` here.
    let plain = host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let known = host == "github.com"
        || host == API_HOST
        || host
            .strip_suffix(".githubusercontent.com")
            .is_some_and(|sub| !sub.is_empty());
    if plain && known {
        Ok(host)
    } else {
        Err(refused())
    }
}

fn encode(tag: &str) -> String {
    tag.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Deserialize)]
struct WireRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<DateTime<Utc>>,
    #[serde(default)]
    assets: Vec<WireAsset>,
}

#[derive(Deserialize)]
struct WireAsset {
    name: String,
    size: u64,
    url: String,
    browser_download_url: String,
}

impl From<WireRelease> for Release {
    fn from(wire: WireRelease) -> Self {
        Self {
            tag: wire.tag_name,
            draft: wire.draft,
            prerelease: wire.prerelease,
            published_at: wire.published_at.unwrap_or(DateTime::UNIX_EPOCH),
            assets: wire
                .assets
                .into_iter()
                .map(|a| ReleaseAsset {
                    name: a.name,
                    size: a.size,
                    api_url: a.url,
                    browser_url: a.browser_download_url,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
#[path = "github_tests.rs"]
mod tests;
