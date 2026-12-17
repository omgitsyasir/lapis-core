//! Who is online and which transports were reached (`protocol/v1/lapis-identity.md` §16.8).
//! Held in memory only. Every change is made under `friends.lock`, so that nothing is recorded
//! for a user a removal or a block is taking away; what the host is told is `watch.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lapis_domain::{
    FriendState, GameRef, PresencePayload, PresenceState, TransportId, UserId, Wire, parse_wire,
};
use tokio::sync::Notify;

use super::claims::{forgettable, own_transports};
use super::codes::FriendError;
use super::records::{FriendRecord, load, load_all, transports};
use super::watch;
use crate::EngineEvent;
use crate::engine::Inner;
use crate::sync_effects::blocking;
use crate::user_documents::codes::DocumentError;
use crate::user_documents::peers::Peer;
use crate::user_documents::receive::Received;

/// How long a presence names the game: one 15-minute refresh and five minutes to arrive.
const PRESENCE_FRESH_MS: i64 = 20 * 60 * 1000;
/// The most transports kept in each set.
const MAX_TRANSPORTS: usize = 4096;

#[derive(Debug, Default)]
pub(super) struct Contacts {
    table: Mutex<Table>,
    /// Told when what is online may have changed.
    pub(super) wake: Notify,
}

#[derive(Debug, Default)]
pub(super) struct Table {
    /// What the transport says is connected now.
    online: BTreeSet<TransportId>,
    /// What was reached since start.
    reached: BTreeSet<TransportId>,
    /// The transports of removed and blocked users: nothing is recorded for them until a
    /// record that stands names them again.
    purged: BTreeSet<TransportId>,
    /// The friends the host was told are online, with their game.
    pub(super) told: BTreeMap<UserId, Option<GameRef>>,
    /// Whether the watcher runs.
    pub(super) watching: bool,
}

impl Contacts {
    pub(super) fn table(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether this device has reached one of `ids` since start.
    pub(super) fn direct(&self, ids: &[TransportId]) -> bool {
        let table = self.table();
        ids.iter().any(|id| table.reached.contains(id))
    }

    /// The sidecar is gone: what it called connected is not known any more.
    pub(super) fn disconnected(&self) {
        self.table().online.clear();
        self.wake.notify_one();
    }
}

impl Table {
    /// Whether nobody can be online and nobody was said to be.
    pub(super) fn idle(&self) -> bool {
        self.online.is_empty() && self.told.is_empty()
    }

