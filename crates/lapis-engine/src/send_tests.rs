//! The engine and its futures can cross threads.

use uuid::Uuid;

use crate::test_support::request;
use crate::{LapisEngine, LocalGameDto, TransferRequestDto};

fn send_sync<T: Send + Sync + Clone>() {}

fn send<T: Send>(_: T) {}

/// Never run: it only has to compile.
#[allow(dead_code)]
fn futures_are_send(engine: &LapisEngine, transfer: TransferRequestDto, local: LocalGameDto) {
    let id = Uuid::nil();
    send(LapisEngine::open(crate::EngineConfig::new("x")));
    send(engine.shutdown());
    send(engine.games());
    send(engine.game(id));
    send(engine.emulator_template("x"));
    send(engine.set_emulator_template("x", Default::default()));
    send(engine.enqueue(transfer));
    send(engine.add_local_game(local));
    send(engine.fill_metadata(id, Default::default()));
    send(engine.set_metadata(id, Default::default()));
    send(engine.set_actions(id, Vec::new()));
    send(engine.set_save_paths(id, Vec::new()));
    send(engine.set_artwork(id, Default::default()));
    send(engine.set_dlc(id, Vec::new()));
    send(engine.set_achievements(id, Vec::new()));
    send(engine.achievements(id));
    send(engine.unlock_achievement(id, Default::default()));
    send(engine.set_version(id, None));
    send(engine.set_available_version(id, None));
    send(engine.set_config_profiles(id, Vec::new()));
    send(engine.set_connectivity(Default::default()));
    send(engine.pause(id));
    send(engine.resume(id));
    send(engine.cancel(id));
    send(engine.discard(id));
    send(engine.job(id));
    send(engine.jobs(1));
    send(engine.launch(request(id)));
    send(engine.stop(id));
    send(engine.suspend_game(id));
    send(engine.resume_game(id));
    send(engine.snapshot_saves(request(id)));
    send(engine.restore_saves(request(id), "x"));
    send(engine.save_history(id, 1));
    send(engine.reload());
    send(engine.extensions());
    send(engine.registry());
    send(engine.set_enabled("a", true));
    send(engine.install_extension("o/r", Default::default()));
    send(engine.check_extension_updates(Default::default()));
    send(engine.update_extension("a", Default::default()));
}

#[test]
fn the_engine_can_be_shared_between_threads() {
    send_sync::<LapisEngine>();
}
