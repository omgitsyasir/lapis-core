//! Tells the host of every change of a friend's `online` or `inGame`, going offline included
//! (`protocol/v1/lapis-identity.md` §16.8). One task; it has no timer while nothing is due, and
//! reads the injected clock at each tick while something is.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use tokio::sync::{broadcast, watch};
use tokio::time::{MissedTickBehavior, interval};

use super::codes::FriendError;
use super::contact::{Contacts, seen};
use super::records::load_all;
use crate::EngineEvent;
use crate::engine::Inner;
use crate::sync_effects::blocking;

/// How often the clock is read while a change is due.
const TICK: Duration = Duration::from_secs(1);

/// Starts the watcher, once. It ends with the engine.
pub(super) fn start(inner: &Arc<Inner>) {
    let contacts = Arc::clone(&inner.friends.contacts);
    if std::mem::replace(&mut contacts.table().watching, true) {
        return;
    }
    let events = inner.listen();
    let stop = inner.stopping.subscribe();
    tokio::spawn(run(contacts, Arc::downgrade(inner), events, stop));
}

/// Publishes what differs from what the host was told. Under `friends.lock`. Returns when to
/// look again with nothing else happening.
fn tell(inner: &Inner) -> Result<Option<i64>, FriendError> {
    let contacts = &inner.friends.contacts;
    if contacts.table().idle() {
        return Ok(None);
    }
    let mut next = None;
    let mut online = BTreeMap::new();
    for record in load_all(&inner.store)? {
        let seen = seen(inner, &record)?;
        next = next.into_iter().chain(seen.until_ms).min();
        if seen.online {
            online.insert(record.user_id, seen.in_game);
        }
    }
    let mut table = contacts.table();
    for (user_id, in_game) in &online {
        if table.told.get(user_id) != Some(in_game) {
            inner.publish(EngineEvent::FriendPresenceChanged {
                user_id: user_id.clone(),
                online: true,
                in_game: in_game.clone(),
            });
        }
    }
    for user_id in table.told.keys().filter(|u| !online.contains_key(*u)) {
        inner.publish(EngineEvent::FriendPresenceChanged {
            user_id: user_id.clone(),
            online: false,
            in_game: None,
        });
    }
    table.told = online;
    Ok(next)
}

/// `None` once the engine closes.
async fn look(weak: &Weak<Inner>) -> Option<Option<i64>> {
    let inner = weak.upgrade()?;
    let _open = inner.enter().ok()?;
    let _one = inner.friends.lock.lock().await;
    // A read that fails is made again at the next contact.
    let due = blocking(&inner, |inner| Ok(tell(inner)?)).await;
    Some(due.ok().flatten())
}

/// Whether an event may change who is online or what they play.
fn concerns(event: &EngineEvent) -> bool {
    matches!(
        event,
        EngineEvent::FriendChanged { .. } | EngineEvent::FriendDocumentsChanged { .. }
    )
}

async fn run(
    contacts: Arc<Contacts>,
    weak: Weak<Inner>,
    mut events: broadcast::Receiver<EngineEvent>,
    mut stop: watch::Receiver<bool>,
) {
    let stopped = async move {
        // An engine dropped without shutdown ends the wait too.
        let _ = stop.wait_for(|stop| *stop).await;
    };
    tokio::pin!(stopped);
    let mut tick = interval(TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    while let Some(due) = look(&weak).await {
        loop {
            tokio::select! {
                () = contacts.wake.notified() => break,
                event = events.recv() => match event {
                    Ok(event) if !concerns(&event) => {}
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => break,
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                _ = tick.tick(), if due.is_some() => {
                    let passed = |due| {
                        weak.upgrade().is_none_or(|i| i.documents.now_ms() >= due)
                    };
                    if due.is_some_and(passed) {
                        break;
                    }
                }
                () = &mut stopped => return,
            }
        }
    }
}
