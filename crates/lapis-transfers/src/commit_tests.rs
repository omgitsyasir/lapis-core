use std::fs;

use lapis_domain::{GameState, StoreIdentity, TransferState, store_identity_key};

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

#[tokio::test]
async fn an_update_keeps_saves_in_the_players_own_folder_in_place() {
    let build = |files| Plan::deliver(files).saves_in("{InstallDir}/saves/{StoreUserId}");
    for known in [true, false] {
        let h = Harness::new(vec![
            build(&[("game.exe", "v1"), ("saves/76561198000000000/slot", "v1")]),
            build(&[("game.exe", "v2"), ("saves/76561198000000000/slot", "v2")]),
        ])
        .await;
        if known {
            let identity = StoreIdentity {
                platform: "steam".to_owned(),
                user_id: "76561198000000000".to_owned(),
                ..Default::default()
            };
            let key = store_identity_key("steam");
            h.store.set_setting(&key, &identity).unwrap();
        }
        h.install(70).await;
        let game = h.destination(70);
        write_files(&game, &[("saves/76561198000000000/slot", "mine")]);

        let update = h.install(70).await;

        let aside = game.join(format!(".lapis-vanilla/replaced/{}", update.id));
        let slot = "saves/76561198000000000/slot";
        if known {
            assert_eq!(read(game.join(slot)), "mine");
            assert!(!aside.exists());
        } else {
            assert_eq!(read(game.join(slot)), "v2");
            assert_eq!(read(aside.join(slot)), "mine");
        }
    }
}
