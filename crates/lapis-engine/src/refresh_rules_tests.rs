use std::collections::HashSet;
use std::sync::Arc;

use chrono::{TimeZone, Utc};
use lapis_domain::{
    AchievementDefinition, ArtworkImage, ArtworkKind, ArtworkSet, CanonicalId, DlcEntry,
    GameMetadata, ProtectionInfo,
};

use serde_json::json;

use super::*;
use crate::RefreshOptions;
use crate::error::LibraryError;
use crate::refresh_check::{Proposal, Staging, check};
#[cfg(unix)]
use crate::test_refresh::Script;
use crate::test_refresh::{Describers, FILES, bare, full_answer, game, open, staged};
use crate::test_support::Bed;

fn replacing() -> RefreshOptions {
    RefreshOptions {
        replace: true,
        language: None,
    }
}

#[test]
fn metadata_is_filled_or_replaced_and_keeps_what_is_the_players() {
    let now = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    let old = GameMetadata {
        description: Some("Mine".into()),
        notes: Some("Note".into()),
        collections: vec!["Favorites".into()],
        genres: vec!["Puzzle".into()],
        singleplayer: true,
        ..Default::default()
    };
    let theirs = GameMetadata {
        description: Some("Theirs".into()),
        notes: Some("Their note".into()),
        collections: vec!["Theirs".into()],
        engine: Some("Own".into()),
        source: Some("forged".into()),
        ..Default::default()
    };

    let filled = metadata(&old, theirs.clone(), "atlas", now, false);
    assert_eq!(filled.description.as_deref(), Some("Mine"));
    let replaced = metadata(&old, theirs, "atlas", now, true);
    assert_eq!(replaced.description.as_deref(), Some("Theirs"));
    for merged in [filled, replaced] {
        assert_eq!(merged.notes.as_deref(), Some("Note"));
        assert_eq!(merged.collections, ["Favorites"]);
        assert_eq!(merged.genres, ["Puzzle"], "what is left out blanks nothing");
        assert_eq!(merged.engine.as_deref(), Some("Own"));
        assert!(merged.singleplayer);
        assert_eq!(merged.source.as_deref(), Some("atlas"));
        assert_eq!(merged.fetched_on, Some(now));
        assert_eq!(merged.protection, ProtectionInfo::default());
    }
}

#[test]
fn artwork_is_added_by_kind_and_swapped_only_when_replacing() {
    let image = |kind, title: &str| ArtworkImage {
        title: Some(title.into()),
        ..ArtworkImage::new(kind)
    };
    let old = ArtworkSet {
        images: vec![
            image(ArtworkKind::Poster, "a"),
            image(ArtworkKind::Logo, "b"),
        ],
        ..Default::default()
    };
    let new = vec![
        image(ArtworkKind::Poster, "c"),
        image(ArtworkKind::Hero, "d"),
    ];
    let titles = |set: ArtworkSet| -> Vec<String> {
        set.images.into_iter().filter_map(|i| i.title).collect()
    };
    assert_eq!(titles(artwork(&old, new.clone(), false)), ["a", "b", "d"]);
    assert_eq!(titles(artwork(&old, new, true)), ["b", "c", "d"]);
}

