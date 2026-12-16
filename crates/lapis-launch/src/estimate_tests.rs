use std::fs::File;
use std::time::SystemTime;

use chrono::TimeDelta;
use lapis_domain::{Os, Runtime};
use lapis_saves::HostEnv;

use super::*;
use crate::test_support::Fixture;

/// A run that started 1000 s ago and was last seen `seen` s into it.
struct Run {
    f: Fixture,
    started: DateTime<Utc>,
}

impl Run {
    fn new(seen: i64) -> Self {
        let f = Fixture::new();
        let started = Utc::now() - TimeDelta::seconds(1000);
        f.store.start_session(f.game, "pc", started).unwrap();
        let run = Self { f, started };
        let session = run.session();
        run.f.store.touch_session(session.id, run.at(seen)).unwrap();
        // Written before the run.
        run.written("game/save/slot", -100);
        run
    }

    fn at(&self, seconds: i64) -> DateTime<Utc> {
        self.started + TimeDelta::seconds(seconds)
    }

    fn session(&self) -> PlaySession {
        self.f.store.sessions(self.f.game).unwrap().remove(0)
    }

    fn written(&self, file: &str, seconds: i64) {
        self.f.put(file, "x");
        let time = SystemTime::from(self.at(seconds));
        let file = File::options().write(true).open(self.f.path(file)).unwrap();
        file.set_modified(time).unwrap();
    }

    fn record(session_id: Uuid) -> RunRecord {
        RunRecord {
            session_id,
            runtime: Runtime::Native,
            prefix: None,
            fingerprint: None,
            users: Default::default(),
            ipc_token: None,
        }
    }

    fn host(&self) -> HostEnv {
        HostEnv::new(Os::Windows, self.f.path("home"))
    }

    /// Ends the run as it would be found `now` s into it, and returns how long it counted.
    fn closed(&self, now: i64, boot: Option<i64>) -> i64 {
        let session = self.session();
        let record = Some(Self::record(session.id));
        let mut closing = Closing::default();
        let (now, boot) = (self.at(now), boot.map(|b| self.at(b)));
        close_run(
            &self.f.store,
            &self.host(),
            &self.f.path("data"),
            &session,
            record,
            now,
            boot,
            &mut closing,
        );
        assert!(closing.failed.is_empty(), "{:?}", closing.failed);
        self.counted()
    }

    fn counted(&self) -> i64 {
        let session = self.session();
        assert!(session.estimated);
        (session.ended_at.unwrap() - self.started).num_seconds()
    }
}

#[test]
fn a_run_ends_when_last_seen_or_at_a_later_save() {
    let run = Run::new(100);
    assert_eq!(run.closed(1000, None), 100);

    let run = Run::new(100);
    run.written("game/save/slot", 300);
    assert_eq!(run.closed(1000, None), 300);

    // Not one of the files the rule selects.
    let run = Run::new(100);
    run.written("game/elsewhere", 300);
    assert_eq!(run.closed(1000, None), 100);
}

#[test]
fn a_record_of_another_session_says_nothing_about_saves() {
    for (own, counted) in [(true, 995), (false, 990)] {
        // Seen 10 s ago, so no restart since can cap what the save says.
        let run = Run::new(990);
        run.written("game/save/slot", 995);
        let session = run.session();
        let recorded = if own { session.id } else { Uuid::new_v4() };
        let key = run_record_key(run.f.game);
        run.f
            .store
            .set_setting(&key, &Run::record(recorded))
            .unwrap();

        let (store, game) = (&run.f.store, run.f.game);
        let mut closing = Closing::default();
        let now = run.at(1000);
        let data = run.f.path("data");
        close_runs(
            store,
            &run.host(),
            &data,
            game,
            vec![session],
            now,
            &mut closing,
        );

        assert!(closing.failed.is_empty(), "{:?}", closing.failed);
        assert_eq!(run.counted(), counted);
    }
}

#[test]
fn a_run_never_ends_after_now_or_after_a_restart() {
    let run = Run::new(500);
    assert_eq!(run.closed(400, None), 400);

    let run = Run::new(100);
    run.written("game/save/slot", 500);
    assert_eq!(run.closed(400, None), 100);

    let run = Run::new(100);
    run.written("game/save/slot", 300);
    run.written("game/save/other", 150);
    assert_eq!(run.closed(1000, Some(200)), 150);

    // A boot before the last sighting is not a restart since.
    let run = Run::new(100);
    run.written("game/save/slot", 300);
    assert_eq!(run.closed(1000, Some(50)), 300);
}
