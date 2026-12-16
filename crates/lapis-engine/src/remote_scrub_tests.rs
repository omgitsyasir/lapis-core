use super::*;

fn with(values: &[&str]) -> Scrubber {
    let mut scrubber = Scrubber::default();
    scrubber.add(values.iter().map(|v| (*v).to_owned()));
    scrubber
}

#[test]
fn every_value_is_hidden_and_the_longest_goes_first() {
    let scrubber = with(&["abc", "abcdef", ""]);
    assert_eq!(scrubber.text("x abcdef y abc", 100), "x *** y ***");
}

#[test]
fn the_text_is_cut_on_a_character_boundary_after_hiding() {
    let scrubber = with(&["secret"]);
    assert_eq!(scrubber.text("secret secret", 4), "*** ");
    assert_eq!(scrubber.text("aéb", 2), "a");
}

#[test]
fn nested_host_values_are_found() {
    let mut found = Vec::new();
    strings(
        &serde_json::json!({"a": {"b": ["one", 2, {"c": "two"}]}}),
        &mut found,
    );
    assert_eq!(found, ["one", "two"]);
}

/// The extension's own secret, saved after the scrubber's values were cached, is hidden in a
/// status message (stored on the instance and in the sync event alike).
#[tokio::test]
async fn an_extension_secret_echoed_in_a_status_message_is_hidden() {
    use crate::events::EngineEvent;
    use crate::test_remote::{EXT, Rig, SECRET};
    use serde_json::json;
    const OWN: &str = "sentinel-extension-secret";
    let rig = Rig::with(|manifest| {
        manifest["configSchema"] = json!({"type": "object", "properties": {
            "apiKey": {"type": "string", "format": "secret"}
        }});
    })
    .await;
    let id = rig.add("a").await.remote_id;
    // Fill the cache first, so the saved secret must reach it through the invalidation.
    let _ = Scrubber::for_extension(&rig.engine.shared(), EXT).await;
    let mut events = rig.engine.subscribe();
    rig.engine
        .set_extension_config(EXT, json!({"apiKey": OWN}))
        .await
        .unwrap();
    let status = json!({"remoteId": id, "state": "error", "code": "remote.failed",
        "message": format!("bad key {OWN} / {SECRET}")});
    let line = json!({"jsonrpc": "2.0", "method": "statusChanged", "params": status});
    // The process starts over after the config change: tell it until the new one has heard.
    let mut message = String::new();
    for _ in 0..500 {
        rig.sidecar.say(&line.to_string());
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        let dto = rig.engine.remotes().await.unwrap().remove(0);
        message = dto.status.message.unwrap_or_default();
        if message.starts_with("bad key") {
            break;
        }
    }
    assert_eq!(message, "bad key *** / ***");
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push(event);
    }
    assert!(
        seen.iter()
            .any(|e| matches!(e, EngineEvent::SyncStateChanged { .. }))
    );
    assert!(!format!("{seen:?}").contains(OWN), "{seen:?}");
}