#[test]
fn dlc_is_matched_by_id_then_name_and_never_removed_or_owned() {
    let entry = |id: Option<u64>, name: &str, description: Option<&str>| DlcEntry {
        canonical_id: id.map(CanonicalId::steam),
        name: name.into(),
        description: description.map(Into::into),
        ..Default::default()
    };
    let mut owned = entry(None, "Pack", Some("Mine"));
    owned.owned = true;
    let old = [
        owned,
        entry(Some(2), "Old name", None),
        entry(Some(3), "Kept", None),
    ];
    let mut claimed = entry(None, "New", None);
    claimed.owned = true;
    claimed.installed = true;
    let new = vec![
        entry(Some(1), "Pack", Some("Theirs")),
        entry(Some(2), "New name", Some("Text")),
        entry(Some(4), "Kept", None),
        claimed,
    ];

    let filled = dlc(&old, new.clone(), false);
    let names: Vec<_> = filled.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Pack", "Old name", "Kept", "Kept", "New"]);
    assert_eq!(filled[0].description.as_deref(), Some("Mine"));
    assert_eq!(filled[0].canonical_id, Some(CanonicalId::steam(1)));
    assert_eq!(filled[1].description.as_deref(), Some("Text"));
    assert!(filled[0].owned);
    assert!(!filled[4].owned && !filled[4].installed);

    let replaced = dlc(&old, new, true);
    assert_eq!(replaced[0].description.as_deref(), Some("Theirs"));
    assert_eq!(replaced[1].name, "New name");
    assert!(replaced[0].owned);
}

#[test]
fn achievements_keep_their_order_unless_replaced() {
    let one = |api: &str, name: &str, percent| AchievementDefinition {
        api_name: api.into(),
        name: name.into(),
        global_percent: percent,
        ..Default::default()
    };
    let old = [
        one("a", "A", Some(1.0)),
        one("b", "B", None),
        one("c", "C", None),
    ];
    let new = vec![
        one("d", "D", None),
        one("b", "B2", Some(2.0)),
        one("a", "A2", None),
    ];
    let read = |merged: Vec<AchievementDefinition>| -> Vec<_> {
        merged
            .into_iter()
            .map(|a| (a.name, a.global_percent))
            .collect()
    };
    let named = |list: &[(&str, Option<f32>)]| -> Vec<_> {
        list.iter().map(|(n, p)| ((*n).to_owned(), *p)).collect()
    };

    let none = HashSet::new();
    let filled = read(achievements(&old, new.clone(), &none, false));
    let expected = [("A", Some(1.0)), ("B", Some(2.0)), ("C", None), ("D", None)];
    assert_eq!(filled, named(&expected));
    let replaced = read(achievements(&old, new, &none, true));
    let expected = [
        ("D", None),
        ("B2", Some(2.0)),
        ("A2", Some(1.0)),
        ("C", None),
    ];
    assert_eq!(replaced, named(&expected));
}

#[test]
fn dlc_ids_are_matched_before_names() {
    let entry = |id: Option<u64>, name: &str| DlcEntry {
        canonical_id: id.map(CanonicalId::steam),
        name: name.into(),
        ..Default::default()
    };
    let old = [entry(Some(2), "Pack")];
    let new = vec![entry(None, "Pack"), entry(Some(2), "Pack Deluxe")];

    let merged = dlc(&old, new, true);
    let found: Vec<_> = merged
        .iter()
        .map(|d| (d.canonical_id.is_some(), d.name.as_str()))
        .collect();
    assert_eq!(found, [(true, "Pack Deluxe"), (false, "Pack")]);
}

#[test]
fn hidden_changes_only_when_the_provider_says_so() {
    let one = |hidden| AchievementDefinition {
        api_name: "a".into(),
        name: "A".into(),
        hidden,
        ..Default::default()
    };
    let unsaid = achievements(&[one(true)], vec![one(false)], &HashSet::new(), true);
    assert!(unsaid[0].hidden);
    let sent = HashSet::from(["a".to_owned()]);
    let said = achievements(&[one(true)], vec![one(false)], &sent, true);
    assert!(!said[0].hidden);
    let entries = json!([{"apiName": "a", "name": "A"},
                         {"apiName": "b", "name": "B", "hidden": false}]);
    let read = checked(json!({ "achievements": entries })).unwrap();
    assert_eq!(read.hidden_sent, HashSet::from(["b".to_owned()]));
}

const KEY: &str = "metadata:steam";

fn checked(answer: serde_json::Value) -> Result<Proposal, LibraryError> {
    // No image is named, so nothing is looked for here.
    let staging = Staging {
        dir: "staging".into(),
        real: "staging".into(),
    };
    check(serde_json::from_value(answer).unwrap(), &staging, KEY)
}

