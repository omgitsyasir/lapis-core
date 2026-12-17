//! Every file of `protocol/v1/fixtures/identity/documents/` loads, parses with the domain
//! formats and re-encodes to the same bytes. The engine verifies the signatures.

use serde_json::Value;

use crate::*;

macro_rules! fixture {
    ($name:literal) => {
        serde_json::from_str::<Value>(include_str!(concat!(
            "../../../protocol/v1/fixtures/identity/documents/",
            $name,
            ".json"
        )))
        .unwrap()
    };
}

fn envelope(fixture: &Value) -> SignedEnvelope {
    let envelope: SignedEnvelope = serde_json::from_value(fixture["envelope"].clone()).unwrap();
    envelope.check().unwrap();
    assert_eq!(
        envelope.payload_bytes().unwrap(),
        fixture["payloadJson"].as_str().unwrap().as_bytes()
    );
    assert_eq!(
        serde_json::to_vec(&envelope).unwrap().len() as u64,
        fixture["envelopeBytes"].as_u64().unwrap()
    );
    envelope
}

#[test]
fn the_profile_fixture_parses_and_re_encodes() {
    let fixture = fixture!("profile");
    let envelope = envelope(&fixture);
    assert_eq!(envelope.kind, KIND_PROFILE);
    let payload = envelope.payload_bytes().unwrap();
    let profile = ProfilePayload::from_payload(&payload).unwrap();
    assert_eq!(profile.to_payload().unwrap(), payload);
    assert_eq!(profile.display_name, "Ada");
    assert_eq!(profile.accent.as_deref(), Some("#3366cc"));
    let avatar = profile.avatar.unwrap();
    let png = fixture!("avatar-png");
    assert_eq!(avatar.hash, png["png"]["hash"].as_str().unwrap());
    assert!(!profile.relay.stats);
}

#[test]
fn the_presence_stats_and_settings_fixtures_parse_and_re_encode() {
    let presence = fixture!("presence");
    let payload = envelope(&presence).payload_bytes().unwrap();
    let parsed = PresencePayload::from_payload(&payload).unwrap();
    assert_eq!(parsed.to_payload().unwrap(), payload);
    assert_eq!(parsed.state, PresenceState::InGame);
    assert!(!String::from_utf8(payload).unwrap().contains("deviceId"));

    let stats = fixture!("stats");
    let payload = envelope(&stats).payload_bytes().unwrap();
    let parsed = StatsPayload::from_payload(&payload).unwrap();
    assert_eq!(parsed.to_payload().unwrap(), payload);
    assert_eq!(parsed.games.len(), 2);
    assert!(
        parsed
            .games
            .windows(2)
            .all(|w| w[0].seconds >= w[1].seconds)
    );

    let settings = fixture!("identity-settings");
    let envelope = envelope(&settings);
    assert_eq!(envelope.kind, KIND_IDENTITY_SETTINGS);
    let payload = envelope.payload_bytes().unwrap();
    let parsed = IdentitySettingsPayload::from_payload(&payload).unwrap();
    assert_eq!(parsed.to_payload().unwrap(), payload);
    assert_eq!(parsed.device_visibility, DeviceVisibility::Name);
}

#[test]
fn the_rotation_fixture_parses_and_both_keys_name_their_user_ids() {
    let fixture = fixture!("key-rotation");
    let outer = envelope(&fixture);
    assert_eq!(outer.kind, KIND_KEY_ROTATION);
    let payload = outer.payload_bytes().unwrap();
    let rotation = KeyRotationPayload::from_payload(&payload).unwrap();
    assert_eq!(rotation.to_payload().unwrap(), payload);
    assert_eq!(rotation.old_user_id, outer.user_id);
    assert_eq!(rotation.accept.kind, KIND_KEY_ROTATION_ACCEPT);
    assert_eq!(
        rotation.accept.payload_bytes().unwrap(),
        fixture["acceptPayloadJson"].as_str().unwrap().as_bytes()
    );
    let hex_key = fixture["newPublicKeyHex"].as_str().unwrap();
    let key: Vec<u8> = (0..hex_key.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex_key[i..i + 2], 16).unwrap())
        .collect();
    assert_eq!(rotation.new_key().unwrap().to_vec(), key);
}

#[test]
fn the_chunk_fixture_decodes_to_the_avatar_fixture() {
    let fixture = fixture!("avatar-chunk");
    let envelope: SignedEnvelope = serde_json::from_value(fixture["envelope"].clone()).unwrap();
    envelope.check().unwrap();
    assert_eq!(envelope.kind, KIND_AVATAR_CHUNK);
    let frame = envelope.payload_bytes().unwrap();
    let (header, raw) = decode_chunk_payload(&frame).unwrap();
    assert_eq!(
        serde_json::to_string(&header).unwrap(),
        fixture["payloadJson"].as_str().unwrap()
    );
    let png = fixture!("avatar-png");
    assert_eq!(hex_of(raw), png["png"]["hex"].as_str().unwrap());
    assert_eq!(header.hash, png["png"]["hash"].as_str().unwrap());
    assert_eq!(hex_of(&frame), fixture["payloadHex"].as_str().unwrap());
    let info = inspect_avatar(raw).unwrap();
    assert_eq!(info.hash, header.hash);
    assert!(frame.contains(&b'\n'));
}

fn hex_of(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn the_wire_limits_fixture_matches_the_constants_and_the_worst_cases() {
    let fixture = fixture!("wire-limits");
    let number = |name: &str| fixture[name].as_u64().unwrap() as usize;
    assert_eq!(number("maxEnvelopeBytes"), MAX_ENVELOPE_BYTES);
    assert_eq!(number("maxWireBytes"), MAX_WIRE_BYTES);
    assert_eq!(
        number("maxDocumentPayloadBytes"),
        MAX_DOCUMENT_PAYLOAD_BYTES
    );
    assert_eq!(number("avatarMaxBytes"), AVATAR_MAX_BYTES);
    assert_eq!(number("avatarMaxDimension"), AVATAR_MAX_DIMENSION as usize);
    assert_eq!(number("chunkRawBytes"), CHUNK_BYTES);
    assert_eq!(number("maxChunks"), MAX_CHUNKS);
    assert_eq!(
        number("maxWireBase64Characters"),
        base64url_encode(&vec![0u8; MAX_WIRE_BYTES]).len()
    );
    // The same worst cases, measured here with a placeholder signature of the same length.
    let user = UserId::from_public_key(&[3; 32]);
    let header = ChunkHeader {
        version: Hlc::new(1_700_000_000_000, 1).to_string(),
        issued_at_ms: 1_700_000_000_000,
        hash: "ab".repeat(32),
        index: 11,
        count: 12,
    };
    let frame = encode_chunk_payload(&header, &vec![0xFF; CHUNK_BYTES]).unwrap();
    let chunk = SignedEnvelope::new(KIND_AVATAR_CHUNK, user.clone(), &frame, &[0xFF; 64]);
    assert_eq!(
        serde_json::to_vec(&chunk).unwrap().len(),
        number("maxChunkEnvelopeBytes")
    );
    let document = vec![b'a'; MAX_DOCUMENT_PAYLOAD_BYTES];
    let document = SignedEnvelope::new(KIND_KEY_ROTATION, user, &document, &[0xFF; 64]);
    assert_eq!(
        serde_json::to_vec(&document).unwrap().len(),
        number("maxDocumentEnvelopeBytes")
    );
    assert!(number("maxChunkEnvelopeBytes") <= MAX_ENVELOPE_BYTES);
    assert!(number("maxDocumentEnvelopeBytes") <= MAX_ENVELOPE_BYTES);
}
