//! What the version 17 tests put in a version 16 database.

use chrono::{TimeZone, Utc};
use lapis_domain::{
    ArtworkImage, ArtworkKind, CanonicalId, ConfigProfile, ConfigTarget, DlcEntry, GameEntity,
    GameProbe, GameSource, GameSourceKind, GameState, GameVersion, InstallOrigin, LaunchAction,
    OverlayLayer, RuleSuggestion, SavePathRule, ScriptHook,
};
use rusqlite::Connection;

use crate::codec::time_to_text;
use crate::test_support::at;

/// An entity with something in every part of the split.
pub(super) fn full_game() -> GameEntity {
    let mut game = GameEntity::new(CanonicalId::steam(70), "Half-Life");
    let when = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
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
            canonical_id: Some(CanonicalId::steam(71)),
            name: "Extra".into(),
            owned: true,
            installed: true,
            active_override: Some(false),
            released_on: Some(when),
            header: Some(ArtworkImage::new(ArtworkKind::Header)),
            ..Default::default()
        },
        DlcEntry {
            name: "Pack".into(),
            installed: true,
            active: true,
            ..Default::default()
        },
    ];
    game.sources = vec![GameSource::new(GameSourceKind::Depot, "steam-tool", "70")];
    game.metadata.developers = vec!["Valve".into()];
    game.artwork.images = vec![ArtworkImage::new(ArtworkKind::Poster)];
    game.actions = vec![LaunchAction::primary("Play", "hl.exe")];
    game.actions[0].id = "play".into();
    game.scripts.pre_launch = Some(ScriptHook::new("scripts/pre.ps1"));
    game.save_paths = vec![SavePathRule::file("%APPDATA%/hl", vec![])];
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
        applied_at: when,
        files: vec![],
    }];
    game.probe = Some(GameProbe {
        will_use_emu: true,
        ..Default::default()
    });
    game.suggested_save_paths = vec![RuleSuggestion::new(
        SavePathRule::file("%APPDATA%/hl/cfg", vec![]),
        "store",
    )];
    game.playtime.record_session("pc", at(1), 60);
    game
}

/// The `games` row a version 16 upsert wrote: columns and a whole-entity document.
pub(super) fn insert_v16_game(conn: &Connection, game: &GameEntity, document: &str) {
    conn.execute(
        "INSERT INTO games (id, canonical_id, title, state, state_detail, install_dir,
             install_size_bytes, tree_hash, document, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'c', 'u')",
        rusqlite::params![
            game.id.to_string(),
            game.canonical_id.to_string(),
            game.title,
            "Installed",
            game.state_detail,
            game.install_dir.as_ref().and_then(|d| d.to_str()),
            game.install_size_bytes.map(|s| s as i64),
            game.tree_hash,
            document,
        ],
    )
    .unwrap();
}

pub(super) fn v16_document(game: &GameEntity) -> String {
    let stored = GameEntity {
        playtime: Default::default(),
        ..game.clone()
    };
    serde_json::to_string(&stored).unwrap()
}

pub(super) fn children(conn: &Connection, id: &str) {
    let at = time_to_text(at(1));
    conn.execute_batch(&format!(
        "INSERT INTO play_sessions (id, game_id, device_id, started_at) VALUES ('s', '{id}', 'pc', '{at}');
         INSERT INTO playtime_totals (game_id, device_id, seconds, sessions, first_played, last_played)
             VALUES ('{id}', 'pc', 60, 1, '{at}', '{at}');
         INSERT INTO achievements (game_id, api_name, position, document) VALUES ('{id}', 'A', 0, '{{}}');
         INSERT INTO achievement_unlocks (game_id, api_name, device) VALUES ('{id}', 'A', 'pc');
         INSERT INTO save_lineage (game_id, provider, save_id, saved_at, recorded_at)
             VALUES ('{id}', 'local', 'a', 't', 't');
         INSERT INTO transfer_jobs (id, kind, state, game_id, document, created_at, updated_at)
             VALUES ('j', 'Install', 'Completed', '{id}', '{{}}', 't', 't');
         INSERT INTO uninstalls (game_id, document, started_at) VALUES ('{id}', '{{}}', 't');
         INSERT INTO game_stats (game_id, platform, name, value, updated_at)
             VALUES ('{id}', 'steam', 'kills', '3', 't');"
    ))
    .unwrap();
}
