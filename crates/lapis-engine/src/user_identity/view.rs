//! What the identity ops say, with every signature checked (`protocol/v1/lapis-identity.md`
//! §5, §6). The store keeps ops and never verifies them; this is where the ones that do not
//! verify are skipped.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use lapis_domain::{
    DeviceCertificate, DeviceList, DeviceRevocation, Hlc, OpKind, SignedEnvelope, UserId,
    UserKeyRecord, certificate_entity, revocation_entity,
};
use lapis_extensions::SecretStore;
use lapis_store::Store;
use serde_json::Value;

use super::codes::IdentityError;
use super::dto::IdentityState;
use super::keys::{UserKey, load_user_key, verify_envelope};
use super::rotation::verified_rotations;
use crate::sync_devices::device_dtos;

/// A certificate that verified, with the envelope it came in.
#[derive(Debug, Clone)]
pub(crate) struct Certified {
    pub certificate: DeviceCertificate,
    pub envelope: SignedEnvelope,
}

/// The identity as the op log tells it.
#[derive(Debug)]
pub(crate) struct IdentityView {
    pub user_id: UserId,
    pub public_key: [u8; 32],
    pub created_at_ms: i64,
    /// The newest certificate of each device among those that verify, revoked or not.
    pub certificates: BTreeMap<String, Certified>,
    /// The serials of the verified revocations.
    pub revoked: BTreeSet<String>,
    /// The user key, when this device's keychain holds the one the ops name.
    pub key: Option<UserKey>,
    /// How many ops were skipped because they did not verify or were not well formed.
    pub skipped: usize,
    /// Whether a verified `keyRotation` replaces this key: it is then no longer the user's,
    /// and this device is not ready.
    pub replaced: bool,
    /// The ids of the other identities a verified rotation speaks of: their ops do not verify
    /// under this key and are not counted as skipped.
    pub superseded: BTreeSet<String>,
    /// The new UserIDs that compete with this identity (`Rotations::conflicts`).
    pub conflicts: BTreeSet<UserId>,
}

fn parse_envelope(value: &Value) -> Option<SignedEnvelope> {
    serde_json::from_value(value.clone()).ok()
}

/// Every `userKey` op, whatever its age, whose record is well formed. Ops that are not are
/// skipped, so a newer bad one never hides a good one.
fn user_keys(
    store: &Store,
    skipped: &mut usize,
) -> Result<Vec<(UserKeyRecord, [u8; 32])>, IdentityError> {
    let mut found = Vec::new();
    for row in store.identity_all_versions(OpKind::UserKey)? {
        let Some(value) = row.value else { continue };
        let record = serde_json::from_value::<UserKeyRecord>(value).ok();
        let checked = record.and_then(|r| Some((r.checked_public_key().ok()?, r)));
        match checked {
            Some((key, record)) if record.user_id.as_str() == row.entity => {
                found.push((record, key));
            }
            _ => *skipped += 1,
        }
    }
    Ok(found)
}

impl IdentityView {
    /// `None` when there is no `userKey` op. The keychain is read only when there is one.
    pub(crate) fn load(
        store: &Store,
        secrets: &dyn SecretStore,
    ) -> Result<Option<Self>, IdentityError> {
        let mut skipped = 0;
        let keys = user_keys(store, &mut skipped)?;
        if keys.is_empty() {
            return Ok(None);
        }
        let held = load_user_key(secrets)?;
        let rotations = verified_rotations(store, &keys)?;
        // The key this device holds names the identity; else the earliest record that no
        // rotation replaced does.
        let chosen = held
            .as_ref()
            .and_then(|key| keys.iter().find(|(r, _)| r.user_id == key.user_id()))
            .or_else(|| {
                let current = keys.iter().filter(|(r, _)| !rotations.replaces(&r.user_id));
                current
                    .min_by_key(|(r, _)| r.created_at_ms)
                    .or_else(|| keys.iter().min_by_key(|(r, _)| r.created_at_ms))
            });
        let Some((record, public_key)) = chosen else {
            return Ok(None);
        };
        let (record, public_key) = (record.clone(), *public_key);
        let key = held.filter(|key| key.public() == public_key);
        let replaced = rotations.replaces(&record.user_id);
        let conflicts = rotations.conflicts(&record.user_id);
        let superseded = rotations
            .ids()
            .filter(|id| **id != record.user_id)
            .map(|id| id.as_str().to_owned())
            .collect();
        let mut view = Self {
            user_id: record.user_id,
            public_key,
            created_at_ms: record.created_at_ms,
            certificates: BTreeMap::new(),
            revoked: BTreeSet::new(),
            key,
            skipped,
            replaced,
            superseded,
            conflicts,
        };
        view.read_certificates(store)?;
        view.read_revocations(store)?;
        Ok(Some(view))
    }

    fn verified(&self, value: &Value) -> Option<(SignedEnvelope, Vec<u8>)> {
        let envelope = parse_envelope(value)?;
        let payload = verify_envelope(&envelope, &self.public_key).ok()?;
        Some((envelope, payload))
    }

