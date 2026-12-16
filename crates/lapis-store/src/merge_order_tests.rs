//! The merge is a function of the set of ops: any order, any batching, any repetition gives
//! the same state, and applying appends nothing for what arrived.

use chrono::Utc;
use lapis_domain::{
    AchievementDefinition, AchievementProgress, BlobRef, ConfigFileSwap, ConfigProfile,
    ConfigTarget, Hlc, OpChange, ProfileBlobs, save_node_id,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::Store;
use crate::test_support::{all_ops, at, game, ops_json, remote_op, state_snapshot};

const BLOB: &str = "cd00000000000000000000000000000000000000000000000000000000000001";

struct World {
    ops: Vec<Value>,
    a: Store,
    b: Store,
    g1: Uuid,
}

fn definition(api: &str) -> AchievementDefinition {
    AchievementDefinition {
        api_name: api.into(),
        name: format!("Name {api}"),
        ..AchievementDefinition::default()
    }
}

fn progress(second: u32) -> AchievementProgress {
    AchievementProgress {
        unlocked_at: Some(at(second)),
        current: None,
        max: None,
    }
}

/// Two devices that write through the public calls, one after hearing from the other, and
/// ops that conflict on purpose.
fn world() -> World {
    let a = Store::open_in_memory_as(Some("a")).unwrap();
    let g1 = a.upsert_game(&game(1)).unwrap();
    a.edit_game(g1, |g| {
        g.title = "One!".into();
        g.user.favorite = true;
        g.user.tags = Some(vec!["x".into()]);
        Ok(())
    })
    .unwrap();
    let session = a.start_session(g1, "a", at(1)).unwrap();
    a.end_session(session.id, at(31)).unwrap();
    a.set_achievements(g1, &[definition("ACH"), definition("B")])
        .unwrap();
    a.record_achievement(g1, "ACH", "a", &progress(5)).unwrap();
    let mut profile = ConfigProfile::new("Deck", ConfigTarget::Default);
    profile.files.push(ConfigFileSwap {
        live_path: "%APPDATA%/g/a.ini".into(),
        stored_path: "p/a.ini".into(),
    });
    let mut blobs = ProfileBlobs::new();
    let copy = BlobRef {
        blob: BLOB.into(),
        size_bytes: 4,
        media_type: None,
    };
    blobs
        .entry(profile.id)
        .or_default()
        .insert("p/a.ini".into(), copy);
    a.set_config_profiles(g1, &[profile], &blobs).unwrap();
    let g2 = a.upsert_game(&game(2)).unwrap();
    a.delete_game(g2).unwrap();
    let g3 = a.upsert_game(&game(3)).unwrap();

    let b = Store::open_in_memory_as(Some("b")).unwrap();
    b.receive_batch(&ops_json(&a)).unwrap();
    b.edit_game(g1, |g| {
        g.title = "Bee".into();
        g.user.hidden = true;
        Ok(())
    })
    .unwrap();
    let session = b.start_session(g1, "b", at(2)).unwrap();
    b.end_session(session.id, at(12)).unwrap();
    b.record_achievement(g1, "ACH", "b", &progress(2)).unwrap();
    b.upsert_game(&game(4)).unwrap();
    b.delete_game(g3).unwrap();

    let mut ops = ops_json(&b);
    let wall = u64::try_from(Utc::now().timestamp_millis()).unwrap() + 60_000;
    let entity = g1.to_string();
    let tie = |device: &str, counter: u32, field: &str, value: Value| {
        let change = OpChange::Set(value);
        remote_op(
            device,
            Hlc::new(wall, counter),
            "game",
            &entity,
            field,
            change,
        )
    };
    ops.push(tie("a2", 0, "/title", json!("tie a2")));
    ops.push(tie("b2", 0, "/title", json!("tie b2")));
    ops.push(tie("a2", 5, "/user/description", json!("from a2")));
    ops.push(tie("b2", 5, "/user/description", json!("from b2")));
    ops.push(remote_op(
        "c",
        Hlc::new(wall, 1),
        "hologram",
        &entity,
        "",
        OpChange::Set(json!(1)),
    ));
    ops.push(remote_op(
        "c",
        Hlc::new(wall, 2),
        "game",
        &entity,
        "/nope",
        OpChange::Set(json!(1)),
    ));
    ops.extend(save_ops(g1, wall));
    World { ops, a, b, g1 }
}

/// A root save, and two devices that each saved on top of it: diverged heads, and an older
/// head of one device that the newer one replaces.
fn save_ops(game: Uuid, wall: u64) -> Vec<Value> {
    let node = |device: &str, counter: u32, manifest: char, parents: &[String]| {
        let manifest = manifest.to_string().repeat(64);
        let id = save_node_id(&game, &manifest, parents);
        let value = json!({
            "gameId": game.to_string(), "parents": parents, "manifest": manifest,
            "deviceId": device, "savedAt": "2026-01-01T00:00:00Z", "sizeBytes": 1,
            "playtimeSeconds": 0, "reason": null,
        });
        let hlc = Hlc::new(wall, counter);
        (
            id.clone(),
            remote_op(device, hlc, "saveNode", &id, "", OpChange::Set(value)),
        )
    };
    let head = |device: &str, counter: u32, node: &str| {
        let entity = format!("{game}/{device}");
        let value = json!({"node": node});
        let hlc = Hlc::new(wall, counter);
        remote_op(device, hlc, "saveHead", &entity, "", OpChange::Set(value))
    };
    let (root, root_op) = node("s1", 10, '1', &[]);
    let (left, left_op) = node("s1", 11, '2', std::slice::from_ref(&root));
    let (right, right_op) = node("s2", 11, '3', std::slice::from_ref(&root));
    vec![
        root_op,
        left_op,
        right_op,
        head("s1", 12, &root),
        head("s1", 13, &left),
        head("s2", 12, &right),
    ]
}

/// A small deterministic generator, so a failure repeats.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap()
    }

    fn shuffled(&mut self, ops: &[Value]) -> Vec<Value> {
        let mut ops = ops.to_vec();
        for i in (1..ops.len()).rev() {
            ops.swap(i, self.next() % (i + 1));
        }
        ops
    }
}

