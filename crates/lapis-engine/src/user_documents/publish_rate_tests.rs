//! What this device sends stays within what a friend takes in a minute, so a changed profile
//! is not lost among statements and presences that say nothing new.

use std::sync::Arc;
use std::time::Duration;

use super::friend_helpers_tests::{hash_of, png, register};
use super::link_tests::{FakeLink, seed_game};
use super::presence_build::publish_presence;
use super::stats_build::publish_stats;
use crate::test_remote::{run_for, settle};
use crate::test_support::request;
use crate::user_identity::api::require_ready;
use crate::user_identity::test_support::{Dev, TestClock};
use crate::{LapisEngine, ProfileInput};

fn named(name: &str) -> ProfileInput {
    ProfileInput {
        display_name: name.to_owned(),
        ..ProfileInput::default()
    }
}

/// A friend of `x` on a clock the test moves, and the link between them.
async fn friend_of(x: &Dev) -> (Dev, Arc<TestClock>, Arc<FakeLink>) {
    let clock = TestClock::new();
    let shared = Arc::clone(&clock);
    let y = Dev::with(|config| config.clock = shared).await;
    y.engine.create_identity().await.unwrap();
    let of = require_ready(&x.engine.shared()).unwrap();
    let friend = require_ready(&y.engine.shared()).unwrap().user_id;
    register(&y, &of.user_id, &of.public_key);
    let link = FakeLink::new();
    link.attach(&x.engine).await;
    link.attach(&y.engine).await;
    link.befriend(&of.user_id, &friend);
    (y, clock, link)
}

async fn assert_newest(x: &LapisEngine, y: &Dev, name: &str, avatar: &[u8]) {
    let id = require_ready(&x.shared()).unwrap().user_id;
    let held = y.engine.friend_documents(id.as_str()).await.unwrap();
    let profile = held.profile.expect("a profile");
    assert_eq!(profile.display_name, name);
    assert_eq!(profile.avatar_hash, Some(hash_of(avatar)));
}

#[tokio::test]
async fn a_rotated_users_profile_and_avatar_reach_a_friend_within_a_minute() {
    let x = Dev::new().await;
    x.engine.create_identity().await.unwrap();
    for _ in 0..4 {
        x.engine.rotate_user_key().await.unwrap();
    }
    // A presence and stats under the newest key, as a device that has run a while holds.
    let inner = x.engine.shared();
    publish_presence(&inner, true).unwrap();
    publish_stats(&inner).unwrap();
    let (y, _clock, link) = friend_of(&x).await;
    let avatar = png(500);

    x.engine.set_profile(named("Ada")).await.unwrap();
    x.engine.set_avatar(avatar.clone()).await.unwrap();
    while link.pump().await {}

    assert_newest(&x.engine, &y, "Ada", &avatar).await;
}

#[tokio::test(start_paused = true)]
async fn a_run_that_changes_every_two_seconds_does_not_crowd_out_the_profile() {
    let mut game = None;
    let x = Dev::seeded(|bed| {
        game = Some(seed_game(bed, 100, "providera:100", "Example Game", 60, 3));
    })
    .await;
    let game = game.unwrap();
    x.engine.create_identity().await.unwrap();
    let (y, clock, link) = friend_of(&x).await;
    run_for(Duration::from_secs(2)).await;
    x.engine.launch(request(game)).await.unwrap();
    settle().await;
    let avatar = png(500);
    for n in 0..30 {
        let change = [("level".to_owned(), Some(n.to_string()))].into();
        x.engine.set_run_attributes(game, change).await.unwrap();
        run_for(Duration::from_secs(2)).await;
        clock.advance_ms(2_000);
        while link.pump().await {}
    }
    x.engine.set_profile(named("Ada")).await.unwrap();
    x.engine.set_avatar(avatar.clone()).await.unwrap();
    while link.pump().await {}

    assert_newest(&x.engine, &y, "Ada", &avatar).await;
}
