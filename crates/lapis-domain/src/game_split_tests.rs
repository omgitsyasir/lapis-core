use std::collections::BTreeSet;

use chrono::{TimeZone, Utc};
use serde_json::{Map, Value, json};

use super::*;
use crate::*;

fn entry(id: Option<u64>, name: &str, installed: bool, over: Option<bool>) -> DlcEntry {
    DlcEntry {
        canonical_id: id.map(CanonicalId::steam),
        name: name.into(),
        installed,
        active_override: over,
        ..Default::default()
    }
}

fn full_game() -> GameEntity {
    let mut game = GameEntity::new(CanonicalId::steam(70), "Half-Life");
    let at = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();

    game.state = GameState::Installed;
    game.state_detail = Some("detail".into());
    game.install_dir = Some("games/half-life".into());
    game.install_origin = InstallOrigin::Adopted;
    game.install_size_bytes = Some(5_000_000_000);
    game.tree_hash = Some(format!("tree:blake3:{}", "a".repeat(64)));
    game.version = Some(GameVersion {
        build_id: Some("100".into()),
        ..Default::default()
    });
    game.available_version = Some(GameVersion::default());
    game.dlc = vec![
        DlcEntry {
            owned: true,
            released_on: Some(at),
            header: Some(ArtworkImage::new(ArtworkKind::Header)),
            size_bytes: Some(9),
            description: Some("more".into()),
            ..entry(Some(71), "Extra", true, Some(false))
        },
        entry(None, "Local pack", true, None),
    ];
    for dlc in &mut game.dlc {
        dlc.active = dlc.effective_active();
    }
    game.sources = vec![GameSource::new(GameSourceKind::Depot, "steam-tool", "70")];
    game.metadata.developers = vec!["Valve".into()];
    game.artwork.images = vec![ArtworkImage::new(ArtworkKind::Poster)];
    game.actions = vec![LaunchAction::primary("Play", "hl.exe")];
    game.scripts.pre_launch = Some(ScriptHook::new("scripts/pre.ps1"));
    game.roms = vec![RomEntry::new("roms/game.bin", "psx")];
    game.save_paths = vec![SavePathRule::file("%APPDATA%/hl", vec![Os::Windows])];
    game.config_profiles = vec![ConfigProfile::new(
        "Deck",
        ConfigTarget::StreamingClient {
            client_id: "deck".into(),
        },
    )];
    game.user.favorite = true;
    game.overlay.layers = vec![OverlayLayer {
        provider_key: "lapis-gbe".into(),
        version: None,
        tree_hash: None,
        applied_at: at,
        files: vec![],
    }];
    game.probe = Some(GameProbe {
        will_use_emu: true,
        probed_at: Some(at),
        ..Default::default()
    });
    game.suggested_save_paths = vec![RuleSuggestion::new(
        SavePathRule::file("%APPDATA%/hl/cfg", vec![]),
        "store",
    )];
    game.suggested_config_paths = vec![RuleSuggestion::new(
        ConfigPathRule {
            path: "{InstallDir}/hl.cfg".into(),
            snapshot: false,
        },
        "store",
    )];
    game
}