    fn keep(set: &mut BTreeSet<TransportId>, id: &TransportId) {
        if set.len() < MAX_TRANSPORTS {
            set.insert(id.clone());
        }
    }
}

/// What is known of one friend now.
#[derive(Debug, Default)]
pub(super) struct Seen {
    pub online: bool,
    pub in_game: Option<GameRef>,
    /// When this may stop being so with nothing else happening.
    pub until_ms: Option<i64>,
}

/// The game of the presence `user` published, while it is fresh, and until when it is.
fn playing(inner: &Inner, user: &UserId) -> Result<Option<(GameRef, i64)>, FriendError> {
    let row = inner.store.document(user, "presence")?;
    let Some(row) = row.filter(|row| !row.via_relay) else {
        return Ok(None);
    };
    let until = row.received_at_ms.saturating_add(PRESENCE_FRESH_MS);
    if inner.documents.now_ms() >= until {
        return Ok(None);
    }
    let presence = serde_json::from_value::<PresencePayload>(row.doc).ok();
    let in_game = presence.filter(|p| p.state == PresenceState::InGame);
    Ok(in_game.and_then(|p| p.game).map(|game| (game, until)))
}

/// Whether `record`'s user is online, checked now: only a friend can be.
pub(super) fn seen(inner: &Inner, record: &FriendRecord) -> Result<Seen, FriendError> {
    if record.state != FriendState::Friend {
        return Ok(Seen::default());
    }
    let ids = transports(&inner.store, record)?;
    let connected = {
        let table = inner.friends.contacts.table();
        ids.iter().any(|id| table.online.contains(id))
    };
    if !connected {
        return Ok(Seen::default());
    }
    let game = playing(inner, &record.user_id)?;
    let until_ms = game.as_ref().map(|(_, until)| *until);
    Ok(Seen {
        online: true,
        in_game: game.map(|(game, _)| game),
        until_ms,
    })
}

/// Records that `via` of `user` was reached. Nothing is recorded without a record, or for a
/// blocked one.
fn note(inner: &Inner, user: &UserId, via: &[TransportId]) -> Result<(), FriendError> {
    let record = load(&inner.store, user)?;
    if record.is_none_or(|record| record.state == FriendState::Blocked) {
        return Ok(());
    }
    let mut table = inner.friends.contacts.table();
    for id in via {
        table.purged.remove(id);
        Table::keep(&mut table.reached, id);
    }
    Ok(())
}

/// Whether what the transport says of `id` may be kept: a record that stands names it, or it
/// is of nobody known and was not of a removed or blocked user.
fn admitted(inner: &Inner, id: &TransportId) -> Result<bool, FriendError> {
    let mut blocked = false;
    for record in load_all(&inner.store)? {
        if !transports(&inner.store, &record)?.contains(id) {
            continue;
        }
        match record.state {
            FriendState::Blocked => blocked = true,
            _ => return Ok(true),
        }
    }
    Ok(!blocked && !inner.friends.contacts.table().purged.contains(id))
}

fn connection(inner: &Inner, id: &TransportId, online: bool) -> Result<(), FriendError> {
    if !online {
        inner.friends.contacts.table().online.remove(id);
        return Ok(());
    }
    if !admitted(inner, id)? {
        return Ok(());
    }
    let mut table = inner.friends.contacts.table();
    table.purged.remove(id);
    Table::keep(&mut table.online, id);
    Table::keep(&mut table.reached, id);
    Ok(())
}

/// Runs `work` under `friends.lock`, then lets the watcher look.
async fn record(
    inner: &Arc<Inner>,
    work: impl FnOnce(&Inner) -> Result<(), FriendError> + Send + 'static,
) {
    watch::start(inner);
    {
        let _one = inner.friends.lock.lock().await;
        // What cannot be read is not recorded: the next contact tells again.
        let _ = blocking(inner, move |inner| Ok(work(inner)?)).await;
    }
    inner.friends.contacts.wake.notify_one();
}

/// `friend.peerSeen`. Its `lastSeenAtMs` is not read: only the connection now counts.
pub(super) async fn peer_seen(inner: &Arc<Inner>, id: TransportId, online: bool) {
    record(inner, move |inner| connection(inner, &id, online)).await;
}

/// `ids` of `user` took a message: reached, which says nothing of their being online now.
pub(super) async fn delivered(inner: &Arc<Inner>, user: UserId, ids: Vec<TransportId>) {
    let Ok(_open) = inner.enter() else { return };
    record(inner, move |inner| note(inner, &user, &ids)).await;
}

/// A message came over `via`. The carrier is reached; so is the signer when the message was
/// verified and taken and came over one of their own transports.
pub(super) async fn received(
    inner: &Arc<Inner>,
    from: Peer,
    via: TransportId,
    bytes: &[u8],
    outcome: &Result<Received, DocumentError>,
) {
    let taken = matches!(
        outcome,
        Ok(Received::Stored { .. } | Received::Answered { .. })
    );
    let signer = match parse_wire(bytes) {
        Ok(Wire::Envelope(envelope)) if taken => Some(envelope.user_id),
        _ => None,
    };
    // Nobody to record anything about.
    if from.user_id.is_none() && signer.is_none() {
        return;
    }
    let Ok(_open) = inner.enter() else { return };
    record(inner, move |inner| {
        if own_transports(inner)?.contains(&via) {
            return Ok(());
        }
        let ids = std::slice::from_ref(&via);
        if let Some(carrier) = &from.user_id {
            note(inner, carrier, ids)?;
        }
        if let Some(signer) = signer
            && let Some(record) = load(&inner.store, &signer)?
            && transports(&inner.store, &record)?.contains(&via)
        {
            note(inner, &signer, ids)?;
        }
        Ok(())
    })
    .await;
}

/// Drops all that is known of `user`, who is removed or blocked;
/// `ids` are their transports when they are not to count for them any more. A friend the host
/// was told is online is told offline first. The caller holds `friends.lock`.
pub(super) fn purge(inner: &Inner, user: &UserId, ids: Vec<TransportId>) {
    // Never one of an own device or of another record.
    let gone = forgettable(inner, ids, &[user]).unwrap_or_default();
    let mut table = inner.friends.contacts.table();
    for id in gone {
        table.online.remove(&id);
        table.reached.remove(&id);
        Table::keep(&mut table.purged, &id);
    }
    if table.told.remove(user).is_some() {
        inner.publish(EngineEvent::FriendPresenceChanged {
            user_id: user.clone(),
            online: false,
            in_game: None,
        });
    }
}
