//! The largest documents of a user with 32 devices still fit an envelope and a transport.

use super::*;
use crate::{
    DeviceCertificate, DeviceList, FriendTokenPayload, HelloPayload, Hlc, KIND_FRIEND_TOKEN,
    KIND_HELLO, MAX_CERTIFICATE_PAYLOAD_BYTES, MAX_LIVE_DEVICES, MAX_WIRE_BYTES, TransportId,
    base64url_encode, encode_envelope, encode_forward,
};

const NOW: i64 = 1_800_000_000_000;
const SERIAL: &str = "0123456789abcdef";

fn user(n: u8) -> UserId {
    UserId::from_public_key(&[n; 32])
}

fn envelope(kind: &str, payload: &[u8]) -> SignedEnvelope {
    SignedEnvelope::new(kind, user(1), payload, &[1; 64])
}

/// A certificate whose payload is exactly the cap, its ids full of `fill`.
fn at_cap(fill: char) -> DeviceCertificate {
    let empty = TransportId {
        kind: "server".to_owned(),
        id: String::new(),
    };
    let mut cert = DeviceCertificate {
        user_id: user(1),
        device_id: "0f".repeat(18),
        transport_ids: vec![empty.clone()],
        issued_at_ms: NOW,
        serial: SERIAL.to_owned(),
    };
    loop {
        let len = cert.to_payload().unwrap().len();
        if len >= MAX_CERTIFICATE_PAYLOAD_BYTES {
            assert_eq!(len, MAX_CERTIFICATE_PAYLOAD_BYTES);
            cert.check().unwrap();
            cert.check_issue_size().unwrap();
            return cert;
        }
        let last = cert.transport_ids.last_mut().unwrap();
        if last.id.len() >= 128 {
            cert.transport_ids.push(empty.clone());
            continue;
        }
        // An escaped control character takes 6 bytes.
        let room = MAX_CERTIFICATE_PAYLOAD_BYTES - len;
        last.id.push(if room >= 6 { fill } else { 'a' });
    }
}

/// The envelope and its `forward` wrapper are both within their limits.
fn assert_carried(sent: &SignedEnvelope) {
    assert!(sent.check_size().unwrap() <= MAX_ENVELOPE_BYTES);
    let wire = encode_envelope(sent).unwrap();
    assert!(encode_forward(&user(2), &wire).unwrap().len() <= MAX_WIRE_BYTES);
}

#[test]
fn max_device_list_fits_envelope() {
    for fill in ['x', '\u{1}'] {
        let cert = at_cap(fill);
        let signed = envelope(KIND_DEVICE_CERTIFICATE, &cert.to_payload().unwrap());
        let list = DeviceList {
            user_id: user(1),
            version: Hlc::new(NOW as u64, 999_999).to_string(),
            created_at_ms: NOW,
            certificates: vec![signed; MAX_LIVE_DEVICES],
            revoked: (0..12).map(|n| format!("{n:016x}")).collect(),
        };
        let payload = serde_json::to_vec(&list).unwrap();
        assert_carried(&envelope(KIND_DEVICE_LIST, &payload));

        let mut over = cert;
        let id = &mut over.transport_ids.last_mut().unwrap().id;
        id.push('a');
        assert!(over.check_issue_size().is_err());
        // A reader still takes it.
        over.check().unwrap();
    }
}

fn hello() -> HelloPayload {
    let token = FriendTokenPayload {
        issuer: user(1),
        holder: user(2),
        token_id: "0c".repeat(16),
        issued_at_ms: NOW,
    };
    let cert = at_cap('\u{1}').to_payload().unwrap();
    HelloPayload {
        issued_at_ms: NOW,
        to: user(2),
        public_key: base64url_encode(&[1; 32]),
        certificate: envelope(KIND_DEVICE_CERTIFICATE, &cert),
        token: envelope(KIND_FRIEND_TOKEN, &token.to_payload().unwrap()),
        invite_secret: Some(base64url_encode(&[9; 32])),
        wants_reply: true,
    }
}

#[test]
fn hello_fits_envelope_and_forward() {
    let mut sent = hello();
    sent.check().unwrap();
    assert_carried(&envelope(KIND_HELLO, &sent.to_payload().unwrap()));

    let longest_kind = "k".repeat(32);
    let empty = serde_json::to_vec(&envelope(&longest_kind, b"")).unwrap();
    assert_eq!(empty.len(), ENVELOPE_OVERHEAD_BYTES);

    // A member that only the size check reads takes the payload to the limit.
    let spare = MAX_SIGNED_PAYLOAD_BYTES - sent.to_payload().unwrap().len();
    sent.token.kind.push_str(&"k".repeat(spare));
    let payload = sent.to_payload().unwrap();
    assert_eq!(payload.len(), MAX_SIGNED_PAYLOAD_BYTES);
    assert_carried(&envelope(&longest_kind, &payload));
    sent.token.kind.push('k');
    assert!(sent.to_payload().is_err());
}
