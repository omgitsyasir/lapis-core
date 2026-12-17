//! After every flow of the documents, no secret key is anywhere but the keychain, and no
//! document's content is in an error or a diagnostic.

use lapis_domain::{base64url_decode, base64url_encode};

use super::friend_helpers_tests::{Friend, png, register};
use super::link_tests::{FakeLink, first_publication};
use super::relay::build_request;
use crate::user_identity::api::require_ready;
use crate::user_identity::keys::{SERVICE, USER_KEY_ACCOUNT, USER_KEY_NEXT_ACCOUNT};
use crate::user_identity::test_support::{Dev, TestClock, hex};
use crate::{DiagnosticFilter, ProfileInput, SecretStore};

const NAME: &str = "Sentinelname";
const STATUS: &str = "sentinel status text";

fn secret(dev: &Dev) -> Vec<u8> {
    let text = dev.secrets.get(SERVICE, USER_KEY_ACCOUNT).unwrap().unwrap();
    base64url_decode(&text).unwrap()
}

fn base32(bytes: &[u8]) -> String {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let bit = |i: usize| bytes.get(i / 8).map_or(0, |b| (b >> (7 - i % 8)) & 1);
    (0..(bytes.len() * 8).div_ceil(5))
        .map(|group| {
            let value = (0..5).fold(0, |v, i| v * 2 + usize::from(bit(group * 5 + i)));
            char::from(alphabet[value])
        })
        .collect()
}

fn forms(key: &[u8]) -> Vec<Vec<u8>> {
    let url = base64url_encode(key);
    let standard = url.replace('-', "+").replace('_', "/");
    let upper = hex(key).to_uppercase();
    let mut forms: Vec<Vec<u8>> = [hex(key), upper, url, standard, base32(key)]
        .into_iter()
        .map(String::into_bytes)
        .collect();
    forms.push(key.to_vec());
    forms
}

fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[tokio::test]
async fn nothing_secret_leaks() {
    let (x, y) = (Dev::new().await, Dev::new().await);
    x.engine.create_identity().await.unwrap();
    y.engine.create_identity().await.unwrap();
    let old = require_ready(&x.engine.shared()).unwrap();
    let own = require_ready(&y.engine.shared()).unwrap();
    register(&y, &old.user_id, &old.public_key);
    let link = FakeLink::new();
    link.attach(&x.engine).await;
    link.attach(&y.engine).await;
    link.befriend(&old.user_id, &own.user_id);
    first_publication(&x.engine).await;
    let mut events = y.engine.subscribe();
    let mut own_events = x.engine.subscribe();
    let mut keys = vec![secret(&x), secret(&y)];

    let input = ProfileInput {
        display_name: NAME.into(),
        status_text: Some(STATUS.into()),
        accent: None,
    };
    x.engine.set_profile(input).await.unwrap();
    x.engine.set_avatar(png(30_000)).await.unwrap();
    while link.pump().await {}
    x.engine.rotate_user_key().await.unwrap();
    keys.push(secret(&x));
    while link.pump().await {}
    let new_id = require_ready(&x.engine.shared()).unwrap().user_id;
    y.engine
        .accept_rotation(old.user_id.as_str(), new_id.as_str())
        .await
        .unwrap();
    let friend = Friend::new(&TestClock::new());
    register(&y, &friend.id, &friend.key.public());
    let token = friend.sign(lapis_domain::KIND_FRIEND_TOKEN, b"{}");
    let request = build_request(&y.engine.shared(), &friend.id, &old.user_id, token).unwrap();

    let mut errors = Vec::new();
    let mut refused = friend.profile("Ab\u{202E}c");
    errors.push(friend.send(&y, &refused).await.unwrap_err().to_string());
    refused = friend.doc(
        "profile",
        serde_json::json!({"displayName": NAME, "accent": STATUS}),
    );
    errors.push(friend.send(&y, &refused).await.unwrap_err().to_string());
    for _ in 0..40 {
        let again = friend.profile(NAME);
        let _ = friend.send(&y, &again).await;
    }
    let next = x.secrets.get(SERVICE, USER_KEY_NEXT_ACCOUNT).unwrap();
    assert!(next.is_none());

    let mut texts = vec![request.message, errors.join("\n").into_bytes()];
    let mut logged = Vec::new();
    for (dev, events) in [(&x, &mut own_events), (&y, &mut events)] {
        let filter = DiagnosticFilter::default();
        let found = dev.engine.diagnostics(filter).await.unwrap();
        logged.push(serde_json::to_vec(&found).unwrap());
        while let Ok(event) = events.try_recv() {
            texts.push(format!("{event:?}").into_bytes());
        }
        let data_dir = dev.engine.shared().data_dir.clone();
        dev.engine.shutdown().await;
        for file in ["records.db", "records.db-wal"] {
            let path = data_dir.join(file);
            texts.push(std::fs::read(path).unwrap_or_default());
        }
    }
    for key in &keys {
        for (i, form) in forms(key).iter().enumerate() {
            let found = texts.iter().chain(&logged).any(|text| holds(text, form));
            assert!(!found, "a secret key leaked in form {i}");
        }
    }
    for content in [NAME, STATUS] {
        for text in logged.iter().chain([&errors.join("\n").into_bytes()]) {
            assert!(
                !holds(text, content.as_bytes()),
                "content in an error or a log"
            );
        }
    }
    let database = texts.iter().any(|text| holds(text, NAME.as_bytes()));
    assert!(database, "the search does see what is stored");
}
