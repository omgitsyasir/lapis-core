use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use lapis_domain::CanonicalId;
use serde_json::Value;

use super::manifest_cache::{Clock, SaveManifest};
use super::manifest_fetch::FixtureManifest;
use super::manifest_index::build_index;
use super::manifest_lookup::{lookup, normalise};
use crate::SaveManifestConfig;
use crate::probe_dto::MatchedBy;

pub(crate) const YAML: &str = include_str!("../../tests/fixtures/ludusavi/manifest.yaml");

#[derive(Debug)]
pub(crate) struct FakeClock(Mutex<DateTime<Utc>>);

impl FakeClock {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(
            Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
        )))
    }

    fn advance(&self, by: TimeDelta) {
        *self.0.lock().unwrap() += by;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

fn index_of(dir: &Path) -> std::path::PathBuf {
    std::fs::write(dir.join("m.yaml"), YAML).unwrap();
    let index = dir.join("index.jsonl");
    assert_eq!(build_index(&dir.join("m.yaml"), &index).unwrap(), 4);
    index
}

#[test]
fn titles_are_normalised() {
    assert_eq!(
        normalise("The Witcher® 3: Wild Hunt"),
        "the witcher 3 wild hunt"
    );
    assert_eq!(normalise("  Assassin’s Creed™ II "), "assassins creed ii");
    assert_eq!(normalise("Baldur's Gate -- 3"), "baldurs gate 3");
    assert_eq!(normalise("©"), "");
}

#[test]
fn the_index_keeps_files_and_ids_and_skips_registry_only_games() {
    let dir = tempfile::tempdir().unwrap();
    let index = index_of(dir.path());
    let text = std::fs::read_to_string(&index).unwrap();
    assert!(!text.contains("Registry Only") && !text.contains("HKEY"));

    let (witcher, by) = lookup(&index, "the witcher 3 wild hunt", None)
        .unwrap()
        .unwrap();
    assert_eq!(
        (witcher.title.as_str(), by),
        ("The Witcher® 3: Wild Hunt", MatchedBy::Title)
    );
    assert_eq!(witcher.steam_id, Some(292030));
    assert_eq!(witcher.install_dirs, ["The Witcher 3 Wild Hunt"]);
    let config = witcher.files.iter().find(|f| f.config).unwrap();
    assert_eq!(config.path, "<winDocuments>/The Witcher 3/user.settings");
    assert_eq!(config.os, ["windows"]);
    let sav = witcher
        .files
        .iter()
        .find(|f| f.path.ends_with(".sav"))
        .unwrap();
    assert!(sav.os.is_empty() && !sav.config);

    let (aliased, _) = lookup(&index, "WITCHER 3: GOTY", None).unwrap().unwrap();
    assert_eq!(aliased.title, witcher.title);
    let (by_id, by) = lookup(&index, "Not the title", Some(367520))
        .unwrap()
        .unwrap();
    assert_eq!(
        (by_id.title.as_str(), by),
        ("Hollow Knight", MatchedBy::StoreId)
    );
    assert!(
        lookup(&index, "Registry Only Game", Some(111))
            .unwrap()
            .is_none()
    );
    assert!(lookup(&index, "Unknown", None).unwrap().is_none());
}

fn manifest(dir: &Path, fetcher: &Arc<FixtureManifest>, clock: &Arc<FakeClock>) -> SaveManifest {
    manifest_with(dir, fetcher, clock, SaveManifestConfig::default())
}

fn manifest_with(
    dir: &Path,
    fetcher: &Arc<FixtureManifest>,
    clock: &Arc<FakeClock>,
    config: SaveManifestConfig,
) -> SaveManifest {
    SaveManifest::new(dir, config, fetcher.clone(), clock.clone())
}

fn checked_at(dir: &Path) -> String {
    let meta = std::fs::read(dir.join("cache/save-manifest/meta.json")).unwrap();
    let meta: Value = serde_json::from_slice(&meta).unwrap();
    meta["checkedAt"].as_str().unwrap().to_owned()
}

#[test]
fn ids_match_only_in_the_namespaces_the_host_lists() {
    let dir = tempfile::tempdir().unwrap();
    let fetcher = Arc::new(FixtureManifest::new(YAML, "\"v1\""));
    let clock = FakeClock::new();
    let id = CanonicalId::steam(367520);
    let plain = manifest(dir.path(), &fetcher, &clock);
    assert!(plain.find("Something", Some(&id)).0.is_none());

    let config = SaveManifestConfig {
        id_namespaces: vec!["steam".into()],
        ..Default::default()
    };
    let listed = manifest_with(dir.path(), &fetcher, &clock, config);
    let (found, warning) = listed.find("Something", Some(&id));
    assert_eq!(found.unwrap().1, MatchedBy::StoreId);
    assert_eq!(warning, None);
}

#[test]
fn the_cache_is_checked_again_weekly_with_its_tag() {
    let dir = tempfile::tempdir().unwrap();
    let fetcher = Arc::new(FixtureManifest::new(YAML, "\"v1\""));
    let clock = FakeClock::new();
    let cache = manifest(dir.path(), &fetcher, &clock);

    assert!(cache.find("Hollow Knight", None).0.is_some());
    assert_eq!(fetcher.calls(), 1);
    let folder = dir.path().join("cache/save-manifest");
    assert!(folder.join("index.jsonl").is_file() && folder.join("meta.json").is_file());
    assert!(!folder.join("manifest.yaml.part").exists());
    let first = checked_at(dir.path());

    clock.advance(TimeDelta::days(6));
    assert!(cache.find("Hollow Knight", None).0.is_some());
    assert_eq!(fetcher.calls(), 1);

    clock.advance(TimeDelta::days(1));
    assert!(cache.find("Hollow Knight", None).0.is_some());
    assert_eq!(fetcher.calls(), 2);
    assert_eq!(fetcher.etags_sent(), [None, Some("\"v1\"".to_owned())]);
    assert_ne!(checked_at(dir.path()), first, "a 304 moves checkedAt on");

    let config = SaveManifestConfig {
        url: "https://example.invalid/other.yaml".into(),
        ..Default::default()
    };
    let moved = manifest_with(dir.path(), &fetcher, &clock, config);
    fetcher.set_body(YAML.replace("Hollow Knight", "Hollow Night"), "\"v2\"");
    assert!(moved.find("Hollow Night", None).0.is_some());
    assert_eq!(fetcher.calls(), 3);
    assert_eq!(fetcher.etags_sent()[2], None);
}

#[test]
fn a_failed_download_keeps_the_old_index_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let fetcher = Arc::new(FixtureManifest::new(YAML, "\"v1\""));
    let clock = FakeClock::new();
    let cache = manifest(dir.path(), &fetcher, &clock);
    cache.find("Hollow Knight", None);

    fetcher.set_failing(true);
    clock.advance(TimeDelta::days(8));
    let (found, warning) = cache.find("Hollow Knight", None);
    assert!(found.is_some());
    assert_eq!(warning, Some("saveManifest.unavailable"));

    let empty = tempfile::tempdir().unwrap();
    let offline = Arc::new(FixtureManifest::unavailable());
    let (found, warning) = manifest(empty.path(), &offline, &clock).find("Hollow Knight", None);
    assert!(found.is_none());
    assert_eq!(warning, Some("saveManifest.unavailable"));

    let broken = Arc::new(FixtureManifest::new("- not\n- a map\n", "\"x\""));
    let (found, warning) = manifest(empty.path(), &broken, &clock).find("x", None);
    assert!(found.is_none());
    assert_eq!(warning, Some("saveManifest.badResponse"));
}
