use std::sync::Arc;

use lapis_domain::{CanonicalId, GameEntity, GameState, Os, SavePathRule};
use lapis_saves::HostEnv;

use super::wiki::{CargoQuery, FixtureWiki};
use crate::LapisEngine;
use crate::probe_dto::{MatchedBy, SuggestedKind, SuggestedRule};
use crate::test_support::Bed;

const BY_APPID: &str = include_str!("../../tests/fixtures/pcgw/cargo_by_appid.json");
const BY_TITLE: &str = include_str!("../../tests/fixtures/pcgw/cargo_by_title.json");
const WIKITEXT: &str = include_str!("../../tests/fixtures/pcgw/parse_wikitext.json");

async fn engine(bed: &Bed, wiki: Arc<FixtureWiki>) -> LapisEngine {
    let mut config = bed.config();
    config.host = Some(
        HostEnv::new(Os::Windows, bed.path("home"))
            .with_var("LOCALAPPDATA", bed.path("local").to_string_lossy()),
    );
    config.wiki = wiki;
    LapisEngine::open(config).await.unwrap().0
}

fn celeste() -> Arc<FixtureWiki> {
    Arc::new(
        FixtureWiki::new()
            .with_cargo(CargoQuery::BySteamAppId(504230), BY_APPID)
            .with_cargo(CargoQuery::ByTitle("Celeste".into()), BY_TITLE)
            .with_page("Celeste", WIKITEXT)
            .with_page("Hollow Knight", WIKITEXT),
    )
}

