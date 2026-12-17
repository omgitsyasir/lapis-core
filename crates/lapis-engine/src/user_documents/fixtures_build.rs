//! Builds the signed document fixtures from the domain formats, so the files, the formats and
//! the signatures cannot drift apart. The keys are the RFC 8032 section 7.1 TEST 1 and TEST 2
//! keys: published, never for real use.

use std::path::PathBuf;

use lapis_domain::{
    AchievementCounts, AvatarFormat, AvatarRef, ChunkHeader, DeviceEntry, DeviceVisibility,
    GameRef, Hlc, IdentitySettings, IdentitySettingsPayload, KIND_AVATAR_CHUNK,
    KIND_IDENTITY_SETTINGS, KIND_KEY_ROTATION, KIND_KEY_ROTATION_ACCEPT, KIND_PRESENCE,
    KIND_PROFILE, KIND_STATS, KeyRotationPayload, PresencePayload, PresenceState, ProfilePayload,
    RareUnlock, RelaySettings, RotationAccept, SignedEnvelope, StatsGame, StatsPayload, StoreIdRef,
    base64url_encode, encode_chunk_payload,
};
use serde_json::{Value, json};

use crate::user_identity::keys::UserKey;
use crate::user_identity::test_support::{hex, unhex};

pub(super) const TEST_2: &str = "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb";
pub(super) const TEST_1: &str = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60";
const NOW: i64 = 1_700_000_000_000;
pub(super) const FILES: [&str; 7] = [
    "profile",
    "presence",
    "stats",
    "identity-settings",
    "key-rotation",
    "avatar-chunk",
    "wire-limits",
];

pub(super) fn dir() -> PathBuf {
    let root = env!("CARGO_MANIFEST_DIR");
    PathBuf::from(root).join("../../protocol/v1/fixtures/identity/documents")
}

pub(super) fn read(name: &str) -> Value {
    let text = std::fs::read_to_string(dir().join(format!("{name}.json"))).unwrap();
    serde_json::from_str(&text).unwrap()
}

pub(super) fn key(secret_hex: &str) -> UserKey {
    UserKey::from_secret(&unhex(secret_hex).try_into().unwrap())
}

fn version(counter: u32) -> Hlc {
    Hlc::new(1_700_000_000_000, counter)
}

fn fixture(description: &str, signer: &UserKey, secret: &str, envelope: &SignedEnvelope) -> Value {
    json!({
        "description": description,
        "secretKeyHex": secret,
        "publicKeyHex": hex(&signer.public()),
        "payloadJson": String::from_utf8_lossy(&envelope.payload_bytes().unwrap()),
        "envelope": envelope,
        "envelopeBytes": serde_json::to_vec(envelope).unwrap().len(),
    })
}

pub(super) fn write(name: &str, value: &Value) {
    let text = serde_json::to_string_pretty(value).unwrap() + "\n";
    std::fs::write(dir().join(format!("{name}.json")), text).unwrap();
}

fn avatar() -> (Vec<u8>, AvatarRef) {
    let png = read("avatar-png");
    let bytes = unhex(png["png"]["hex"].as_str().unwrap());
    let reference = AvatarRef {
        hash: png["png"]["hash"].as_str().unwrap().to_owned(),
        format: AvatarFormat::Png,
        size: u32::try_from(bytes.len()).unwrap(),
    };
    (bytes, reference)
}

