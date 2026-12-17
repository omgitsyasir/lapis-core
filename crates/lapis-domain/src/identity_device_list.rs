//! The signed list of a user's devices and its set-merge (`protocol/v1/lapis-identity.md` §6).
//! The merge takes envelopes whose signatures are already verified; verifying is the engine's job.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{DeviceCertificate, Hlc, SignedEnvelope, UserId};

/// The most live certificates a user has.
pub const MAX_LIVE_DEVICES: usize = 32;

/// The payload of a `deviceList` envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceList {
    pub user_id: UserId,
    /// An HLC in its text form: the newest identity op the list was built from.
    pub version: String,
    pub created_at_ms: i64,
    /// `deviceCertificate` envelopes.
    pub certificates: Vec<SignedEnvelope>,
    /// Revoked serials.
    pub revoked: Vec<String>,
}

/// The union of two lists: per device the newest certificate (`issuedAtMs`, then the larger
/// serial), the union of the revoked serials, and no certificate whose serial is revoked.
/// Commutative, associative and idempotent.
pub fn merge_device_lists(a: &DeviceList, b: &DeviceList) -> DeviceList {
    let revoked: BTreeSet<String> = a.revoked.iter().chain(&b.revoked).cloned().collect();
    let mut newest: BTreeMap<String, (i64, String, &SignedEnvelope)> = BTreeMap::new();
    for envelope in a.certificates.iter().chain(&b.certificates) {
        let Some(cert) = parse(envelope) else {
            continue;
        };
        let rank = (cert.issued_at_ms, cert.serial.clone());
        let better = newest
            .get(&cert.device_id)
            .is_none_or(|(issued, serial, held)| {
                (rank.0, &rank.1, &envelope.payload) > (*issued, serial, &held.payload)
            });
        if better {
            newest.insert(cert.device_id, (rank.0, rank.1, envelope));
        }
    }
    let certificates = newest
        .into_values()
        .filter(|(_, serial, _)| !revoked.contains(serial))
        .map(|(_, _, envelope)| envelope.clone())
        .collect();
    DeviceList {
        user_id: a.user_id.clone().min(b.user_id.clone()),
        version: larger_version(&a.version, &b.version),
        created_at_ms: a.created_at_ms.min(b.created_at_ms),
        certificates,
        revoked: revoked.into_iter().collect(),
    }
}

fn parse(envelope: &SignedEnvelope) -> Option<DeviceCertificate> {
    DeviceCertificate::from_payload(&envelope.payload_bytes().ok()?).ok()
}

fn larger_version(a: &str, b: &str) -> String {
    match (a.parse::<Hlc>(), b.parse::<Hlc>()) {
        (Ok(x), Ok(y)) => if y > x { b } else { a }.to_owned(),
        (Ok(_), Err(_)) => a.to_owned(),
        (Err(_), Ok(_)) => b.to_owned(),
        (Err(_), Err(_)) => a.max(b).to_owned(),
    }
}

#[cfg(test)]
#[path = "identity_device_list_tests.rs"]
mod tests;
