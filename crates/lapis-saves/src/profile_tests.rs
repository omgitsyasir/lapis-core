use std::fs;

use lapis_domain::{ConfigFileSwap, ConfigTarget, Os, Runtime};

use super::*;
use crate::HostEnv;
use crate::profile_journal::backup_path;

struct Fixture {
    dir: tempfile::TempDir,
    game: Uuid,
}

impl Fixture {
    fn new() -> Self {
        let f = Self {
            dir: tempfile::tempdir().unwrap(),
            game: Uuid::new_v4(),
        };
        f.put("game/video.ini", "host video");
        f.put(&f.stored("video.ini"), "tv video");
        f.put(&f.stored("input.ini"), "tv input");
        f
    }

    fn put(&self, relative: &str, text: &str) {
        let path = self.dir.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, relative: &str) -> Option<String> {
        fs::read_to_string(self.dir.path().join(relative)).ok()
    }

    fn stored(&self, name: &str) -> String {
        format!("data/config-profiles/{}/{name}", self.game)
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    fn apply(&self, game: Uuid, files: &[(&str, &str)]) -> Result<Vec<SkippedSession>> {
        let ctx = ResolveContext {
            env: HostEnv::new(Os::Windows, self.dir.path().join("home")),
            runtime: Runtime::Native,
            install_dir: self.dir.path().join("game"),
            prefix: None,
            users: Default::default(),
        };
        let mut profile = ConfigProfile::new("tv", ConfigTarget::Default);
        profile.files = files
            .iter()
            .map(|(live, stored)| ConfigFileSwap {
                live_path: (*live).to_owned(),
                stored_path: (*stored).to_owned(),
            })
            .collect();
        apply_profile(&ctx, &self.data(), game, &profile)
    }

    /// `input.ini` doesn't exist on the host.
    fn swap(&self) -> Result<Vec<SkippedSession>> {
        let files = [("video.ini", "video.ini"), ("input.ini", "input.ini")];
        self.apply(self.game, &files)
    }

    fn set_phase(&self, phase: Phase) {
        let session = session_dir(&self.data(), self.game);
        let mut journal = load(&session).unwrap().unwrap();
        journal.phase = phase;
        save(&session, &journal).unwrap();
    }

    fn assert_host_restored(&self) {
        assert_eq!(self.read("game/video.ini").as_deref(), Some("host video"));
        assert_eq!(self.read("game/input.ini"), None);
    }
}

#[test]
fn swaps_in_and_back_keeping_the_session_edits() {
    let f = Fixture::new();
    f.swap().unwrap();
    assert_eq!(f.read("game/video.ini").as_deref(), Some("tv video"));
    assert_eq!(f.read("game/input.ini").as_deref(), Some("tv input"));
    assert!(matches!(f.swap(), Err(SavesError::SessionActive)));

    f.put("game/video.ini", "tv video edited");
    fs::remove_file(f.dir.path().join("game/input.ini")).unwrap();
    assert!(restore_profile(&f.data(), f.game).unwrap());

    f.assert_host_restored();
    assert_eq!(
        f.read(&f.stored("video.ini")).as_deref(),
        Some("tv video edited")
    );
    assert_eq!(f.read(&f.stored("input.ini")).as_deref(), Some("tv input"));
    assert!(!restore_profile(&f.data(), f.game).unwrap());
}

#[test]
fn recovery_depends_on_how_far_the_session_got() {
    // Swapping: the live files may be half written, so they are not captured.
    // Restoring: they may already be the host's, which must not reach the profile.
    for phase in [Phase::Swapping, Phase::Restoring] {
        let f = Fixture::new();
        f.swap().unwrap();
        f.put("game/video.ini", "host video");
        f.set_phase(phase);

        assert_eq!(recover_profiles(&f.data(), &[]).unwrap(), [f.game]);
        f.assert_host_restored();
        assert_eq!(f.read(&f.stored("video.ini")).as_deref(), Some("tv video"));
    }

    let f = Fixture::new();
    f.swap().unwrap();
    f.put("game/video.ini", "edited before the crash");
    assert_eq!(recover_profiles(&f.data(), &[]).unwrap(), [f.game]);
    f.assert_host_restored();
    assert_eq!(
        f.read(&f.stored("video.ini")).as_deref(),
        Some("edited before the crash")
    );
}

#[test]
fn one_live_file_cannot_be_swapped_twice() {
    let f = Fixture::new();
    f.swap().unwrap();
    assert!(matches!(
        f.apply(Uuid::new_v4(), &[("VIDEO.ini", "v")]),
        Err(SavesError::LiveFileInUse { game_id, .. }) if game_id == f.game
    ));

    let fresh = Fixture::new();
    assert!(matches!(
        fresh.apply(fresh.game, &[("video.ini", "a"), ("Video.ini", "b")]),
        Err(SavesError::DuplicateLivePath(_))
    ));
}

#[test]
fn stored_paths_stay_in_the_profile() {
    let f = Fixture::new();
    for stored in ["../x", "a/../../x", "/x", "", "%APPDATA%/*"] {
        let live = if stored.contains('*') {
            stored
        } else {
            "video.ini"
        };
        assert!(
            matches!(
                f.apply(f.game, &[(live, stored)]),
                Err(SavesError::InvalidProfilePath { .. })
            ),
            "{stored}"
        );
    }
    f.assert_host_restored();
}

#[test]
fn recovery_goes_on_past_a_broken_session() {
    let f = Fixture::new();
    // Both sort before the fixture's game.
    let (unreadable, no_backup) = (Uuid::from_u128(1), Uuid::from_u128(2));
    f.put("game/b.ini", "host b");
    f.apply(unreadable, &[("a.ini", "a.ini")]).unwrap();
    f.apply(no_backup, &[("b.ini", "b.ini")]).unwrap();
    f.swap().unwrap();
    fs::write(session_dir(&f.data(), unreadable).join("journal.json"), "{").unwrap();
    fs::remove_file(backup_path(&session_dir(&f.data(), no_backup), 0)).unwrap();

    let Err(SavesError::RecoveryFailed { recovered, failed }) = recover_profiles(&f.data(), &[])
    else {
        panic!("expected the two broken sessions to be reported");
    };
    assert_eq!(recovered, [f.game]);
    let failed: Vec<Uuid> = failed.iter().map(|(game, _)| *game).collect();
    assert_eq!(failed, [unreadable, no_backup]);
    f.assert_host_restored();
}

#[test]
fn a_corrupt_journal_is_skipped_and_reported() {
    let f = Fixture::new();
    let broken = Uuid::from_u128(1);
    f.apply(broken, &[("a.ini", "a.ini")]).unwrap();
    fs::write(session_dir(&f.data(), broken).join("journal.json"), "{").unwrap();

    let skipped = f.swap().unwrap();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].game_id, broken);
    assert_eq!(f.read("game/video.ini").as_deref(), Some("tv video"));
    // Its own game still can't be applied over the backups.
    assert!(matches!(
        f.apply(broken, &[("b.ini", "b.ini")]),
        Err(SavesError::Json { .. })
    ));
}

#[test]
fn recovery_leaves_kept_games_alone() {
    let f = Fixture::new();
    f.swap().unwrap();

    assert!(recover_profiles(&f.data(), &[f.game]).unwrap().is_empty());
    assert_eq!(f.read("game/video.ini").as_deref(), Some("tv video"));
    assert_eq!(recover_profiles(&f.data(), &[]).unwrap(), [f.game]);
    f.assert_host_restored();
}

#[test]
fn the_swapped_files_are_known_while_the_profile_is_on() {
    let f = Fixture::new();
    let data = f.dir.path().join("data");
    assert!(swapped_files(&data, f.game).unwrap().is_empty());

    f.swap().unwrap();
    let swapped = swapped_files(&data, f.game).unwrap();
    assert!(!swapped.is_empty() && swapped.iter().all(|p| p.is_file()));

    restore_profile(&data, f.game).unwrap();
    assert!(swapped_files(&data, f.game).unwrap().is_empty());
}
