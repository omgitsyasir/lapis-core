//! Applying the ops that are stored but not applied (`protocol/v1/lapis-sync.md` §3). One pass
//! reads every unapplied op, so one that waited for a record or a clock catches up with any
//! later pass. State is a function of the set of ops, never of the order they arrived in.

use std::collections::{BTreeMap, BTreeSet};

use lapis_domain::{OpKind, SyncOp};
use rusqlite::Transaction;
use serde_json::Value;
use uuid::Uuid;

use crate::friends_ops::apply_friends;
use crate::identity_ops::apply_identity;
use crate::merge_alias::{detect_in, materialize_aliases_in};
use crate::merge_classify::{Class, classify, game_of};
use crate::merge_datasets::{
    Outcome, apply_achievement, apply_definitions, apply_playtime, apply_session,
};
use crate::merge_game::materialize_game_in;
use crate::merge_lww::{mark_applied_in, op_from};
use crate::merge_profiles::apply_profile;
use crate::merge_report::{InvalidOp, MergeReport};
use crate::merge_saves::apply_saves;
use crate::merge_settings::apply_settings;
use crate::op_received::{ReceivedOps, append_in};
use crate::{Result, Store};

/// An op of a kind this build applies, with its row.
pub(crate) struct Work {
    pub seq: i64,
    pub op: SyncOp,
    pub kind: OpKind,
}

fn pending_in(tx: &Transaction<'_>) -> Result<Vec<(i64, SyncOp)>> {
    let mut statement =
        tx.prepare("SELECT seq, op FROM sync_ops WHERE applied = 0 ORDER BY seq")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get::<_, String>(1)?)))?;
    let mut found = Vec::new();
    for row in rows {
        let (seq, text) = row?;
        found.push((seq, op_from(&text)?));
    }
    Ok(found)
}

fn entity_id(op: &SyncOp) -> Option<Uuid> {
    Uuid::parse_str(&op.entity).ok()
}

/// Applies every unapplied op the engine understands, in the caller's transaction.
pub(crate) fn apply_in(tx: &Transaction<'_>) -> Result<MergeReport> {
    let mut report = MergeReport::default();
    let mut work = Vec::new();
    for (seq, op) in pending_in(tx)? {
        match classify(&op) {
            Class::Apply(kind) => work.push(Work { seq, op, kind }),
            Class::Deferred(_) => report.deferred += 1,
            Class::Invalid(reason) => report.invalid.push(InvalidOp {
                op_id: op.op_id,
                reason,
            }),
        }
    }
    library(tx, &work, &mut report)?;
    datasets(tx, &work, &mut report)?;
    apply_saves(tx, &work, &mut report)?;
    apply_settings(tx, &work, &mut report)?;
    apply_identity(tx, &work, &mut report)?;
    apply_friends(tx, &work, &mut report)?;
    Ok(report)
}

/// Marks `seqs` applied.
fn applied(tx: &Transaction<'_>, seqs: &[i64], report: &mut MergeReport) -> Result<()> {
    for seq in seqs {
        mark_applied_in(tx, *seq)?;
    }
    report.applied += u32::try_from(seqs.len()).unwrap_or(u32::MAX);
    Ok(())
}

/// Games and aliases: records first, then the alias rows they imply.
fn library(tx: &Transaction<'_>, work: &[Work], report: &mut MergeReport) -> Result<()> {
    let mut games = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let mut seqs = Vec::new();
    for item in work {
        let Some(id) = entity_id(&item.op) else {
            continue;
        };
        match item.kind {
            OpKind::Game => games.insert(id),
            OpKind::Alias => aliases.insert(id),
            _ => continue,
        };
        seqs.push(item.seq);
    }
    applied(tx, &seqs, report)?;

    let mut identities = Vec::new();
    for id in games {
        if materialize_game_in(tx, id, report)?.identity_changed {
            identities.push(id);
        }
    }
    materialize_aliases_in(tx, aliases, report)?;
    for id in identities {
        detect_in(tx, id, report)?;
    }
    Ok(())
}

/// Entities with several ops decided by the newest, in the order they first appear.
fn by_entity(work: &[Work], kind: OpKind) -> BTreeMap<&str, Vec<&Work>> {
    let mut groups: BTreeMap<&str, Vec<&Work>> = BTreeMap::new();
    for item in work.iter().filter(|item| item.kind == kind) {
        groups
            .entry(item.op.entity.as_str())
            .or_default()
            .push(item);
    }
    groups
}

/// What happened to the ops of one group.
fn settle(
    tx: &Transaction<'_>,
    group: &[&Work],
    outcome: Outcome,
    game: Option<Uuid>,
    report: &mut MergeReport,
) -> Result<()> {
    match outcome {
        Outcome::Waiting => report.deferred += u32::try_from(group.len()).unwrap_or(u32::MAX),
        Outcome::Done { changed } => {
            let seqs: Vec<i64> = group.iter().map(|item| item.seq).collect();
            applied(tx, &seqs, report)?;
            if let Some(game) = game.filter(|_| changed) {
                report.changed_games.insert(game);
            }
        }
    }
    Ok(())
}

fn datasets(tx: &Transaction<'_>, work: &[Work], report: &mut MergeReport) -> Result<()> {
    for item in work {
        let game = game_of(&item.op);
        let outcome = match (item.kind, game) {
            (OpKind::Playtime, Some(game)) => apply_playtime(tx, &item.op, game)?,
            (OpKind::Achievement, Some(game)) => apply_achievement(tx, &item.op, game)?,
            _ => continue,
        };
        settle(tx, &[item], outcome, game, report)?;
    }
    for (_, group) in by_entity(work, OpKind::AchievementDefinitions) {
        let game = game_of(&group[0].op);
        let outcome = match game {
            Some(game) => apply_definitions(tx, game)?,
            None => continue,
        };
        settle(tx, &group, outcome, game, report)?;
    }
    for (entity, group) in by_entity(work, OpKind::Session) {
        let outcome = apply_session(tx, entity)?;
        let game = group.first().and_then(|item| game_of(&item.op));
        settle(tx, &group, outcome, game, report)?;
    }
    for (entity, group) in by_entity(work, OpKind::ConfigProfile) {
        let outcome = apply_profile(tx, entity, report)?;
        settle(tx, &group, outcome, None, report)?;
    }
    for item in work.iter().filter(|item| item.kind == OpKind::Device) {
        applied(tx, &[item.seq], report)?;
        report.devices_changed = true;
    }
    Ok(())
}

impl Store {
    /// Stores received ops and applies everything unapplied, in one transaction: all of it
    /// happens or none. Ops that can't apply yet are kept and tried again by any later call.
    pub fn receive_batch(&self, ops: &[Value]) -> Result<(ReceivedOps, MergeReport)> {
        self.write(|tx| {
            let received = append_in(tx, ops)?;
            Ok((received, apply_in(tx)?))
        })
    }

    /// Applies the unapplied ops, as after open and after a game exits.
    pub fn apply_pending(&self) -> Result<MergeReport> {
        self.write(apply_in)
    }
}
