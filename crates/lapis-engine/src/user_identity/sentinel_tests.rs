//! The user's secret key and the passphrase must appear nowhere but the keychain: not in the
//! records, the op log, the log, the events or an error. The same holds for the one-time secret
//! of a join request, and the join code appears only where `begin_join` returns it.

use std::fs;
use std::path::Path;

use lapis_domain::{Base32Case, DiagnosticFilter, VersionVector, base32_encode, base64url_encode};

use super::keys::{load_join_secret, load_user_key};
use super::test_support::{Dev, PASSPHRASE, exchange, hex};
use crate::{EngineError, EngineEvent};

/// Standard base64 with and without padding, from the url form.
fn standard_base64(bytes: &[u8]) -> [String; 2] {
    let plain = base64url_encode(bytes).replace('-', "+").replace('_', "/");
    let padded = format!("{plain}{}", "=".repeat((4 - plain.len() % 4) % 4));
    [plain, padded]
}

/// Every way the secret and the passphrase could be written down.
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
        ("passphrase".to_owned(), PASSPHRASE.as_bytes().to_vec()),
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
    let (a, b) = (Dev::new().await, Dev::new().await);
    let mut a_events = a.engine.subscribe();
    let mut b_events = b.engine.subscribe();
    let mut errors: Vec<EngineError> = Vec::new();
    macro_rules! fails {
        ($call:expr) => {
            errors.push($call.await.unwrap_err())
        };
    }

    fails!(a.engine.revoke_device("some-device"));
    fails!(a.engine.export_recovery_kit(PASSPHRASE.into()));
    a.engine.create_identity().await.unwrap();
    fails!(a.engine.create_identity());
    fails!(a.engine.export_recovery_kit("short".into()));
    let kit = a
        .engine
        .export_recovery_kit(PASSPHRASE.into())
        .await
        .unwrap();
    fails!(
        b.engine
            .restore_identity(kit.text.clone(), "the wrong passphrase".into())
    );
    fails!(
        b.engine
            .restore_identity("not a kit".into(), PASSPHRASE.into())
    );
    b.engine
        .restore_identity(kit.text.clone(), PASSPHRASE.into())
        .await
        .unwrap();
    fails!(b.engine.restore_identity(kit.text, PASSPHRASE.into()));
    exchange(&a.engine, &b.engine).await;
    fails!(a.engine.revoke_device(&a.id));
    a.engine.revoke_device(&b.id).await.unwrap();
    exchange(&a.engine, &b.engine).await;
    fails!(b.engine.export_recovery_kit(PASSPHRASE.into()));
    fails!(b.engine.revoke_device(&a.id));
    let c = Dev::new().await;
    c.secrets.set_unavailable(true);
    fails!(c.engine.create_identity());

    // A join: a wrong code, then the right one, typed the way a person would.
    let d = Dev::new().await;
    let mut d_events = d.engine.subscribe();
    let request = d.engine.begin_join().await.unwrap();
    let join_secret = *load_join_secret(&*d.secrets, &request.request_id)
        .unwrap()
        .unwrap();
    exchange(&a.engine, &d.engine).await;
    fails!(a.engine.approve_join(&request.request_id, "AAAAA-AAAAA"));
    let typed = request.code.replace('-', "").to_lowercase();
    a.engine
        .approve_join(&request.request_id, &typed)
        .await
        .unwrap();
    exchange(&a.engine, &d.engine).await;
    assert!(d.has_key() && d.entries() == ["user-key"]);

    let secret = *load_user_key(&*a.secrets).unwrap().unwrap().secret();
    let mut haystacks: Vec<(String, Vec<u8>)> = Vec::new();
    for dev in [&a, &b, &c, &d] {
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
    haystacks.push(("events b".into(), drain(&mut b_events).into_bytes()));
    haystacks.push(("events d".into(), drain(&mut d_events).into_bytes()));
    let errors: Vec<String> = errors.iter().map(describe).collect();
    haystacks.push(("errors".into(), errors.join("\n").into_bytes()));
    assert_eq!(errors.len(), 12);
    // The records really are among what was searched.
    assert!(
        haystacks
            .iter()
            .any(|(name, bytes)| name.ends_with("records.db") && !bytes.is_empty())
    );

    let mut wanted = needles(&secret);
    // The one-time secret in every form, and the code as shown, typed or without its dash.
    let one_time = needles(&join_secret)
        .into_iter()
        .filter(|(n, _)| n != "passphrase");
    wanted.extend(one_time.map(|(name, bytes)| (format!("one-time {name}"), bytes)));
    for code in [request.code.clone(), request.code.replace('-', "")] {
        wanted.push(("code".into(), code.clone().into_bytes()));
        wanted.push(("code, lower case".into(), code.to_lowercase().into_bytes()));
    }
    for (name, needle) in wanted {
        for (place, hay) in &haystacks {
            assert!(!contains(hay, &needle), "{name} found in {place}");
        }
    }
}
