use std::path::PathBuf;

use chrono::{DateTime, TimeZone};
use lapis_domain::{AchievementRarity, CanonicalId, UninstallOptions};
use serde_json::{json, to_value};

use super::*;
use crate::test_support::{Bed, until};
use crate::{ArtworkRequest, DlcInput};

fn art(source: PathBuf) -> ArtworkInput {
    ArtworkInput {
        kind: ArtworkKind::Other,
        source: Some(source),
        thumb_source: None,
        remote_url: None,
        thumb_url: None,
        stream_url: None,
        stream_kind: None,
        title: None,
        sort_order: 0,
    }
}

fn input(api_name: &str) -> AchievementInput {
    AchievementInput {
        api_name: api_name.to_owned(),
        name: format!("Name of {api_name}"),
        ..Default::default()
    }
}

fn report(api_name: &str) -> AchievementReport {
    AchievementReport {
        api_name: api_name.to_owned(),
        ..Default::default()
    }
}

fn progress(api_name: &str, current: u32, max: u32) -> AchievementReport {
    AchievementReport {
        current: Some(current),
        max: Some(max),
        ..report(api_name)
    }
}

fn when(second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, second).unwrap()
}

/// The achievements announced until the engine, which this shuts down, has stopped.
async fn announced(
    engine: &LapisEngine,
    events: &mut tokio::sync::broadcast::Receiver<EngineEvent>,
) -> Vec<String> {
    engine.shutdown().await;
    until(events, |e| *e == EngineEvent::ShutDown)
        .await
        .into_iter()
        .filter_map(|event| match event {
            EngineEvent::AchievementUnlocked { api_name, .. } => Some(api_name),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn only_the_names_are_required() {
    let minimal: AchievementInput =
        serde_json::from_value(json!({ "apiName": "A", "name": "First" })).unwrap();
    assert_eq!(minimal.global_percent, None);
    assert!(!minimal.hidden && minimal.icon.is_none() && minimal.icon_locked.is_none());

    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let hidden = AchievementInput {
        hidden: true,
        global_percent: Some(5.0),
        ..input("A")
    };

    let set = engine.set_achievements(id, vec![hidden]).await.unwrap();

    assert_eq!(engine.achievements(id).await.unwrap(), set);
    assert!(set[0].definition.hidden);
    assert_eq!(set[0].definition.description, None);
    let shown = to_value(&set[0]).unwrap();
    assert_eq!(shown["rarity"], json!(AchievementRarity::UltraRare));
    assert_eq!(shown["apiName"], "A");
    assert_eq!(shown["unlockedAt"], json!(null));
    engine.shutdown().await;
}

#[tokio::test]
async fn a_long_list_is_kept_in_order_and_owns_only_its_icons() {
    let bed = Bed::new();
    let id = bed.game(70);
    for name in ["poster.png", "header.png", "one.png", "two.png"] {
        bed.put(&format!("art/{name}"), name);
    }
    let (engine, _) = bed.open().await;
    let poster = || {
        let mut image = art(bed.path("art/poster.png"));
        image.kind = ArtworkKind::Poster;
        ArtworkRequest {
            images: vec![image],
            logo_position: None,
        }
    };
    let dlc = || {
        vec![DlcInput {
            canonical_id: Some(CanonicalId::steam(71)),
            name: "Extra".into(),
            header: Some(art(bed.path("art/header.png"))),
            ..Default::default()
        }]
    };
    let game = engine.set_artwork(id, poster()).await.unwrap();
    let poster_path = game.artwork.images[0].local_path.clone().unwrap();
    let game = engine.set_dlc(id, dlc()).await.unwrap();
    let header = game.dlc[0].header.clone().unwrap();
    let header_path = header.local_path.unwrap();

    let list: Vec<AchievementInput> = (0_u16..137)
        .map(|n| AchievementInput {
            // Not in the order the names would sort in.
            api_name: format!("ACH_{}", 137 - n),
            name: format!("Achievement {n}"),
            description: (n % 3 != 0).then(|| format!("Do thing {n}")),
            hidden: n % 5 == 0,
            global_percent: (n % 4 != 0).then(|| f32::from(n % 100) + 0.5),
            icon: (n == 0).then(|| art(bed.path("art/one.png"))),
            icon_locked: (n == 136).then(|| art(bed.path("art/two.png"))),
        })
        .collect();
    let set = engine.set_achievements(id, list.clone()).await.unwrap();

    assert_eq!(set.len(), 137);
    for (given, kept) in list.iter().zip(&set) {
        let kept = &kept.definition;
        assert_eq!(kept.api_name, given.api_name);
        assert_eq!(kept.name, given.name);
        assert_eq!(kept.description, given.description);
        assert_eq!(kept.hidden, given.hidden);
        assert_eq!(kept.global_percent, given.global_percent);
    }
    let icon = set[0].definition.icon.clone().unwrap();
    assert_eq!(icon.kind, ArtworkKind::Icon);
    let one = icon.local_path.unwrap();
    let two = set[136].definition.icon_locked.clone().unwrap();
    let two = two.local_path.unwrap();
    assert!(one.starts_with(&format!("{id}/achievements/")) && !one.contains('\\'));
    let root = engine.media_root();
    assert!(root.join(&one).is_file() && root.join(&two).is_file());

    engine.set_artwork(id, poster()).await.unwrap();
    engine.set_dlc(id, dlc()).await.unwrap();
    assert!(root.join(&one).is_file() && root.join(&two).is_file());
    engine.shutdown().await;

    let (engine, _) = bed.open().await;
    assert_eq!(engine.achievements(id).await.unwrap(), set);
    let shorter = list[..1].to_vec();
    let left = engine.set_achievements(id, shorter).await.unwrap();
    assert_eq!(left, set[..1]);
    assert!(root.join(&one).is_file() && !root.join(&two).exists());
    assert!(
        engine
            .set_achievements(id, Vec::new())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(!root.join(&one).exists());
    assert!(root.join(&poster_path).is_file() && root.join(&header_path).is_file());
    engine.shutdown().await;
}

#[tokio::test]
async fn each_achievement_is_announced_once() {
    let bed = Bed::new();
    let id = bed.game(70);
    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let unlock = |report| engine.unlock_achievement(id, report);

    // Before any definition.
    let early = AchievementReport {
        unlocked_at: Some(when(9)),
        ..report("EARLY")
    };
    assert!(unlock(early.clone()).await.unwrap().first_unlock);
    assert!(!unlock(early.clone()).await.unwrap().first_unlock);
    let earlier = AchievementReport {
        unlocked_at: Some(when(2)),
        ..early
    };
    let result = unlock(earlier).await.unwrap();
    assert!(!result.first_unlock);
    assert_eq!(result.progress.unlocked_at, Some(when(2)));

    let part = unlock(progress("COUNT", 3, 10)).await.unwrap();
    assert!(!part.first_unlock);
    assert_eq!(part.progress.unlocked_at, None);
    let full = unlock(progress("COUNT", 11, 10)).await.unwrap();
    assert!(full.first_unlock);
    assert_eq!(full.progress.current, Some(11));
    assert!(full.progress.unlocked_at.is_some());

    let list = vec![input("EARLY"), input("COUNT")];
    let set = engine.set_achievements(id, list).await.unwrap();
    assert_eq!(set[0].progress.unlocked_at, Some(when(2)));
    assert_eq!(set[1].progress, full.progress);
    engine.set_achievements(id, Vec::new()).await.unwrap();
    assert_eq!(announced(&engine, &mut events).await, ["EARLY", "COUNT"]);

    let (engine, _) = bed.open().await;
    let mut events = engine.subscribe();
    let again = engine
        .unlock_achievement(id, report("EARLY"))
        .await
        .unwrap();
    assert!(!again.first_unlock);
    assert_eq!(again.progress.unlocked_at, Some(when(2)));
    let set = engine.set_achievements(id, vec![input("EARLY")]).await;
    assert_eq!(set.unwrap()[0].progress.unlocked_at, Some(when(2)));
    assert!(announced(&engine, &mut events).await.is_empty());
}

#[tokio::test]
async fn refusals_copy_and_write_nothing() {
    let bed = Bed::new();
    let id = bed.game(70);
    for name in ["ok.png", "new.png", "clip.mp4"] {
        bed.put(&format!("art/{name}"), name);
    }
    let (engine, _) = bed.open().await;
    let with_icon = |api_name: &str, file: &str| AchievementInput {
        icon: Some(art(bed.path(&format!("art/{file}")))),
        ..input(api_name)
    };
    let first = vec![with_icon("A", "ok.png")];
    let before = engine.set_achievements(id, first).await.unwrap();
    let folder = engine
        .media_root()
        .join(id.to_string())
        .join("achievements");
    let count = || fs::read_dir(&folder).unwrap().count();
    let percent = |p| AchievementInput {
        global_percent: Some(p),
        ..input("B")
    };

    let bad_entry = "library.invalidAchievement";
    let cases = [
        (
            AchievementInput {
                name: " ".into(),
                ..input("B")
            },
            bad_entry,
        ),
        (input(""), bad_entry),
        (input(&"x".repeat(257)), bad_entry),
        (input("NEW"), bad_entry),
        (percent(-0.1), bad_entry),
        (percent(100.1), bad_entry),
        (percent(f32::NAN), bad_entry),
        (with_icon("B", "missing.png"), "media.invalidSource"),
        (with_icon("B", "clip.mp4"), "media.unsupportedType"),
    ];
    for (bad, code) in cases {
        // A good entry first: its file must not be copied either.
        let list = vec![with_icon("NEW", "new.png"), bad];
        let refused = engine.set_achievements(id, list).await.unwrap_err();
        assert_eq!(refused.code, code, "{}", refused.message);
    }
    let many = vec![input("A"); MAX_ACHIEVEMENTS + 1];
    let refused = engine.set_achievements(id, many).await.unwrap_err();
    assert_eq!(refused.code, bad_entry);
    assert_eq!(engine.achievements(id).await.unwrap(), before);
    assert_eq!(count(), 1);

    let reports = [
        report(""),
        AchievementReport {
            current: Some(1),
            ..report("A")
        },
        AchievementReport {
            max: Some(1),
            ..report("A")
        },
        progress("A", 0, 0),
    ];
    for bad in reports {
        let refused = engine.unlock_achievement(id, bad).await.unwrap_err();
        assert_eq!(refused.code, bad_entry, "{}", refused.message);
    }
    assert_eq!(engine.achievements(id).await.unwrap(), before);

    let unknown = Uuid::new_v4();
    let refused = engine.set_achievements(unknown, Vec::new()).await;
    assert_eq!(refused.unwrap_err().code, "game.notFound");
    let refused = engine.achievements(unknown).await.unwrap_err();
    assert_eq!(refused.code, "game.notFound");
    let refused = engine.unlock_achievement(unknown, report("A")).await;
    assert_eq!(refused.unwrap_err().code, "game.notFound");
    bed.store().claim_uninstall(id, &"held").unwrap();
    let busy = engine.set_achievements(id, Vec::new()).await.unwrap_err();
    assert_eq!(busy.code, "game.busy");
    engine.shutdown().await;
}

#[tokio::test]
async fn uninstalling_media_forgets_the_icons_and_keeps_the_unlocks() {
    let bed = Bed::new();
    let id = bed.game(70);
    bed.put("art/one.png", "one.png");
    let (engine, _) = bed.open().await;
    let mut remote = art(bed.path("art/one.png"));
    remote.remote_url = Some("https://example.invalid/one.png".into());
    let entry = AchievementInput {
        icon: Some(remote),
        icon_locked: Some(art(bed.path("art/one.png"))),
        ..input("A")
    };
    engine.set_achievements(id, vec![entry]).await.unwrap();
    engine.unlock_achievement(id, report("A")).await.unwrap();

    let media = UninstallOptions {
        media: true,
        ..Default::default()
    };
    engine.uninstall_game(id, media).await.unwrap();

    let kept = engine.achievements(id).await.unwrap();
    let icon = kept[0].definition.icon.as_ref().unwrap();
    assert_eq!((&icon.local_path, &icon.thumb_path), (&None, &None));
    assert!(icon.remote_url.is_some());
    assert_eq!(kept[0].definition.icon_locked, None);
    assert!(kept[0].progress.unlocked_at.is_some());

    let record = UninstallOptions {
        remove_record: true,
        ..Default::default()
    };
    engine.uninstall_game(id, record).await.unwrap();
    let gone = engine.achievements(id).await.unwrap_err();
    assert_eq!(gone.code, "game.notFound");
    engine.shutdown().await;
}
