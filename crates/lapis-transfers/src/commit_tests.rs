use std::fs;

use lapis_domain::{GameState, TransferState};

use crate::test_support::{Harness, Plan, read, write_files};

#[tokio::test]
async fn an_update_keeps_player_files() {
    let old = Plan::deliver(&[
        ("game.exe", "v1"),
        ("data.pak", "v1"),
        ("saves/slot.sav", "empty"),
        ("settings.ini", "default"),
        ("removed.dll", "v1"),
    ])
    .saves_in("{InstallDir}/Saves");
    let new = Plan::deliver(&[
        ("game.exe", "v2"),
        ("data.pak", "v2"),
        ("saves/slot.sav", "empty v2"),
        ("settings.ini", "default v2"),
    ]);
    let h = Harness::new(vec![old, new]).await;
    h.install(70).await;
    let game = h.destination(70);
    write_files(
        &game,
        &[
            ("mods/extra.txt", "added"),
            ("saves/slot.sav", "my save"),
            ("settings.ini", "mine"),
        ],
    );

    let update = h.install(70).await;

    assert_eq!(update.state, TransferState::Completed);
    assert_eq!(h.state(70), GameState::Installed);
    assert_eq!(read(game.join("game.exe")), "v2");
    assert_eq!(read(game.join("data.pak")), "v2");
    assert_eq!(read(game.join("mods/extra.txt")), "added");
    assert_eq!(read(game.join("saves/slot.sav")), "my save");
    assert_eq!(read(game.join("settings.ini")), "default v2");
    let aside = game.join(format!(".lapis-vanilla/replaced/{}", update.id));
    assert_eq!(read(aside.join("settings.ini")), "mine");
    assert!(!game.join("removed.dll").exists());
    let staging = h.staging(70, &update);
    assert_eq!(fs::read_dir(staging.parent().unwrap()).unwrap().count(), 0);
}
