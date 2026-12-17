use uuid::Uuid;

use super::*;

#[test]
fn absorb_merges_every_field() {
    let game = Uuid::from_u128(1);
    let more = MergeReport {
        applied: 2,
        deferred: 3,
        invalid: vec![InvalidOp {
            op_id: "o".into(),
            reason: "r".into(),
        }],
        dropped: vec![DroppedValue {
            game_id: game,
            field: "/f".into(),
            reason: "r".into(),
        }],
        changed_games: [game].into(),
        removed_games: [game].into(),
        waiting_games: [game].into(),
        kept_deletes: vec![game],
        aliased: vec![(game, None)],
        conflicts_detected: vec!["c".into()],
        conflicts_cleared: vec!["d".into()],
        fast_forwards: vec![FastForward {
            game_id: game,
            node: "n".into(),
            own_head: None,
        }],
        profiles_changed: [game].into(),
        media_changed: [game].into(),
        devices_changed: true,
        identity_changed: true,
        join_mailbox_changed: true,
        friends_changed: [lapis_domain::UserId::from_public_key(&[1; 32])].into(),
        friend_signed_changed: true,
        game_settings_changed: [(game, "ext".to_owned())].into(),
        extension_configs_changed: ["ext".to_owned()].into(),
        host_settings_changed: ["desktop".to_owned()].into(),
    };
    let mut report = MergeReport {
        applied: 1,
        ..Default::default()
    };
    report.absorb(more.clone());
    let mut expected = more;
    expected.applied = 3;
    assert_eq!(report, expected);

    report.absorb(MergeReport::default());
    assert_eq!(report, expected);
}
