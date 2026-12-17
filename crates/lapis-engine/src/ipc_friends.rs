//! Tells running games of the user's friends (`protocol/v1/lapis-ipc.md`, IPC 1.4): a friend
//! who came online or started a different game, and a new request. Each connection gets at most
//! one notice a second, and nothing once its game has exited. `friends.toastsInGame` turns it
//! off.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::Duration;

use lapis_domain::{FriendState, GameRef, UserId};
use lapis_rpc::types::{
    FriendGame, FriendPresenceChangedNotice, FriendRequestReceivedNotice, MAX_FRIEND_NAME,
};
use lapis_rpc::{IpcServer, Notification, Token};
use tokio::time::Instant;

use crate::engine::Inner;
use crate::friends::records::{FriendRecord, load};
use crate::friends::settings::toasts_in_game;
use crate::run_attributes::live_runs;
use crate::user_documents::cached_profile;
use crate::{FriendChange, LapisEngine};

/// One connection is told at most this often.
const EVERY: Duration = Duration::from_secs(1);

/// What a notice is about: a newer one for the same replaces the one that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
enum About {
    Presence(UserId),
    Request(UserId),
}

#[derive(Debug)]
struct Waiting {
    about: About,
    /// The friend came online, not only changed game.
    came_online: bool,
    told: Notification,
}

#[derive(Debug, Default)]
struct Queue {
    sent_at: Option<Instant>,
    waiting: Vec<Waiting>,
}

impl Queue {
    /// Keeps the newest notice about each, in the place of the one it replaces.
    fn put(&mut self, about: &About, came_online: bool, told: &Notification) {
        match self.waiting.iter_mut().find(|w| w.about == *about) {
            Some(held) => {
                held.came_online |= came_online;
                held.told = told.clone();
            }
            None => self.waiting.push(Waiting {
                about: about.clone(),
                came_online,
                told: told.clone(),
            }),
        }
    }

    /// The game of `about` ended while its notice waited: one that said the friend came online
    /// stays, without the game, and one that only named the game goes.
    fn end_game(&mut self, about: &About) {
        self.waiting.retain(|w| w.about != *about || w.came_online);
        for held in self.waiting.iter_mut().filter(|w| w.about == *about) {
            if let Notification::FriendPresenceChanged(notice) = &mut held.told {
                notice.in_game = None;
            }
        }
    }
}

/// The friend notices of one IPC server, driven by its pump.
#[derive(Debug)]
pub(crate) struct FriendNotices {
    server: Arc<IpcServer>,
    inner: Weak<Inner>,
    /// The friends last seen online, each with the canonical id of the game they played.
    online: HashMap<UserId, Option<String>>,
    /// By connection.
    queues: HashMap<u64, Queue>,
}

/// `name` without control and bidirectional characters, cut to 64 bytes at a character
/// boundary; `None` when nothing is left.
fn clean(name: &str) -> Option<String> {
    let safe = |c: &char| {
        !c.is_control()
            && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
                | '\u{200E}' | '\u{200F}' | '\u{061C}')
    };
    let kept: String = name.chars().filter(safe).collect();
    let kept = kept.trim();
    let mut end = kept.len().min(MAX_FRIEND_NAME);
    while !kept.is_char_boundary(end) {
        end -= 1;
    }
    let cut = kept[..end].trim_end();
    (!cut.is_empty()).then(|| cut.to_owned())
}

/// The record of `user` when it is in `state`, and the name their profile gives.
fn known(
    inner: &Inner,
    user: &UserId,
    state: FriendState,
) -> Option<(FriendRecord, Option<String>)> {
    let record = load(&inner.store, user).ok().flatten()?;
    if record.state != state {
        return None;
    }
    let profile = cached_profile(inner, user).ok().flatten();
    Some((record, profile.map(|p| p.display_name)))
}

impl FriendNotices {
    pub(crate) fn new(server: Arc<IpcServer>, inner: Weak<Inner>) -> Self {
        Self {
            server,
            inner,
            online: HashMap::new(),
            queues: HashMap::new(),
        }
    }

