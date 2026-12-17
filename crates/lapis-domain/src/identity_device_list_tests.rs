use super::*;
use crate::{DeviceCertificate, KIND_DEVICE_CERTIFICATE};

fn hlc(wall: u64, counter: u32) -> String {
    Hlc::new(wall, counter).to_string()
}

fn user() -> UserId {
    UserId::from_public_key(&[3u8; 32])
}

fn cert(device: &str, serial: &str, issued: i64) -> SignedEnvelope {
    let cert = DeviceCertificate {
        user_id: user(),
        device_id: device.into(),
        transport_ids: vec![],
        issued_at_ms: issued,
        serial: serial.into(),
    };
    SignedEnvelope::new(
        KIND_DEVICE_CERTIFICATE,
        user(),
        &cert.to_payload().unwrap(),
        &[1u8; 64],
    )
}

fn list(version: &str, certs: Vec<SignedEnvelope>, revoked: &[&str]) -> DeviceList {
    DeviceList {
        user_id: user(),
        version: version.into(),
        created_at_ms: 100,
        certificates: certs,
        revoked: revoked.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn devices(list: &DeviceList) -> Vec<String> {
    list.certificates
        .iter()
        .map(|e| {
            let c = DeviceCertificate::from_payload(&e.payload_bytes().unwrap()).unwrap();
            format!("{}:{}", c.device_id, c.serial)
        })
        .collect()
}

#[test]
fn merge_is_a_set() {
    let a = list(
        &hlc(5, 0),
        vec![
            cert("d1", "0000000000000001", 10),
            cert("d2", "0000000000000002", 10),
        ],
        &[],
    );
    let b = list(
        &hlc(9, 0),
        vec![
            cert("d1", "0000000000000011", 20),
            cert("d3", "0000000000000003", 5),
        ],
        &["0000000000000003"],
    );
    let ab = merge_device_lists(&a, &b);
    let ba = merge_device_lists(&b, &a);
    assert_eq!(ab, ba);
    // The newest certificate per device; d3's serial is revoked.
    assert_eq!(devices(&ab), ["d1:0000000000000011", "d2:0000000000000002"]);
    assert_eq!(ab.revoked, ["0000000000000003"]);
    assert_eq!(merge_device_lists(&ab, &a), ab);
    assert_eq!(merge_device_lists(&ab, &ab), ab);
    assert_eq!(ab.created_at_ms, 100);
}

#[test]
fn a_tie_on_issued_at_takes_the_larger_serial() {
    let a = list(&hlc(1, 0), vec![cert("d1", "00000000000000aa", 10)], &[]);
    let b = list(&hlc(1, 0), vec![cert("d1", "00000000000000bb", 10)], &[]);
    assert_eq!(
        devices(&merge_device_lists(&a, &b)),
        ["d1:00000000000000bb"]
    );
    assert_eq!(merge_device_lists(&a, &b), merge_device_lists(&b, &a));
}

#[test]
fn a_revoked_serial_stays_revoked_and_drops_its_certificate() {
    let a = list(&hlc(1, 0), vec![cert("d1", "0000000000000001", 10)], &[]);
    let b = list(&hlc(2, 0), vec![], &["0000000000000001"]);
    let merged = merge_device_lists(&a, &b);
    assert!(merged.certificates.is_empty());
    // Merging the certificate in again does not bring it back.
    let again = merge_device_lists(&merged, &a);
    assert!(again.certificates.is_empty());
    assert_eq!(again.revoked, ["0000000000000001"]);
}

#[test]
fn a_join_on_one_side_and_a_revocation_on_the_other_both_survive() {
    let base = cert("d1", "0000000000000001", 10);
    let a = list(
        &hlc(5, 0),
        vec![base.clone(), cert("d2", "0000000000000002", 20)],
        &[],
    );
    let b = list(&hlc(5, 0), vec![base], &["0000000000000001"]);
    let merged = merge_device_lists(&a, &b);
    assert_eq!(devices(&merged), ["d2:0000000000000002"]);
    assert_eq!(merged.revoked, ["0000000000000001"]);
    assert_eq!(merged, merge_device_lists(&b, &a));
}

#[test]
fn the_larger_version_wins() {
    let a = list(&hlc(5, 1), vec![], &[]);
    let b = list(&hlc(5, 2), vec![], &[]);
    assert_eq!(merge_device_lists(&a, &b).version, hlc(5, 2));
    assert_eq!(merge_device_lists(&b, &a).version, hlc(5, 2));
}
