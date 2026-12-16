use lapis_domain::{Hlc, OpChange, OpKind, SyncOp};
use serde_json::json;
use uuid::Uuid;

use super::op_game_id;

const GAME: &str = "8a1c3f4e-0000-4000-8000-000000000001";

fn op(kind: OpKind, entity: &str) -> SyncOp {
    SyncOp::local(
        "dev",
        Hlc::new(1, 0),
        kind,
        entity,
        "/k",
        OpChange::Set(json!(1)),
    )
}

#[test]
fn op_game_id_settings_kinds() {
    let entity = format!("{GAME}/example-presence");
    assert_eq!(
        op_game_id(&op(OpKind::GameExtensionSettings, &entity)),
        Uuid::parse_str(GAME).ok()
    );
    assert_eq!(
        op_game_id(&op(OpKind::ExtensionConfig, "example-presence")),
        None
    );
    assert_eq!(op_game_id(&op(OpKind::HostSettings, "desktop")), None);
}