    /// A friend's `online` or game changed. Only coming online and a different game are told.
    pub(crate) async fn presence(&mut self, user: UserId, online: bool, game: Option<GameRef>) {
        let canonical = game.as_ref().map(|g| g.canonical_id.clone());
        let before = match online {
            true => self.online.insert(user.clone(), canonical.clone()),
            false => self.online.remove(&user),
        };
        let about = About::Presence(user.clone());
        if !online {
            self.forget(&about);
            return;
        }
        let came_online = before.is_none();
        let new_game = canonical.is_some() && before.flatten() != canonical;
        if !(came_online || new_game) {
            if canonical.is_none() {
                self.queues.values_mut().for_each(|q| q.end_game(&about));
            }
            return;
        }
        let friend = user.clone();
        let named = self.read(move |inner| {
            let (record, profile) = known(inner, &friend, FriendState::Friend)?;
            let chosen = record.nickname.as_deref().and_then(clean);
            chosen
                .or_else(|| profile.as_deref().and_then(clean))
                .or_else(|| Some(friend.fingerprint()))
        });
        let Some(display_name) = named.await else {
            return;
        };
        let in_game = game.and_then(|g| clean(&g.name));
        let notice = FriendPresenceChangedNotice {
            user_id: user.as_str().to_owned(),
            display_name,
            online: true,
            in_game: in_game.map(|name| FriendGame { name }),
        };
        let told = Notification::FriendPresenceChanged(notice);
        self.enqueue(&about, came_online, told).await;
    }

    /// Someone asked to be a friend.
    pub(crate) async fn request(&mut self, user: UserId) {
        let asker = user.clone();
        let found = self.read(move |inner| {
            let (_, profile) = known(inner, &asker, FriendState::Incoming)?;
            Some(profile.as_deref().and_then(clean))
        });
        let Some(display_name) = found.await else {
            return;
        };
        let notice = FriendRequestReceivedNotice { display_name };
        let told = Notification::FriendRequestReceived(notice);
        self.enqueue(&About::Request(user), false, told).await;
    }

    /// A record changed: a request that is none any more is not told.
    pub(crate) fn changed(&mut self, user: &UserId, state: FriendChange) {
        if state != FriendChange::Incoming {
            self.forget(&About::Request(user.clone()));
        }
    }

    fn forget(&mut self, about: &About) {
        for queue in self.queues.values_mut() {
            queue.waiting.retain(|w| w.about != *about);
        }
    }

    async fn read<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Inner) -> Option<T> + Send + 'static,
    ) -> Option<T> {
        let engine = LapisEngine::of(self.inner.upgrade()?);
        let done = engine.blocking(move |inner| Ok(work(inner))).await;
        done.ok().flatten()
    }

    async fn allowed(&self) -> bool {
        // A setting that cannot be read is not taken for consent.
        let read = self.read(|inner| toasts_in_game(&inner.store).ok());
        read.await == Some(true)
    }

    /// Queues the notice for each connection, and sends what is due.
    async fn enqueue(&mut self, about: &About, came_online: bool, told: Notification) {
        if !self.allowed().await {
            return;
        }
        let queues = &mut self.queues;
        self.server.notify_each(|connection| {
            let queue = queues.entry(connection.id).or_default();
            queue.put(about, came_online, &told);
            None
        });
        self.flush().await;
    }

    /// When the next waiting notice may go out; `None` when none waits.
    fn due(&self) -> Option<Instant> {
        let waiting = self.queues.values().filter(|q| !q.waiting.is_empty());
        waiting
            .map(|q| q.sent_at.map_or_else(Instant::now, |at| at + EVERY))
            .min()
    }

    /// Returns when [`flush`](Self::flush) is due. Cancel safe.
    pub(crate) async fn wait(&self) {
        match self.due() {
            Some(at) => tokio::time::sleep_until(at).await,
            None => std::future::pending().await,
        }
    }

    /// Sends each connection its next notice, when one is due.
    pub(crate) async fn flush(&mut self) {
        if self.due().is_none() {
            return;
        }
        let Some(inner) = self.inner.upgrade() else {
            self.queues.clear();
            return;
        };
        if !self.allowed().await {
            self.queues.clear();
            return;
        }
        // A run whose process has exited has no token any more: nothing is told after it.
        let mut running = Vec::new();
        for run in live_runs(&inner) {
            if let Ok(Some(token)) = inner.launcher.ipc_token(run.game_id).await {
                running.push(Token::new(token.expose()));
            }
        }
        let now = Instant::now();
        let mut open = HashSet::new();
        let queues = &mut self.queues;
        self.server.notify_each(|connection| {
            if !running.contains(connection.token) {
                return None;
            }
            open.insert(connection.id);
            let queue = queues.get_mut(&connection.id)?;
            let early = queue.sent_at.is_some_and(|at| now < at + EVERY);
            if early || queue.waiting.is_empty() {
                return None;
            }
            queue.sent_at = Some(now);
            Some(queue.waiting.remove(0).told)
        });
        self.queues.retain(|id, _| open.contains(id));
    }
}
