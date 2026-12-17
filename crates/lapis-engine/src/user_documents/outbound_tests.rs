//! The size caps on what is sent, and what a friend is sent of the profile.

use lapis_domain::{
    ChunkHeader, MAX_ENVELOPE_BYTES, MAX_WIRE_BYTES, SignedEnvelope, UserId, Wire,
    decode_chunk_payload, parse_wire,
};

use super::publication;
use crate::user_documents::codes::DocumentError;
use crate::user_documents::fixtures_build::read;
use crate::user_documents::link_tests::{
    FakeLink, Recorder, envelope_of, first_publication, kind_of_message,
};
use crate::user_documents::sink::{Audience, Outbound};
use crate::user_identity::api::require_ready;
use crate::user_identity::test_support::{Dev, unhex};
use crate::{IdentityState, ProfileInput};

fn user_of(dev_state: IdentityState) -> UserId {
    match dev_state {
        IdentityState::Ready { user_id, .. } => user_id,
        IdentityState::None => panic!("no identity"),
    }
}

/// An envelope whose serialized form is exactly `target` bytes, or the first one over it.
fn envelope_of_size(user: &UserId, target: usize) -> SignedEnvelope {
    let build = |n: usize| SignedEnvelope::new("profile", user.clone(), &vec![b'a'; n], &[7; 64]);
    let size = |n: usize| serde_json::to_vec(&build(n)).unwrap().len();
    let (mut low, mut high) = (0usize, target);
    while low < high {
        let mid = (low + high) / 2;
        if size(mid) < target {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    build(low)
}

/// The largest envelope within the cap.
fn largest_envelope(user: &UserId) -> SignedEnvelope {
    let over = envelope_of_size(user, MAX_ENVELOPE_BYTES + 1);
    let payload = over.payload_bytes().unwrap();
    // One byte of payload fewer is at most as big, and within the cap.
    let mut n = payload.len();
    loop {
        let candidate = SignedEnvelope::new("profile", user.clone(), &vec![b'a'; n], &[7; 64]);
        if serde_json::to_vec(&candidate).unwrap().len() <= MAX_ENVELOPE_BYTES {
            return candidate;
        }
        n -= 1;
    }
}

fn error_code(error: DocumentError) -> &'static str {
    crate::EngineError::from(error).code
}

#[tokio::test]
async fn an_envelope_over_34_kib_is_too_large_and_the_sink_is_never_called() {
    let dev = Dev::new().await;
    let state = dev.engine.create_identity().await.unwrap();
    let user = user_of(state);
    first_publication(&dev.engine).await;
    let recorder = Recorder::new();
    let docs = &dev.engine.shared().documents;
    docs.attach_sink(recorder.clone());

    let over = envelope_of_size(&user, MAX_ENVELOPE_BYTES + 1);
    assert_eq!(serde_json::to_vec(&over).unwrap().len(), 34_817);
    let sent = || -> Result<(), DocumentError> {
        docs.send(Outbound::from_envelope(Audience::Friends, &over, None)?);
        Ok(())
    };
    assert_eq!(error_code(sent().unwrap_err()), "document.tooLarge");

    let wire = || -> Result<(), DocumentError> {
        let bytes = vec![b'x'; MAX_WIRE_BYTES + 1];
        docs.send(Outbound::from_wire(Audience::Friends, bytes, None)?);
        Ok(())
    };
    assert_eq!(error_code(wire().unwrap_err()), "friends.tooLarge");
    assert_eq!(MAX_WIRE_BYTES, 47_104);
    assert!(recorder.sent().is_empty());

    // Exactly the cap is fine.
    assert!(Outbound::from_wire(Audience::Friends, vec![b'x'; MAX_WIRE_BYTES], None).is_ok());
    let largest = largest_envelope(&user);
    assert!(Outbound::from_envelope(Audience::Friends, &largest, None).is_ok());
}

#[tokio::test]
async fn a_forwarded_maximum_envelope_passes_and_arrives_intact() {
    let (a1, a2) = crate::user_identity::test_support::pair().await;
    let link = FakeLink::new();
    let one = link.attach(&a1.engine).await;
    let two = link.attach(&a2.engine).await;
    let user = user_of(a1.engine.identity().await.unwrap());
    let other = Dev::new().await;
    let friend = user_of(other.engine.create_identity().await.unwrap());
    let inner = serde_json::to_vec(&largest_envelope(&user)).unwrap();
    assert!(inner.len() <= MAX_ENVELOPE_BYTES);

    let out = Outbound::forward(&friend, &inner, None).unwrap();
    assert!(out.message.len() <= MAX_WIRE_BYTES, "{}", out.message.len());
    a1.engine.shared().documents.send(out);
    assert!(link.pump().await);
    let got = link.received(two);
    assert_eq!(got.len(), 1);
    assert!(link.received(one).is_empty());
    match parse_wire(&got[0]).unwrap() {
        Wire::Forward { to, message } => {
            assert_eq!(to, friend);
            assert_eq!(message, inner);
        }
        other => panic!("{other:?}"),
    }
}

fn big_png(size: usize) -> Vec<u8> {
    let mut bytes = unhex(read("avatar-png")["png"]["hex"].as_str().unwrap());
    bytes.resize(size, 7);
    bytes
}

#[tokio::test]
async fn publication_sends_the_profile_before_its_chunks() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    first_publication(&dev.engine).await;
    let recorder = Recorder::new();
    dev.engine.shared().documents.attach_sink(recorder.clone());
    dev.engine
        .set_profile(ProfileInput {
            display_name: "Ada".into(),
            ..ProfileInput::default()
        })
        .await
        .unwrap();
    // A changed profile goes out on its own: the presence and stats are not sent again.
    let kinds: Vec<_> = recorder.sent().iter().map(kind_of_message).collect();
    assert_eq!(kinds, ["profile"]);
    recorder.clear();

    let bytes = big_png(60_000);
    let avatar = dev.engine.set_avatar(bytes.clone()).await.unwrap();
    let sent = recorder.sent();
    let kinds: Vec<_> = sent.iter().map(kind_of_message).collect();
    let chunks = bytes.len().div_ceil(24_576);
    assert_eq!(chunks, 3);
    // The profile, then its chunks in order.
    assert_eq!(kinds[0], "profile");
    assert_eq!(kinds.len(), 1 + chunks);
    assert!(kinds[1..=chunks].iter().all(|k| k == "avatarChunk"));
    // A hello carries what was published before as well.
    let hello = super::current_publication(&dev.engine.shared());
    let held: Vec<_> = hello.iter().map(kind_of_message).collect();
    assert_eq!(&held[1 + chunks..], ["presence", "stats"]);
    let mut joined = Vec::new();
    for (i, out) in sent[1..=chunks].iter().enumerate() {
        assert_eq!(out.audience, Audience::Friends);
        assert!(out.message.len() <= MAX_ENVELOPE_BYTES);
        let payload = envelope_of(out).payload_bytes().unwrap();
        let (header, raw): (ChunkHeader, &[u8]) = decode_chunk_payload(&payload).unwrap();
        assert_eq!((header.index as usize, header.count as usize), (i, chunks));
        assert_eq!(header.hash, avatar.hash);
        joined.extend_from_slice(raw);
    }
    assert_eq!(joined, bytes);
}

#[tokio::test]
async fn the_largest_avatar_is_eleven_chunks_each_within_the_cap() {
    let dev = Dev::new().await;
    dev.engine.create_identity().await.unwrap();
    dev.engine
        .set_profile(ProfileInput {
            display_name: "Ada".into(),
            ..ProfileInput::default()
        })
        .await
        .unwrap();
    dev.engine.set_avatar(big_png(256 * 1024)).await.unwrap();
    let inner = dev.engine.shared();
    let view = require_ready(&inner).unwrap();
    let out = publication(&inner, &view).unwrap();
    assert_eq!(out.len(), 1 + 11 + 2);
    assert!(out.iter().all(|o| o.message.len() <= MAX_ENVELOPE_BYTES));
}

#[tokio::test]
async fn a_user_with_no_profile_has_nothing_to_send_and_a_hello_is_empty_without_identity() {
    let dev = Dev::new().await;
    assert!(super::current_publication(&dev.engine.shared()).is_empty());
    dev.engine.create_identity().await.unwrap();
    assert!(
        super::current_publication(&dev.engine.shared())
            .iter()
            .all(|o| kind_of_message(o) != "profile")
    );
}
