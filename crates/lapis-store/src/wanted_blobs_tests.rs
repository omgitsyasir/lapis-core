use lapis_domain::{GameState, Hlc, OpChange};
use serde_json::json;
use uuid::Uuid;

use crate::Store;
use crate::test_support::{game, head_op, hex, node_op, record_ops, remote_op};

#[test]
fn heads_of_installed_games_and_their_profiles_but_not_catalog_games() {
    let store = Store::open_in_memory_as(Some("pc")).unwrap();
    let mut installed = game(1);
    installed.state = GameState::Installed;
    installed.install_dir = Some("g".into());
    let here = store.upsert_game(&installed).unwrap();
    let away = Uuid::new_v4();
    store.receive_batch(&record_ops(away)).unwrap();

    let (a_node, a_op) = node_op("a", 10, here, '1', &[]);
    let (b_node, b_op) = node_op("b", 10, here, '2', &[]);
    let (c_node, c_op) = node_op("a", 11, away, '3', &[]);
    store
        .receive_batch(&[
            a_op,
            b_op,
            c_op,
            head_op("a", 12, here, &a_node),
            head_op("b", 12, here, &b_node),
            head_op("a", 12, away, &c_node),
        ])
        .unwrap();
    let profile = |game: Uuid, blob: char| {
        remote_op(
            "a",
            Hlc::new(20 + u64::from(blob as u8), 0),
            "configProfile",
            &Uuid::new_v4().to_string(),
            "",
            OpChange::Set(json!({"gameId": game.to_string(), "id": "p", "name": "n",
                "target": null, "files": [{"livePath": "x", "blob": hex(blob), "sizeBytes": 1}]})),
        )
    };
    store
        .receive_batch(&[profile(here, '7'), profile(away, '8')])
        .unwrap();

    let wanted = store.wanted_blobs().unwrap();

    assert_eq!(
        wanted.manifests.iter().cloned().collect::<Vec<_>>(),
        [hex('1'), hex('2')]
    );
    assert!(!wanted.manifests.contains(&hex('3')));
    assert!(wanted.blobs.contains(&hex('7')));
    assert!(!wanted.blobs.contains(&hex('8')));
}
