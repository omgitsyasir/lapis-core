//! What the tests of the documents share: a recording sink, the kind of a message, and a
//! seeded game.

use std::sync::{Arc, Mutex};

use lapis_domain::{SignedEnvelope, Wire, parse_wire};

use super::sink::{Audience, DocumentSink, Outbound};
use crate::LapisEngine;

/// The kind of an envelope message; `forward` and `lastSeen` name themselves.
pub(crate) fn kind_of(bytes: &[u8]) -> String {
    match parse_wire(bytes) {
        Ok(Wire::Envelope(envelope)) => envelope.kind,
        Ok(Wire::Forward { .. }) => "forward".to_owned(),
        Ok(Wire::LastSeen(_)) => "lastSeen".to_owned(),
        Err(_) => "invalid".to_owned(),
    }
}

/// A sink that keeps what it was given.
#[derive(Debug, Default)]
pub(crate) struct Recorder {
    sent: Mutex<Vec<Outbound>>,
}

impl Recorder {
    pub(crate) fn new() -> Arc<Self> {
        Arc::default()
    }

    pub(crate) fn sent(&self) -> Vec<Outbound> {
        self.sent.lock().unwrap().clone()
    }

    /// How many messages of `kind` went to `audience`.
    pub(crate) fn count(&self, audience: &Audience, kind: &str) -> usize {
        let sent = self.sent.lock().unwrap();
        sent.iter()
            .filter(|out| out.audience == *audience && kind_of(&out.message) == kind)
            .count()
    }

    pub(crate) fn clear(&self) {
        self.sent.lock().unwrap().clear();
    }
}

impl DocumentSink for Recorder {
    fn send(&self, out: Outbound) {
        self.sent.lock().unwrap().push(out);
    }
}

/// The kind of what a message carries.
pub(crate) fn kind_of_message(out: &Outbound) -> String {
    kind_of(&out.message)
}

/// The envelope of a message.
pub(crate) fn envelope_of(out: &Outbound) -> SignedEnvelope {
    match parse_wire(&out.message) {
        Ok(Wire::Envelope(envelope)) => envelope,
        other => panic!("not an envelope: {other:?}"),
    }
}

pub(crate) fn at(day: u32) -> chrono::DateTime<chrono::Utc> {
    use chrono::TimeZone;
    chrono::Utc.with_ymd_and_hms(2026, 1, day, 0, 0, 0).unwrap()
}

/// An installed game named `canonical` and `title` with `seconds` of play on day `day`.
pub(crate) fn seed_game(
    bed: &crate::test_support::Bed,
    app: u64,
    canonical: &str,
    title: &str,
    seconds: u64,
    day: u32,
) -> uuid::Uuid {
    bed.seed(app, |game| {
        game.canonical_id = lapis_domain::CanonicalId::parse(canonical).unwrap();
        game.title = title.to_owned();
        game.playtime.record_session("pc", at(day), seconds);
    })
}

/// Waits until the engine has published its first presence and stats, which it does once the
/// identity is ready, so that a test that counts what is sent starts from a quiet engine.
pub(crate) async fn first_publication(engine: &LapisEngine) {
    let inner = engine.shared();
    crate::test_support::wait_until(|| {
        let (presence, stats) = inner.documents.published();
        presence.is_some() && stats.is_some()
    })
    .await;
}
