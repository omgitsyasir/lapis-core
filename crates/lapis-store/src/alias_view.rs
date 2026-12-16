//! Records that stand for one game, seen as one (`protocol/v1/lapis-sync.md` §3.7). No row is
//! rewritten: reads decide which member of a group a device shows, and fold the others into it.
//!
//! A group shows as its survivor, unless the survivor is not installed here and an alias is:
//! then the installed alias with the smallest id, so the id a device launches by stays. A
//! member installed here is never hidden.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use lapis_domain::{DevicePlaytime, GameEntity, PlaytimeLedger};
use rusqlite::Transaction;
use uuid::Uuid;

use crate::Result;
use crate::codec::uuid_from_text;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AliasView {
    /// Alias -> the record it follows, for pairs whose records both exist.
    into: BTreeMap<Uuid, Uuid>,
}

impl AliasView {
    pub(crate) fn load(tx: &Transaction<'_>) -> Result<Self> {
        let mut statement = tx.prepare(
            "SELECT alias_id, into_id FROM game_aliases
             WHERE alias_id IN (SELECT id FROM game_records)
               AND into_id IN (SELECT id FROM game_records)",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut into = BTreeMap::new();
        for row in rows {
            let (alias, target) = row?;
            into.insert(
                uuid_from_text("game_aliases.alias_id", &alias)?,
                uuid_from_text("game_aliases.into_id", &target)?,
            );
        }
        Ok(Self { into })
    }

    pub fn is_empty(&self) -> bool {
        self.into.is_empty()
    }

    /// The survivor of `id`'s group: where its chain of aliases ends.
    fn root(&self, id: Uuid) -> Uuid {
        let mut seen = BTreeSet::new();
        let mut at = id;
        while let Some(next) = self.into.get(&at) {
            if !seen.insert(at) {
                break;
            }
            at = *next;
        }
        at
    }

    /// Every record of `id`'s group: the survivor first, then the aliases by id. Just `[id]`
    /// when it is in no group.
    pub fn group(&self, id: Uuid) -> Vec<Uuid> {
        let root = self.root(id);
        let mut members: Vec<Uuid> = self
            .into
            .keys()
            .copied()
            .filter(|alias| *alias != root && self.root(*alias) == root)
            .collect();
        members.sort();
        members.insert(0, root);
        members
    }

    /// The member of `id`'s group a device shows, given which records are installed here.
    pub fn display_id(&self, id: Uuid, installed: impl Fn(Uuid) -> bool) -> Uuid {
        let group = self.group(id);
        if installed(group[0]) {
            return group[0];
        }
        group
            .iter()
            .copied()
            .find(|m| installed(*m))
            .unwrap_or(group[0])
    }

    /// The members of `group` a device lists: those installed here, or else the one shown.
    fn visible(&self, group: &[Uuid], installed: &impl Fn(Uuid) -> bool) -> Vec<Uuid> {
        let here: Vec<Uuid> = group.iter().copied().filter(|m| installed(*m)).collect();
        if here.is_empty() {
            vec![group[0]]
        } else {
            here
        }
    }

    /// `games` (a whole library, or the whole of some groups) with each group folded: hidden
    /// members dropped, their playtime summed into the shown one, and every listed member
    /// naming the rest of its group in `aliases`.
    pub(crate) fn fold(&self, games: Vec<GameEntity>) -> Vec<GameEntity> {
        if self.is_empty() {
            return games;
        }
        let present: BTreeSet<Uuid> = games.iter().map(|g| g.id).collect();
        let installed_ids: BTreeSet<Uuid> = games
            .iter()
            .filter(|g| g.is_installed_here())
            .map(|g| g.id)
            .collect();
        let installed = |id: Uuid| installed_ids.contains(&id);

        let mut folded_into: HashMap<Uuid, Vec<PlaytimeLedger>> = HashMap::new();
        let mut hidden: BTreeSet<Uuid> = BTreeSet::new();
        let mut others: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for game in &games {
            let group: Vec<Uuid> = self
                .group(game.id)
                .into_iter()
                .filter(|m| present.contains(m))
                .collect();
            if group.len() < 2 {
                continue;
            }
            let visible = self.visible(&group, &installed);
            let shown = self.display_id(game.id, installed);
            if !visible.contains(&game.id) {
                hidden.insert(game.id);
                folded_into
                    .entry(shown)
                    .or_default()
                    .push(game.playtime.clone());
            }
            others.insert(
                game.id,
                group.iter().copied().filter(|m| *m != game.id).collect(),
            );
        }

        games
            .into_iter()
            .filter(|game| !hidden.contains(&game.id))
            .map(|mut game| {
                if let Some(list) = others.remove(&game.id) {
                    game.aliases = list;
                }
                if let Some(ledgers) = folded_into.remove(&game.id) {
                    game.playtime = sum_ledgers(std::iter::once(&game.playtime).chain(&ledgers));
                }
                game
            })
            .collect()
    }
}

/// The ledgers added up per device: sessions of different records are different sessions.
fn sum_ledgers<'a>(ledgers: impl Iterator<Item = &'a PlaytimeLedger>) -> PlaytimeLedger {
    let mut sum = PlaytimeLedger::default();
    for ledger in ledgers {
        for (device, theirs) in &ledger.devices {
            let total = sum
                .devices
                .entry(device.clone())
                .or_insert_with(DevicePlaytime::default);
            total.seconds = total.seconds.saturating_add(theirs.seconds);
            total.sessions = total.sessions.saturating_add(theirs.sessions);
            total.first_played = total
                .first_played
                .into_iter()
                .chain(theirs.first_played)
                .min();
            total.last_played = total.last_played.max(theirs.last_played);
        }
    }
    sum
}

/// Whether the record has files on this device.
pub(crate) fn installed_in(tx: &Transaction<'_>, id: Uuid) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM device_installs
             WHERE game_id = ?1 AND install_dir IS NOT NULL AND install_dir <> '')",
        [id.to_string()],
        |row| row.get(0),
    )?)
}

/// The record `id` is listed as: itself when it has files here, else the one its group shows.
pub(crate) fn shown_in(tx: &Transaction<'_>, view: &AliasView, id: Uuid) -> Result<Uuid> {
    if installed_in(tx, id)? {
        return Ok(id);
    }
    let mut installed = BTreeSet::new();
    for member in view.group(id) {
        if installed_in(tx, member)? {
            installed.insert(member);
        }
    }
    Ok(view.display_id(id, |m| installed.contains(&m)))
}

#[cfg(test)]
#[path = "alias_view_tests.rs"]
mod tests;
