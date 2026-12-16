use crate::EngineEvent;
use crate::test_support::{Bed, until};
use crate::test_sync::Pair;

#[tokio::test]
async fn a_lone_device_lists_itself_with_a_name() {
    let bed = Bed::new();
    let (engine, report) = bed.open().await;
    let devices = engine.devices().await.unwrap();
    assert_eq!(devices.len(), 1);
    assert!(devices[0].is_this_device);
    assert_eq!(devices[0].device_id, report.device_id);
    assert!(!devices[0].name.is_empty() && !devices[0].os.is_empty());
    engine.shutdown().await;
}

#[tokio::test]
async fn devices_are_named_listed_everywhere_and_forgotten_until_they_write() {
    let pair = Pair::new(true).await;
    let mut on_a = pair.a.subscribe();
    pair.a.set_device_name("  Desk PC ").await.unwrap();
    until(&mut on_a, |e| *e == EngineEvent::DevicesChanged).await;
    pair.settle().await;
    for (engine, own, other) in [
        (&pair.a, &pair.a_id, &pair.b_id),
        (&pair.b, &pair.b_id, &pair.a_id),
    ] {
        let devices = engine.devices().await.unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(
            (&devices[0].device_id, devices[0].is_this_device),
            (own, true)
        );
        assert_eq!(
            (&devices[1].device_id, devices[1].is_this_device),
            (other, false)
        );
        assert!(devices[1].last_seen_at.is_some());
    }
    let seen = pair.b.devices().await.unwrap();
    assert_eq!(seen[1].name, "Desk PC");
    assert_eq!(seen[1].via, vec!["hub".to_owned()]);
    assert!(seen[1].last_sync_at.is_some());

    for bad in ["", "   ", "a\nb"] {
        let refused = pair.a.set_device_name(bad).await.unwrap_err();
        assert_eq!(refused.code, "sync.invalidDeviceName");
    }
    let long = "é".repeat(65);
    assert_eq!(
        pair.a.set_device_name(&long).await.unwrap_err().code,
        "sync.invalidDeviceName"
    );

    let mut on_b = pair.b.subscribe();
    pair.b.forget_device(&pair.a_id).await.unwrap();
    until(&mut on_b, |e| *e == EngineEvent::DevicesChanged).await;
    assert_eq!(pair.b.devices().await.unwrap().len(), 1);
    // Forgetting it again, or a device nobody heard of, changes nothing.
    pair.b.forget_device(&pair.a_id).await.unwrap();
    pair.b.forget_device("nobody").await.unwrap();
    let own = pair.b.forget_device(&pair.b_id).await.unwrap_err();
    assert_eq!(own.code, "sync.thisDevice");

    // A learns it was forgotten and writes its record again, so B shows it once more.
    pair.settle().await;
    pair.a.set_device_name("Desk").await.unwrap();
    pair.settle().await;
    let back = pair.b.devices().await.unwrap();
    assert_eq!(back.len(), 2);
    assert_eq!(back[1].name, "Desk");
    pair.shutdown().await;
}