    fn read_certificates(&mut self, store: &Store) -> Result<(), IdentityError> {
        for row in store.identity_all_versions(OpKind::DeviceCertificate)? {
            let Some(value) = row.value else { continue };
            let parsed = self.verified(&value).and_then(|(envelope, payload)| {
                let certificate = DeviceCertificate::from_payload(&payload).ok()?;
                let named = certificate_entity(&self.user_id, &certificate.device_id);
                let fits = envelope.kind == lapis_domain::KIND_DEVICE_CERTIFICATE
                    && certificate.user_id == self.user_id
                    && named == row.entity;
                fits.then_some(Certified {
                    certificate,
                    envelope,
                })
            });
            let Some(found) = parsed else {
                self.skip(&row.entity);
                continue;
            };
            let device = found.certificate.device_id.clone();
            let rank = |c: &Certified| (c.certificate.issued_at_ms, c.certificate.serial.clone());
            let newer = self
                .certificates
                .get(&device)
                .is_none_or(|h| rank(&found) > rank(h));
            if newer {
                self.certificates.insert(device, found);
            }
        }
        Ok(())
    }

    fn read_revocations(&mut self, store: &Store) -> Result<(), IdentityError> {
        for row in store.identity_all_versions(OpKind::DeviceRevocation)? {
            let Some(value) = row.value else { continue };
            let parsed = self.verified(&value).and_then(|(envelope, payload)| {
                let revocation = DeviceRevocation::from_payload(&payload).ok()?;
                let named = revocation_entity(&self.user_id, &revocation.serial);
                let fits = envelope.kind == lapis_domain::KIND_DEVICE_REVOCATION
                    && revocation.user_id == self.user_id
                    && named == row.entity;
                fits.then_some(revocation.serial)
            });
            match parsed {
                Some(serial) => {
                    self.revoked.insert(serial);
                }
                None => self.skip(&row.entity),
            }
        }
        Ok(())
    }

    /// Counts an op that did not verify, unless it belongs to another identity of a rotation.
    fn skip(&mut self, entity: &str) {
        let owner = entity.split('/').next().unwrap_or_default();
        if !self.superseded.contains(owner) {
            self.skipped += 1;
        }
    }

    /// The certificates that are not revoked, by device id.
    pub(crate) fn live(&self) -> impl Iterator<Item = &Certified> {
        self.certificates
            .values()
            .filter(|c| !self.revoked.contains(&c.certificate.serial))
    }

    pub(crate) fn live_certificate(&self, device_id: &str) -> Option<&Certified> {
        self.certificates
            .get(device_id)
            .filter(|c| !self.revoked.contains(&c.certificate.serial))
    }

    /// Whether the newest certificate of `device_id` is revoked.
    pub(crate) fn is_revoked(&self, device_id: &str) -> bool {
        self.certificates
            .get(device_id)
            .is_some_and(|c| self.revoked.contains(&c.certificate.serial))
    }

    /// The key, when this device is ready: it holds the key, a live certificate, and no
    /// verified rotation replaced the key.
    pub(crate) fn ready_key(&self, device_id: &str) -> Option<&UserKey> {
        self.key
            .as_ref()
            .filter(|_| !self.replaced)
            .filter(|_| self.live_certificate(device_id).is_some())
    }

    /// Whether this device holds a key that a verified rotation replaced.
    pub(crate) fn holds_replaced_key(&self) -> bool {
        self.key.is_some() && self.replaced
    }

    /// The ids of the devices with a live certificate.
    pub(crate) fn live_devices(&self) -> BTreeSet<String> {
        self.live()
            .map(|c| c.certificate.device_id.clone())
            .collect()
    }

    /// `Ready` for `device_id`, or `None` when this device is not ready.
    pub(crate) fn state(
        &self,
        store: &Store,
        device_id: &str,
    ) -> Result<IdentityState, IdentityError> {
        if self.ready_key(device_id).is_none() {
            return Ok(IdentityState::None);
        }
        let live = self.live_devices();
        let devices = device_dtos(store)?
            .into_iter()
            .filter(|d| live.contains(&d.device_id))
            .collect();
        let created_at = DateTime::<Utc>::from_timestamp_millis(self.created_at_ms)
            .unwrap_or(DateTime::UNIX_EPOCH);
        Ok(IdentityState::Ready {
            fingerprint: self.user_id.fingerprint(),
            user_id: self.user_id.clone(),
            created_at,
            device_id: device_id.to_owned(),
            devices,
        })
    }

    /// The signed device list (`deviceList`), built from this state, with `version` the clock
    /// of the newest identity op held. The oldest revoked serials are left out when the
    /// document would be over the envelope limit. `joining` is a certificate that is about to
    /// be written: the list carries it in place of any older one of its device.
    pub(crate) fn signed_device_list(
        &self,
        key: &UserKey,
        version: Hlc,
        now_ms: i64,
        joining: Option<(&str, &SignedEnvelope)>,
    ) -> Result<SignedEnvelope, IdentityError> {
        let mut revoked: Vec<String> = self.revoked.iter().cloned().collect();
        loop {
            let list = DeviceList {
                user_id: self.user_id.clone(),
                version: version.to_string(),
                created_at_ms: now_ms,
                certificates: self
                    .live()
                    .filter(|c| joining.is_none_or(|(device, _)| c.certificate.device_id != device))
                    .map(|c| c.envelope.clone())
                    .chain(joining.map(|(_, envelope)| envelope.clone()))
                    .collect(),
                revoked: revoked.clone(),
            };
            let payload = serde_json::to_vec(&list).map_err(|_| IdentityError::BadSignature)?;
            match key.sign_envelope(lapis_domain::KIND_DEVICE_LIST, &payload) {
                Ok(envelope) => return Ok(envelope),
                Err(error) if revoked.is_empty() => return Err(error),
                Err(_) => {
                    revoked.remove(0);
                }
            }
        }
    }
}