fn object(value: impl serde::Serialize) -> Map<String, Value> {
    match serde_json::to_value(value).unwrap() {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

fn keys(map: &Map<String, Value>) -> BTreeSet<String> {
    map.keys().cloned().collect()
}

#[test]
fn split_then_join_gives_the_entity_back() {
    let game = full_game();
    let (record, install) = game.split();

    assert_eq!(GameEntity::join(record, install), game);
}

#[test]
fn the_parts_hold_what_the_classification_says() {
    let (record, install) = full_game().split();

    assert_eq!(record.title, "Half-Life");
    assert_eq!(record.dlc.len(), 2);
    assert_eq!(install.state, GameState::Installed);
    assert!(install.scripts.pre_launch.is_some());
    assert_eq!(install.dlc.len(), 2);
    assert_eq!(install.dlc[0].active_override, Some(false));
    assert!(!install.suggested_save_paths.is_empty());
}

#[test]
fn dlc_flags_match_by_canonical_id_then_name() {
    let record = GameRecord {
        dlc: vec![
            DlcCatalogEntry {
                canonical_id: Some(CanonicalId::steam(2)),
                name: "B".into(),
                ..Default::default()
            },
            DlcCatalogEntry {
                name: "Named".into(),
                ..Default::default()
            },
        ],
        ..GameEntity::new(CanonicalId::steam(1), "G").split().0
    };
    let flag = |id: Option<u64>, name: &str, over| DlcInstall {
        canonical_id: id.map(CanonicalId::steam),
        name: name.into(),
        installed: true,
        active_override: over,
    };
    let install = DeviceInstall {
        dlc: vec![
            flag(None, "Named", Some(true)),
            flag(Some(2), "renamed", Some(false)),
            flag(Some(9), "Gone", None),
        ],
        ..Default::default()
    };
    let game = GameEntity::join(record, install);

    assert_eq!(game.dlc[0].active_override, Some(false));
    assert!(game.dlc[0].installed && !game.dlc[0].active);
    assert_eq!(game.dlc[1].active_override, Some(true));
    assert!(game.dlc[1].active);
    assert_eq!(game.dlc.len(), 2);
}

#[test]
fn duplicate_dlc_take_their_flags_in_order() {
    let mut game = GameEntity::new(CanonicalId::steam(1), "G");
    game.dlc = vec![
        entry(Some(5), "Same", true, None),
        entry(Some(5), "Same", false, Some(true)),
    ];
    for dlc in &mut game.dlc {
        dlc.active = dlc.effective_active();
    }
    let (record, install) = game.split();

    assert_eq!(GameEntity::join(record, install), game);
}

#[test]
fn dlc_without_flags_are_not_installed() {
    let mut game = GameEntity::new(CanonicalId::steam(1), "G");
    game.dlc = vec![entry(Some(5), "A", true, Some(true))];
    let (record, _) = game.split();
    let joined = GameEntity::join(record, DeviceInstall::default());

    assert!(!joined.dlc[0].installed && !joined.dlc[0].active);
    assert_eq!(joined.dlc[0].active_override, None);
}

#[test]
fn install_keys_are_the_keys_of_a_device_install() {
    let mut serialized = keys(&object(DeviceInstall::default()));
    assert!(serialized.remove("dlc"));
    let listed: BTreeSet<String> = INSTALL_KEYS.iter().map(|k| (*k).to_owned()).collect();

    assert_eq!(serialized, listed);
    let flag = keys(&object(DlcInstall::default()));
    let listed: BTreeSet<String> = DLC_INSTALL_KEYS
        .iter()
        .chain(&["canonicalId", "name"])
        .map(|k| (*k).to_owned())
        .collect();
    assert_eq!(flag, listed);
}

#[test]
fn every_entity_key_is_in_exactly_one_place() {
    let game = full_game();
    let (record, _) = game.split();
    let mut all = keys(&object(&record));
    let record_count = all.len();
    all.extend(INSTALL_KEYS.iter().map(|k| (*k).to_owned()));
    all.extend(DERIVED_KEYS.iter().map(|k| (*k).to_owned()));

    assert_eq!(
        all.len(),
        record_count + INSTALL_KEYS.len() + DERIVED_KEYS.len()
    );
    // `dlc` is a record key that also carries install flags.
    assert_eq!(all, keys(&object(&game)));

    let dlc = object(&game.dlc[0]);
    let mut all = keys(&object(&record.dlc[0]));
    all.extend(
        DLC_INSTALL_KEYS
            .iter()
            .chain(DLC_DERIVED_KEYS)
            .map(|k| (*k).to_owned()),
    );
    assert_eq!(all, keys(&dlc));
}

#[test]
fn split_document_matches_the_typed_split() {
    let game = full_game();
    let (record, install) = split_document(object(&game));
    let (typed_record, typed_install) = game.split();

    assert_eq!(
        Value::Object(record),
        serde_json::to_value(typed_record).unwrap()
    );
    assert_eq!(
        Value::Object(install),
        serde_json::to_value(typed_install).unwrap()
    );
}

#[test]
fn split_document_keeps_unknown_keys_in_the_record() {
    let mut doc = object(full_game());
    doc.insert("futureField".into(), json!({"a": 1}));
    doc["dlc"][0]["futureDlcField"] = json!(3);
    let (record, install) = split_document(doc);

    assert_eq!(record["futureField"], json!({"a": 1}));
    assert_eq!(record["dlc"][0]["futureDlcField"], json!(3));
    assert!(!install.contains_key("futureField"));
    assert!(!record.contains_key("state") && !record.contains_key("playtime"));
    assert!(
        !record["dlc"][0]
            .as_object()
            .unwrap()
            .contains_key("installed")
    );
}

#[test]
fn split_document_of_a_bare_document_is_empty_of_install_data() {
    let (record, install) = split_document(Map::new());

    assert!(record.is_empty() && install.is_empty());
}

#[test]
fn a_record_never_holds_pending_sync_or_aliases() {
    let mut game = full_game();
    game.actions[0].pending = true;
    game.sync.pending_ops = 3;
    game.aliases = vec![uuid::Uuid::new_v4()];

    let (record, install) = game.split();
    let document = serde_json::to_string(&record).unwrap();
    for word in ["pending", "\"sync\"", "aliases"] {
        assert!(!document.contains(word), "{word}");
    }
    assert!(record.actions.iter().all(|a| !a.pending));
    let joined = GameEntity::join(record, install);
    assert_eq!(joined.sync, Default::default());
    assert!(joined.aliases.is_empty());
}