#[test]
fn a_version_that_says_nothing_is_none() {
    for version in [
        json!({}),
        json!({"other": 1}),
        json!({"buildId": "", "label": ""}),
    ] {
        let read = checked(json!({"availableVersion": version})).unwrap();
        assert_eq!(read.available_version, None, "{version}");
    }
    let read = checked(json!({"availableVersion": {"buildId": "9"}})).unwrap();
    assert_eq!(
        read.available_version.unwrap().build_id.as_deref(),
        Some("9")
    );
}

#[test]
fn a_working_dir_may_be_written_as_the_launcher_takes_it() {
    let action =
        |dir: &str| json!({"actions": [{"name": "P", "executable": "a.exe", "workingDir": dir}]});
    for dir in ["./", ".\\", "", ".", "sub/", "./sub\\"] {
        assert!(checked(action(dir)).is_ok(), "{dir}");
    }
    for dir in ["/", "\\", "/sub", "../", "sub/../.."] {
        assert!(checked(action(dir)).is_err(), "{dir}");
    }
}

#[tokio::test]
async fn one_bad_part_writes_nothing() {
    let bed = Bed::new();
    let id = bed.seed(70, bare);
    bed.put("data/outside.png", "secret");
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    let before = game(&engine, id).await;

    let art = |file: &str| json!({"artwork": [{"kind": "Poster", "file": file}]});
    let action =
        |executable: &str| json!({"actions": [{"name": "Play", "executable": executable}]});
    let outside = bed.path("data/outside.png");
    let bad = [
        action("/bin/sh"),
        action("C:\\Windows\\cmd.exe"),
        action("../game.exe"),
        json!({"actions": [{"name": "P", "executable": "a.exe", "workingDir": "../.."}]}),
        json!({"actions": [{"name": "P", "executable": "a.exe", "env": {"A": "1"}}]}),
        json!({"savePaths": [{"path": "/etc/game"}]}),
        json!({"savePaths": [{"path": "C:/saves"}]}),
        json!({"savePaths": [{"path": "%APPDATA%/Game", "workingDir": "\\saves"}]}),
        art("../../outside.png"),
        art(outside.to_str().unwrap()),
        art("missing.png"),
        json!({"artwork": [{"kind": "Poster", "remoteUrl": "file:///etc/passwd"}]}),
        json!({"metadata": {"website": "file:///etc/passwd"}}),
        json!({"dlc": [{"name": ""}]}),
        json!({"achievements": [{"apiName": "A", "name": "a", "globalPercent": 200.0}]}),
    ];
    for part in bad {
        let mut answer = full_answer();
        for (member, value) in part.as_object().unwrap() {
            answer[member] = value.clone();
        }
        sidecars.answer(answer, FILES);
        let refused = engine.refresh_metadata(id, replacing()).await.unwrap_err();
        assert_eq!(refused.code, "metadata.invalid", "{part}");
    }
    assert_eq!(game(&engine, id).await, before);
    assert!(engine.achievements(id).await.unwrap().is_empty());
    assert!(!engine.media_root().join(id.to_string()).exists());
    assert!(!staged(&bed, id));
    engine.shutdown().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_out_of_the_staging_folder_is_refused() {
    let bed = Bed::new();
    let id = bed.seed(70, bare);
    bed.put("data/secrets/a.png", "secret");
    let sidecars = Arc::new(Describers::default());
    let engine = open(&bed, &sidecars).await;
    sidecars.set(Script {
        result: json!({"artwork": [{"kind": "Poster", "file": "out/a.png"}]}),
        link: Some(("out", bed.path("data/secrets"))),
        ..Script::default()
    });
    let refused = engine.refresh_metadata(id, replacing()).await.unwrap_err();
    assert_eq!(refused.code, "metadata.invalid");
    assert!(game(&engine, id).await.artwork.images.is_empty());
    assert!(bed.path("data/secrets/a.png").is_file());
    engine.shutdown().await;
}