fn deliver(ops: &[Value], batches: &mut dyn FnMut() -> usize) -> Store {
    let store = Store::open_in_memory().unwrap();
    let mut rest = ops;
    while !rest.is_empty() {
        let (now, later) = rest.split_at(batches().clamp(1, rest.len()));
        store.receive_batch(now).unwrap();
        rest = later;
    }
    store
}

fn at_once(ops: &[Value]) -> Store {
    deliver(ops, &mut || usize::MAX)
}

#[test]
fn any_order_batching_and_repetition_gives_the_same_state() {
    let world = world();
    let reference = state_snapshot(&at_once(&world.ops));
    let records = reference["records"].as_array().unwrap();
    assert_eq!(records.len(), 2, "games 1 and 4 are left: {records:?}");
    let first = records
        .iter()
        .find(|r| r["id"] == json!(world.g1.to_string()))
        .unwrap();
    assert_eq!(first["fields"]["/title"], json!("tie b2"));
    assert_eq!(first["fields"]["/user/description"], json!("from b2"));

    assert_eq!(first["profiles"].as_array().unwrap().len(), 1);
    assert_eq!(reference["playtime"].as_array().unwrap().len(), 2);
    assert_eq!(reference["unlocks"].as_array().unwrap().len(), 2);
    assert_eq!(reference["definitions"].as_array().unwrap().len(), 2);
    assert_eq!(reference["sessions"].as_array().unwrap().len(), 2);
    assert_eq!(reference["intervals"].as_array().unwrap().len(), 2);
    assert_eq!(reference["conflicts"].as_array().unwrap().len(), 1);

    let mut reversed = world.ops.clone();
    reversed.reverse();
    assert_eq!(state_snapshot(&at_once(&reversed)), reference);

    let mut lcg = Lcg(7);
    for round in 0..8 {
        let shuffled = lcg.shuffled(&world.ops);
        assert_eq!(
            state_snapshot(&at_once(&shuffled)),
            reference,
            "shuffle {round}"
        );

        let mut sizes = Lcg(round + 100);
        let split = deliver(&shuffled, &mut || 1 + sizes.next() % 9);
        assert_eq!(state_snapshot(&split), reference, "batches {round}");

        let mut doubled = shuffled.clone();
        doubled.extend(lcg.shuffled(&world.ops));
        assert_eq!(
            state_snapshot(&at_once(&doubled)),
            reference,
            "doubled {round}"
        );
    }
}

#[test]
fn two_devices_that_hear_each_other_converge_on_the_synced_state() {
    let world = world();
    let extras = &world.ops[ops_json(&world.b).len()..];
    world.a.receive_batch(&world.ops).unwrap();
    world.b.receive_batch(extras).unwrap();

    let reference = state_snapshot(&at_once(&world.ops));
    assert_eq!(state_snapshot(&world.a), reference);
    assert_eq!(state_snapshot(&world.b), reference);
}

#[test]
fn applying_appends_nothing_and_neither_do_unchanged_local_writes() {
    let world = world();
    let store = at_once(&world.ops);

    assert_eq!(all_ops(&store).len(), world.ops.len());
    let before = all_ops(&store).len();

    store.edit_game(world.g1, |_| Ok(())).unwrap();
    let profile = store.game(world.g1).unwrap().unwrap().config_profiles;
    assert_eq!(profile.len(), 1);
    assert_eq!(
        store
            .note_config_profiles(world.g1, &ProfileBlobs::new())
            .unwrap(),
        0
    );
    let defs: Vec<AchievementDefinition> = store
        .achievements(world.g1)
        .unwrap()
        .into_iter()
        .map(|a| a.definition)
        .collect();
    store.set_achievements(world.g1, &defs).unwrap();

    assert_eq!(all_ops(&store).len(), before);
}

#[test]
fn ops_that_are_never_applied_stay_unapplied() {
    let world = world();
    let store = at_once(&world.ops);

    let report = store.apply_pending().unwrap();

    assert_eq!(report.applied, 0);
    assert_eq!(report.deferred, 1, "the op of an unknown kind");
    assert_eq!(report.invalid.len(), 1, "the field no game has");
}
