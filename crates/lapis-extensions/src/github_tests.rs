use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use super::*;

const TOKEN: &str = "ghp_secret";

type Answer = (u16, Vec<(String, String)>, Vec<u8>);

/// Answers in turn and keeps what was asked.
#[derive(Debug, Clone, Default)]
struct Fake(Arc<Mutex<(VecDeque<Answer>, Vec<Request>)>>);

impl Fake {
    fn answer(&self, status: u16, headers: &[(&str, &str)], body: &[u8]) {
        let headers = headers
            .iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect();
        self.0
            .lock()
            .unwrap()
            .0
            .push_back((status, headers, body.to_vec()));
    }

    fn redirect(&self, to: &str) {
        self.answer(302, &[("location", to)], b"");
    }

    fn asked(&self) -> Vec<Request> {
        self.0.lock().unwrap().1.clone()
    }

    fn releases(&self) -> GitHubReleases {
        GitHubReleases::with_transport(Box::new(self.clone()))
    }
}

impl Transport for Fake {
    fn get(&self, request: &Request) -> io::Result<Response> {
        let mut state = self.0.lock().unwrap();
        state.1.push(request.clone());
        let (status, headers, body) = state.0.pop_front().ok_or(io::ErrorKind::NotFound)?;
        Ok(Response {
            status,
            headers,
            body: Box::new(Cursor::new(body)),
        })
    }
}

fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v.as_str())
}

fn token() -> Option<ReleaseToken> {
    ReleaseToken::parse(Some(TOKEN.into())).unwrap()
}

fn asset(size: u64) -> ReleaseAsset {
    ReleaseAsset {
        name: "a.zip".into(),
        size,
        api_url: "https://api.github.com/repos/o/r/releases/assets/1".into(),
        browser_url: "https://github.com/o/r/releases/download/1/a.zip".into(),
    }
}

fn download(fake: &Fake, size: u64, token: Option<ReleaseToken>) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let cancel = AtomicBool::new(false);
    fake.releases()
        .download(&asset(size), token.as_ref(), &mut bytes, &cancel)?;
    Ok(bytes)
}

fn repo() -> RepoRef {
    RepoRef::parse("o/r").unwrap()
}

#[test]
fn only_the_api_is_shown_the_token() {
    for host in [
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
    ] {
        let fake = Fake::default();
        fake.redirect(&format!("https://{host}/file?sig=presigned"));
        fake.answer(200, &[], b"bytes");
        assert_eq!(download(&fake, 5, token()).unwrap(), b"bytes");

        let asked = fake.asked();
        assert_eq!(asked[0].url, asset(5).api_url);
        assert_eq!(
            header(&asked[0], "Authorization"),
            Some("Bearer ghp_secret")
        );
        assert_eq!(header(&asked[0], "Accept"), Some(ASSET_ACCEPT));
        assert_eq!(header(&asked[1], "Authorization"), None);
        let shown = format!("{asked:?}");
        assert!(
            !shown.contains(TOKEN) && !shown.contains("presigned"),
            "{shown}"
        );
    }

    let direct = Fake::default();
    direct.answer(200, &[], b"bytes");
    assert_eq!(download(&direct, 5, token()).unwrap(), b"bytes");
}

#[test]
fn without_a_token_the_browser_address_is_used() {
    let fake = Fake::default();
    fake.redirect("https://objects.githubusercontent.com/file");
    fake.answer(200, &[], b"bytes");
    download(&fake, 5, None).unwrap();

    let asked = fake.asked();
    assert_eq!(asked[0].url, asset(5).browser_url);
    assert!(asked.iter().all(|r| header(r, "Authorization").is_none()));
}

#[test]
fn a_redirect_elsewhere_is_refused() {
    for to in [
        "https://evil.example/x",
        "http://github.com/x",
        "https://user@github.com/x",
        "https://github.com:8443/x",
        "https://evil.example\\@github.com/x",
        "https://githubusercontent.com.evil.example/x",
        "https://.githubusercontent.com/x",
        "//evil.example/x",
    ] {
        let fake = Fake::default();
        fake.redirect(to);
        fake.answer(200, &[], b"x");
        let error = download(&fake, 1, token()).unwrap_err();
        assert!(matches!(error, ExtensionError::DownloadFailed(_)), "{to}");
        assert_eq!(fake.asked().len(), 1, "{to}");
    }
}

