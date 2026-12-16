//! `prepare` before the packs go on: its files, a refusal and a skip.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use lapis_domain::{OverlayBinding, OverlayManifest, ProtectionInfo, overlay_bindings_key};
use lapis_fs::{OverlayFile, OverlayRequest, OverlaySource};

use super::*;
use crate::test_support::Fixture;
use crate::{LaunchNotice, OverlayApplier, PrepareFuture, PrepareOutcome, PrepareRequest};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mode {
    Files,
    Refuse,
    Skip,
}

/// Stages `cfg/prepared.ini` for each binding, or refuses, or skips; applies like the fake.
#[derive(Debug)]
struct Preparing {
    mode: Mode,
    staging: PathBuf,
}

impl OverlayApplier for Preparing {
    fn apply(
        &self,
        game_root: &Path,
        binding: &OverlayBinding,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
    ) -> std::result::Result<OverlayManifest, OverlayRefusal> {
        self.apply_prepared(game_root, binding, protection, now, &[])
    }

    fn prepare<'a>(&'a self, request: PrepareRequest<'a>) -> PrepareFuture<'a> {
        Box::pin(async move {
            let dir = self.staging.join(&request.binding.extension_id);
            fs::create_dir_all(dir.join("cfg")).unwrap();
            fs::write(dir.join("cfg/prepared.ini"), "prepared").unwrap();
            let refusal = OverlayRefusal {
                code: "overlay.prepareFailed",
                message: "the sidecar exited".into(),
            };
            match self.mode {
                Mode::Refuse => Err(refusal),
                Mode::Skip => Ok(PrepareOutcome {
                    staging_dir: Some(dir),
                    skipped: Some(refusal),
                    ..Default::default()
                }),
                Mode::Files => Ok(PrepareOutcome {
                    files: vec![OverlayFile {
                        path: "cfg/prepared.ini".into(),
                        source: OverlaySource::File(dir.join("cfg/prepared.ini")),
                    }],
                    staging_dir: Some(dir),
                    skipped: None,
                }),
            }
        })
    }

    fn apply_prepared(
        &self,
        game_root: &Path,
        binding: &OverlayBinding,
        protection: &ProtectionInfo,
        now: DateTime<Utc>,
        prepared: &[OverlayFile],
    ) -> std::result::Result<OverlayManifest, OverlayRefusal> {
        let request = OverlayRequest {
            provider: binding.extension_id.clone(),
            version: Some("1".to_owned()),
            files: prepared.to_vec(),
            protection: protection.clone(),
            confirmed: binding.confirmed,
            applied_at: now,
        };
        lapis_fs::apply_overlay(game_root, &request).map_err(|e| OverlayRefusal {
            code: "fake.refused",
            message: e.to_string(),
        })
    }
}

async fn launch(mode: Mode) -> (Fixture, std::result::Result<Vec<LaunchNotice>, LaunchError>) {
    let f = Fixture::new();
    let binding = OverlayBinding {
        extension_id: "pack".into(),
        confirmed: false,
        extra_files: Vec::new(),
    };
    f.store
        .set_setting(&overlay_bindings_key(f.game), &vec![binding])
        .unwrap();
    let applier = Preparing {
        mode,
        staging: f.path("staging"),
    };
    let launcher = f
        .open_with(lapis_domain::Os::Windows, Arc::new(applier))
        .await
        .0;
    let result = launcher.launch(f.request()).await;
    let result = result
        .map(|handle| handle.notices)
        .map_err(|failure| failure.error);
    (f, result)
}

#[tokio::test]
async fn prepared_files_go_on_with_the_pack_and_staging_is_removed() {
    let (f, result) = launch(Mode::Files).await;
    let notices = result.unwrap();
    assert!(notices.is_empty(), "{notices:?}");
    assert_eq!(f.read("game/cfg/prepared.ini"), "prepared");
    let layer = &f.entity().overlay.layers[0];
    assert_eq!(layer.files[0].relative_path, "cfg/prepared.ini");
    assert!(!f.path("staging/pack").exists());
    assert!(f.runner.started().contains(&"game.exe".to_owned()));
}

#[tokio::test]
async fn a_refused_prepare_stops_the_launch_before_anything_goes_on() {
    let (f, result) = launch(Mode::Refuse).await;
    match result {
        Err(LaunchError::Overlay {
            extension_id, code, ..
        }) => assert_eq!(
            (extension_id.as_str(), code),
            ("pack", "overlay.prepareFailed")
        ),
        other => panic!("{other:?}"),
    }
    assert!(!f.path("game/cfg").exists());
    assert!(f.entity().overlay.layers.is_empty());
    assert!(!f.runner.started().contains(&"game.exe".to_owned()));
}

#[tokio::test]
async fn a_skipped_prepare_is_a_notice_and_the_launch_goes_on() {
    let (f, result) = launch(Mode::Skip).await;
    let notices = result.unwrap();
    assert!(notices.iter().any(|n| matches!(n,
        LaunchNotice::OverlayPrepareSkipped { extension_id, code, .. }
            if extension_id == "pack" && code == "overlay.prepareFailed")));
    assert!(!f.path("game/cfg").exists());
    assert!(!f.path("staging/pack").exists());
    assert!(f.runner.started().contains(&"game.exe".to_owned()));
}