#[tokio::test]
async fn a_steam_game_is_found_by_appid_and_paths_are_checked_here() {
    let bed = Bed::new();
    let id = bed.seed(504230, |g| {
        g.title = "Celeste".into();
        g.save_paths = vec![SavePathRule::file("{InstallDir}/keep", vec![])];
    });
    bed.put("local/Celeste/Saves/slot0.celeste", "x");
    let wiki = celeste();
    let engine = engine(&bed, wiki.clone()).await;

    let found = engine.suggest_save_paths(id).await.unwrap();
    let source = found.source.unwrap();
    assert_eq!(
        (source.page.as_str(), source.matched_by),
        ("Celeste", MatchedBy::SteamAppId)
    );
    assert_eq!(wiki.queries(), [CargoQuery::BySteamAppId(504230)]);

    let by_template = |t: &str| found.rules.iter().find(|r| r.template == t).unwrap();
    let local = by_template("{{p|localappdata}}\\Celeste\\Saves");
    assert!(local.exists && local.skipped.is_none());
    assert_eq!(local.kind, SuggestedKind::Save);
    assert_eq!(
        local.resolved_path.as_deref(),
        Some(bed.path("local/Celeste/Saves").as_path())
    );
    let missing = by_template("{{P|game}}\\Saves\\settings.celeste");
    assert!(!missing.exists && missing.rule.is_some());
    let steam = by_template("{{p|steam}}\\userdata\\{{p|uid}}\\504230\\remote");
    assert!(steam.rule.is_none() && steam.skipped.is_some());
    let registry = by_template("{{p|hkcu}}\\Software\\Extremely OK Games\\Celeste");
    assert!(registry.skipped.is_some() && !registry.exists);
    assert!(
        by_template("{{p|game}}\\Saves\\*.celeste")
            .skipped
            .is_some()
    );
    // The Linux rule is not for this Windows host.
    assert!(
        by_template("{{p|xdgdatahome}}/Celeste/Saves")
            .resolved_path
            .is_none()
    );

    let game = engine.game(id).await.unwrap().unwrap();
    assert_eq!(
        game.save_paths,
        [SavePathRule::file("{InstallDir}/keep", vec![])]
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn other_games_and_empty_answers_fall_back_to_the_title() {
    let bed = Bed::new();
    let local = {
        let mut game = GameEntity::new(CanonicalId::parse("local:celeste").unwrap(), "Celeste");
        game.state = GameState::Catalog;
        bed.store().upsert_game(&game).unwrap()
    };
    let steam_miss = bed.seed(1, |g| g.title = "Celeste".into());
    let nothing = bed.seed(2, |g| g.title = "Unknown".into());
    let wiki = celeste();
    let engine = engine(&bed, wiki.clone()).await;

    let found = engine.suggest_save_paths(local).await.unwrap();
    assert_eq!(found.source.unwrap().matched_by, MatchedBy::Title);
    let found = engine.suggest_save_paths(steam_miss).await.unwrap();
    assert_eq!(found.source.unwrap().matched_by, MatchedBy::Title);
    assert_eq!(
        wiki.queries(),
        [
            CargoQuery::ByTitle("Celeste".into()),
            CargoQuery::BySteamAppId(1),
            CargoQuery::ByTitle("Celeste".into()),
        ]
    );
    let none = engine.suggest_save_paths(nothing).await.unwrap();
    assert!(none.source.is_none() && none.rules.is_empty());

    let unknown = engine
        .suggest_save_paths(uuid::Uuid::new_v4())
        .await
        .unwrap_err();
    assert_eq!(unknown.code, "game.notFound");
    engine.shutdown().await;
}

#[tokio::test]
async fn ludusavi_rules_follow_the_wikis_and_say_where_they_come_from() {
    use crate::probe_dto::SuggestionProvider;
    use crate::{FixtureManifest, SaveManifestConfig};

    let bed = Bed::new();
    let id = bed.seed(504230, |g| g.title = "Celeste".into());
    let hollow = bed.seed(367520, |g| g.title = "Renamed".into());
    let mut config = bed.config();
    config.host = Some(HostEnv::new(Os::Windows, bed.path("home")));
    config.wiki = celeste();
    let yaml = super::manifest_tests::YAML.replace("\nHollow Knight:\n", "\nCeleste:\n");
    assert!(
        yaml.contains("\nCeleste:\n"),
        "the fixture must have LF line endings"
    );
    config.manifest_fetcher = Arc::new(FixtureManifest::new(yaml, "\"v1\""));
    config.save_manifest = SaveManifestConfig {
        id_namespaces: vec!["steam".into()],
        ..Default::default()
    };
    let engine = LapisEngine::open(config).await.unwrap().0;

    let found = engine.suggest_save_paths(id).await.unwrap();
    let manifest = found.manifest.unwrap();
    assert_eq!(
        (manifest.title.as_str(), manifest.matched_by),
        ("Celeste", MatchedBy::Title)
    );
    let first = found
        .rules
        .iter()
        .position(|r| r.provider == SuggestionProvider::Ludusavi)
        .unwrap();
    assert!(first > 0);
    assert!(
        found.rules[first..]
            .iter()
            .all(|r| r.provider == SuggestionProvider::Ludusavi)
    );
    let low = found
        .rules
        .iter()
        .find(|r| r.template == "<winLocalAppDataLow>/Team Cherry/Hollow Knight")
        .unwrap();
    assert_eq!((low.kind, low.os), (SuggestedKind::Save, Os::Windows));
    assert_eq!(
        low.rule.as_ref().unwrap().path,
        "%LOCALLOW%/Team Cherry/Hollow Knight"
    );
    let ludusavi_config = |r: &&SuggestedRule| {
        r.provider == SuggestionProvider::Ludusavi && r.kind == SuggestedKind::Config
    };
    let config = found.rules.iter().find(ludusavi_config).unwrap();
    assert_eq!(config.os, Os::Windows, "no OS named: this device's");
    let json = serde_json::to_value(low).unwrap();
    assert_eq!(json["provider"], "ludusavi");

    let by_id = engine.suggest_save_paths(hollow).await.unwrap();
    assert_eq!(by_id.manifest.unwrap().matched_by, MatchedBy::StoreId);
    engine.shutdown().await;
}