#[test]
fn five_redirects_are_followed_and_no_more() {
    let five = Fake::default();
    (0..5).for_each(|_| five.redirect("/again"));
    five.answer(200, &[], b"x");
    assert_eq!(download(&five, 1, None).unwrap(), b"x");
    assert_eq!(five.asked()[1].url, "https://github.com/again");

    let six = Fake::default();
    (0..6).for_each(|_| six.redirect("/again"));
    six.answer(200, &[], b"x");
    assert!(download(&six, 1, None).is_err());
}

#[test]
fn the_size_must_be_the_releases() {
    for (body, size) in [
        (&b"four"[..], 5),
        (b"four", 3),
        (b"", MAX_ARCHIVE_BYTES + 1),
    ] {
        let fake = Fake::default();
        fake.answer(200, &[], body);
        assert!(download(&fake, size, None).is_err(), "{size}");
    }

    let fake = Fake::default();
    fake.answer(200, &[], b"four");
    let cancel = AtomicBool::new(true);
    let cancelled = fake
        .releases()
        .download(&asset(4), None, &mut Vec::new(), &cancel);
    assert!(cancelled.is_err());
}

#[test]
fn pages_are_read_until_a_short_one_and_are_capped() {
    let one = r#"{"tag_name":"1","published_at":"2026-01-01T00:00:00Z","assets":[
        {"name":"a","size":1,"url":"u","browser_download_url":"b"}]}"#;
    let full = format!("[{}]", vec![one; PER_PAGE].join(","));
    let fake = Fake::default();
    fake.answer(200, &[], full.as_bytes());
    fake.answer(
        200,
        &[],
        br#"[{"tag_name":"d","draft":true,"published_at":null}]"#,
    );
    let releases = fake.releases().list(&repo(), token().as_ref()).unwrap();
    assert_eq!(releases.len(), PER_PAGE + 1);
    assert_eq!(releases[0].assets[0].api_url, "u");
    let second = &fake.asked()[1].url;
    assert!(second.ends_with("/repos/o/r/releases?per_page=100&page=2"));

    let endless = Fake::default();
    (0..=MAX_PAGES).for_each(|_| endless.answer(200, &[], full.as_bytes()));
    endless.releases().list(&repo(), None).unwrap();
    assert_eq!(endless.asked().len(), MAX_PAGES);

    let huge = Fake::default();
    huge.answer(200, &[], &vec![b' '; MAX_PAGE_BYTES as usize + 1]);
    let error = huge.releases().list(&repo(), None).unwrap_err();
    assert!(error.to_string().contains("too large"), "{error}");
}

#[test]
fn a_tag_is_encoded_into_the_path() {
    let fake = Fake::default();
    fake.answer(200, &[], br#"{"tag_name":"a/b c?"}"#);
    fake.releases().by_tag(&repo(), "a/b c?", None).unwrap();
    assert!(fake.asked()[0].url.ends_with("/releases/tags/a%2Fb%20c%3F"));
    assert!(fake.releases().by_tag(&repo(), "..", None).is_err());
}

#[test]
fn statuses_become_errors_that_hold_nothing() {
    type Case = (u16, &'static [(&'static str, &'static str)], &'static str);
    let cases: [Case; 6] = [
        (401, &[], "refused the token"),
        (403, &[("x-ratelimit-remaining", "0")], "rate limit"),
        (429, &[("x-ratelimit-remaining", "0")], "rate limit"),
        (403, &[("x-ratelimit-remaining", "9")], "answered 403"),
        (404, &[], "private repository needs a token"),
        (500, &[], "answered 500"),
    ];
    for (status, headers, text) in cases {
        let fake = Fake::default();
        fake.answer(status, headers, b"body of ghp_secret");
        let error = fake.releases().list(&repo(), token().as_ref()).unwrap_err();
        let shown = format!("{error} {error:?}");
        assert!(shown.contains(text), "{status}: {shown}");
        assert!(
            !shown.contains(TOKEN) && !shown.contains("body of"),
            "{shown}"
        );
    }
}