pub(super) fn the_fixtures(user: &UserKey) -> Vec<(&'static str, Value)> {
    let secret = TEST_2;
    let sign = |kind: &str, payload: Vec<u8>| user.sign_envelope(kind, &payload).unwrap();
    let (avatar_bytes, avatar_ref) = avatar();

    let mut profile = ProfilePayload::new(version(1), NOW, "Ada");
    profile.status_text = "Playing something calm".into();
    profile.avatar = Some(avatar_ref.clone());
    profile.accent = Some("#3366cc".into());
    profile.store_ids = vec![StoreIdRef {
        namespace: "providera".into(),
        id: "12345".into(),
    }];
    profile.relay = RelaySettings {
        profile: true,
        stats: false,
    };
    let profile = sign(KIND_PROFILE, profile.to_payload().unwrap());

    let game = GameRef {
        canonical_id: "providera:100".into(),
        name: "Example Game".into(),
    };
    let presence = PresencePayload {
        version: version(2).to_string(),
        issued_at_ms: NOW,
        state: PresenceState::InGame,
        game: Some(game.clone()),
        last_seen_ms: NOW,
        devices: Some(vec![DeviceEntry {
            device_type: Some("linux".into()),
            name: None,
            state: PresenceState::InGame,
            game: Some(game),
        }]),
    };
    let presence = sign(KIND_PRESENCE, presence.to_payload().unwrap());

    let stats = StatsPayload {
        version: version(3).to_string(),
        issued_at_ms: NOW,
        total_seconds: 4_500,
        games: vec![
            StatsGame {
                canonical_id: "providera:100".into(),
                name: "Example Game".into(),
                seconds: 3_600,
                last_played_ms: Some(NOW - 60_000),
                achievements: Some(AchievementCounts {
                    unlocked: 4,
                    total: 20,
                }),
                rare: vec![RareUnlock {
                    id: "ACH_RARE".into(),
                    name: "Rare One".into(),
                    percent: 2.5,
                }],
            },
            StatsGame {
                canonical_id: "providerb:7".into(),
                name: "Another Game".into(),
                seconds: 900,
                last_played_ms: None,
                achievements: None,
                rare: Vec::new(),
            },
        ],
        recent: vec!["providera:100".into(), "providerb:7".into()],
    };
    let stats = sign(KIND_STATS, stats.to_payload().unwrap());

    let settings = IdentitySettings {
        device_visibility: DeviceVisibility::Name,
        relay: RelaySettings {
            profile: true,
            stats: false,
        },
    };
    let settings = IdentitySettingsPayload::new(version(4), NOW, &settings);
    let settings = sign(KIND_IDENTITY_SETTINGS, settings.to_payload().unwrap());

    let new_key = key(TEST_1);
    let accept = RotationAccept {
        old_user_id: user.user_id(),
        new_user_id: new_key.user_id(),
        at_ms: NOW,
    };
    let accept_bytes = serde_json::to_vec(&accept).unwrap();
    let accept = new_key
        .sign_envelope(KIND_KEY_ROTATION_ACCEPT, &accept_bytes)
        .unwrap();
    let rotation = KeyRotationPayload {
        version: version(5).to_string(),
        issued_at_ms: NOW,
        old_user_id: user.user_id(),
        new_user_id: new_key.user_id(),
        new_public_key: base64url_encode(&new_key.public()),
        at_ms: NOW,
        accept: accept.clone(),
    };
    let rotation = sign(KIND_KEY_ROTATION, rotation.to_payload().unwrap());

    let header = ChunkHeader {
        version: version(6).to_string(),
        issued_at_ms: NOW,
        hash: avatar_ref.hash,
        index: 0,
        count: 1,
    };
    let frame = encode_chunk_payload(&header, &avatar_bytes).unwrap();
    let chunk = sign(KIND_AVATAR_CHUNK, frame.clone());

    let mut out = vec![
        (
            "profile",
            fixture(
                "A profile envelope signed with the RFC 8032 TEST 2 key. The avatar names the hash of avatar-png.json; the bytes never travel inside the profile.",
                user,
                secret,
                &profile,
            ),
        ),
        (
            "presence",
            fixture(
                "A presence envelope (inGame) with one device entry that carries no device id.",
                user,
                secret,
                &presence,
            ),
        ),
        (
            "stats",
            fixture(
                "A stats envelope: two games named by canonical id, one with a rare unlock.",
                user,
                secret,
                &stats,
            ),
        ),
        (
            "identity-settings",
            fixture(
                "An identitySettings envelope, the signed document behind identity.deviceVisibility and identity.relay.",
                user,
                secret,
                &settings,
            ),
        ),
    ];
    let mut rotation = fixture(
        "A keyRotation envelope signed by the old key (TEST 2). `accept` inside the payload is an envelope of kind keyRotationAccept signed by the new key (TEST 1).",
        user,
        secret,
        &rotation,
    );
    rotation["newSecretKeyHex"] = json!(TEST_1);
    rotation["newPublicKeyHex"] = json!(hex(&new_key.public()));
    rotation["acceptPayloadJson"] = json!(String::from_utf8(accept_bytes).unwrap());
    out.push(("key-rotation", rotation));
    let mut chunk = fixture(
        "An avatarChunk envelope: the payload is a compact JSON header, one 0x0A byte and the raw bytes (here the whole avatar of avatar-png.json, one chunk). `payloadHex` is that frame; `payloadJson` is its header line.",
        user,
        secret,
        &chunk,
    );
    chunk["payloadJson"] = json!(
        String::from_utf8(frame[..frame.iter().position(|b| *b == b'\n').unwrap()].to_vec())
            .unwrap()
    );
    chunk["payloadHex"] = json!(hex(&frame));
    chunk["rawBytesHex"] = json!(hex(&avatar_bytes));
    out.push(("avatar-chunk", chunk));
    out.push(("wire-limits", limits()));
    out
}

/// The sizes of the worst cases, as numbers a port can check against its own encoder.
fn limits() -> Value {
    let user = key(TEST_2);
    let size = |envelope: &SignedEnvelope| serde_json::to_vec(envelope).unwrap().len();
    let header = ChunkHeader {
        version: version(1).to_string(),
        issued_at_ms: NOW,
        hash: "ab".repeat(32),
        index: 11,
        count: 12,
    };
    let frame = encode_chunk_payload(&header, &vec![0xFF; 24 * 1024]).unwrap();
    let chunk = user.sign_envelope(KIND_AVATAR_CHUNK, &frame).unwrap();
    let document = user
        .sign_envelope(KIND_KEY_ROTATION, &vec![b'a'; 25_000])
        .unwrap();
    json!({
        "description": "The limits of the wire formats and the size of their worst cases, measured with a 52-character userId and an 86-character signature.",
        "maxEnvelopeBytes": 34 * 1024,
        "maxWireBytes": 46 * 1024,
        "maxDocumentPayloadBytes": 25_000,
        "avatarMaxBytes": 256 * 1024,
        "avatarMaxDimension": 512,
        "chunkRawBytes": 24 * 1024,
        "maxChunks": 12,
        "maxChunkEnvelopeBytes": size(&chunk),
        "maxDocumentEnvelopeBytes": size(&document),
        "maxWireBase64Characters": 62_806,
    })
}
