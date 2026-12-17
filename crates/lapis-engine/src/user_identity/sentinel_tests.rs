//! The user's secret key must appear nowhere but the keychain: not in the records, the op log,
//! the log, the events or an error.

use std::fs;
use std::path::Path;

use lapis_domain::{Base32Case, DiagnosticFilter, VersionVector, base32_encode, base64url_encode};

use super::keys::load_user_key;
use super::test_support::{Dev, hex};
use crate::{EngineError, EngineEvent};

/// Standard base64 with and without padding, from the url form.
fn standard_base64(bytes: &[u8]) -> [String; 2] {
    let plain = base64url_encode(bytes).replace('-', "+").replace('_', "/");
    let padded = format!("{plain}{}", "=".repeat((4 - plain.len() % 4) % 4));
    [plain, padded]
}

/// Every way the secret could be written down.
fn needles(secret: &[u8; 32]) -> Vec<(String, Vec<u8>)> {
    let mut found = vec![
        ("hex".to_owned(), hex(secret).into_bytes()),
        ("HEX".to_owned(), hex(secret).to_uppercase().into_bytes()),
        (
            "base64url".to_owned(),
            base64url_encode(secret).into_bytes(),
        ),
        (
            "base32".to_owned(),
            base32_encode(secret, Base32Case::Lower).into_bytes(),
        ),
        (
            "BASE32".to_owned(),
            base32_encode(secret, Base32Case::Upper).into_bytes(),
        ),
        ("raw".to_owned(), secret.to_vec()),
    ];
    found.extend(standard_base64(secret).map(|text| ("base64".to_owned(), text.into_bytes())));
    found
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn files_under(folder: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    for entry in fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_under(&path, out);
        } else if let Ok(bytes) = fs::read(&path) {
            out.push((path.display().to_string(), bytes));
        }
    }
}

fn describe(error: &EngineError) -> String {
    let json = serde_json::to_string(error).unwrap();
    format!("{error} | {error:?} | {json}")
}

fn drain(events: &mut tokio::sync::broadcast::Receiver<EngineEvent>) -> String {
    let mut text = String::new();
    while let Ok(event) = events.try_recv() {
        text.push_str(&format!(
            "{event:?} {}\n",
            serde_json::to_string(&event).unwrap()
        ));
    }
    text
}

#[test]
fn the_search_finds_what_it_is_looking_for() {
    let secret = [0x5au8; 32];
    for (name, needle) in needles(&secret) {
        let mut hay = b"some bytes ".to_vec();
        hay.extend_from_slice(&needle);
        assert!(contains(&hay, &needle), "{name}");
        assert!(!contains(b"nothing here", &needle), "{name}");
    }
}

#[tokio::test]
async fn secret_never_leaks() {
    let (a, c) = (Dev::new().await, Dev::new().await);
    let mut a_events = a.engine.subscribe();
    let mut errors: Vec<EngineError> = Vec::new();
    macro_rules! fails {
        ($call:expr) => {
            errors.push($call.await.unwrap_err())
        };
    }

    a.engine.create_identity().await.unwrap();
    fails!(a.engine.create_identity());
    c.secrets.set_unavailable(true);
    fails!(c.engine.create_identity());

    let secret = *load_user_key(&*a.engine.shared().identity.secrets)
        .unwrap()
        .unwrap()
        .secret();
    let mut haystacks: Vec<(String, Vec<u8>)> = Vec::new();
    for dev in [&a, &c] {
        files_under(&dev.bed.path("data"), &mut haystacks);
        let batch = dev
            .engine
            .export_changes(VersionVector::new(), None)
            .await
            .unwrap();
        haystacks.push(("ops".into(), serde_json::to_vec(&batch).unwrap()));
        let log = dev
            .engine
            .diagnostics(DiagnosticFilter::default())
            .await
            .unwrap();
        haystacks.push(("diagnostics".into(), format!("{log:?}").into_bytes()));
        haystacks.push(("diagnostics json".into(), serde_json::to_vec(&log).unwrap()));
        let state = dev.engine.identity().await;
        haystacks.push(("state".into(), format!("{state:?}").into_bytes()));
    }
    haystacks.push(("events a".into(), drain(&mut a_events).into_bytes()));
    let errors: Vec<String> = errors.iter().map(describe).collect();
    haystacks.push(("errors".into(), errors.join("\n").into_bytes()));
    assert_eq!(errors.len(), 2);
    // The records really are among what was searched.
    assert!(
        haystacks
            .iter()
            .any(|(name, bytes)| name.ends_with("records.db") && !bytes.is_empty())
    );

    for (name, needle) in needles(&secret) {
        for (place, hay) in &haystacks {
            assert!(!contains(hay, &needle), "{name} found in {place}");
        }
    }
}
