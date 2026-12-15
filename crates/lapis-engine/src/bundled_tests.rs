//! Bundled extensions: installed or updated on open, enabled when new, never uninstalled.

use lapis_domain::ExtensionSource;

use super::*;
use crate::{BundledReport, StartupReport};

fn bundle(bed: &Bed, file: &str, bytes: &[u8]) {
    bed.put(&format!("bundled/{file}"), "");
    fs::write(bed.path(&format!("bundled/{file}")), bytes).unwrap();
}

async fn open_bundled(bed: &Bed) -> (LapisEngine, StartupReport) {
    let mut config = bed.config();
    config.bundled_extensions_dir = Some(bed.path("bundled"));
    LapisEngine::open(config).await.unwrap()
}

#[tokio::test]
async fn a_bundled_package_is_installed_enabled_and_updated_on_open() {
    let bed = Bed::new();
    bundle(&bed, "data.zip", &package("1.0.0"));
    let (engine, report) = open_bundled(&bed).await;
    assert_eq!(report.bundled.installed, ["data"]);
    let record = engine.extensions().await.unwrap().extensions.remove(0);
    assert_eq!(record.source, ExtensionSource::Bundled);
    assert!(record.enabled);

    // It can be disabled, not uninstalled.
    engine.set_enabled("data", false).await.unwrap();
    let refused = engine.uninstall_extension("data").await.unwrap_err();
    assert_eq!(refused.code, "extension.bundled");
    assert!(bed.path("data/extensions/data/1.0.0").is_dir());
    // Nothing else replaces it.
    bed.put("in/x", "");
    let file = bed.path("in/data.zip");
    fs::write(&file, package("3.0.0")).unwrap();
    let refused = engine.install_extension_file(&file).await.unwrap_err();
    assert_eq!(refused.code, "extension.sourceConflict");
    engine.shutdown().await;

    bundle(&bed, "data.zip", &package("2.0.0"));
    let (engine, report) = open_bundled(&bed).await;
    assert_eq!(report.bundled.updated, ["data"]);
    assert!(report.bundled.installed.is_empty());
    let record = engine.extensions().await.unwrap().extensions.remove(0);
    assert_eq!(record.version, "2.0.0");
    assert!(!record.enabled, "the player's choice is kept");
    engine.shutdown().await;

    for version in ["2.0.0", "1.5.0"] {
        bundle(&bed, "data.zip", &package(version));
        let (engine, report) = open_bundled(&bed).await;
        assert_eq!(report.bundled, BundledReport::default());
        let record = engine.extensions().await.unwrap().extensions.remove(0);
        assert_eq!(record.version, "2.0.0");
        engine.shutdown().await;
    }
}

#[tokio::test]
async fn other_platforms_are_skipped_and_failures_reported() {
    let bed = Bed::new();
    let mut linux = manifest("1.0.0");
    linux.id = "tux".into();
    linux.platforms = vec!["linux".into()];
    let linux = serde_json::to_vec(&linux).unwrap();
    bundle(
        &bed,
        "a.zip",
        &zip(&[("lapis-extension.json", &linux), ("data.json", b"{}")]),
    );
    bundle(&bed, "b.zip", b"not a zip");
    let (engine, report) = open_bundled(&bed).await;
    assert!(report.bundled.installed.is_empty());
    assert_eq!(report.bundled.failed.len(), 1);
    assert_eq!(report.bundled.failed[0].file, "b.zip");
    let logged = engine
        .diagnostics(DiagnosticFilter::default())
        .await
        .unwrap();
    assert!(
        logged
            .iter()
            .any(|d| d.message.starts_with("bundled b.zip"))
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn a_user_install_of_the_same_id_is_kept() {
    let bed = Bed::new();
    let source = Arc::new(Source::default());
    source.publish("1.0.0");
    let engine = open(&bed, &source).await;
    engine
        .install_extension("o/r", Default::default())
        .await
        .unwrap();
    engine.shutdown().await;

    bundle(&bed, "data.zip", &package("9.0.0"));
    let (engine, report) = open_bundled(&bed).await;
    assert!(report.bundled.installed.is_empty() && report.bundled.updated.is_empty());
    assert_eq!(report.bundled.failed[0].file, "data.zip");
    assert!(
        report.bundled.failed[0]
            .reason
            .contains("already installed from somewhere else")
    );
    let record = engine.extensions().await.unwrap().extensions.remove(0);
    assert_eq!(record.source, ExtensionSource::Github);
    assert_eq!(record.version, "1.0.0");
    engine.shutdown().await;
}
