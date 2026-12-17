//! The one test that runs the contract's real key derivation: 64 MiB, 3 passes, 1 lane.

use lapis_domain::{KdfParams, KitHeader};

use super::test_support::{Dev, PASSPHRASE};
use crate::test_support::Bed;
use crate::{EngineConfig, IdentityState, LapisEngine};

#[tokio::test]
async fn real_parameters_round_trip() {
    // What an engine opened with no choice of its own uses.
    assert_eq!(EngineConfig::new("x").kit_kdf, KdfParams::CONTRACT);

    let bed = Bed::new();
    let mut config = bed.config();
    config.kit_kdf = KdfParams::CONTRACT;
    let (engine, _) = LapisEngine::open(config).await.unwrap();
    engine.create_identity().await.unwrap();
    let kit = engine.export_recovery_kit(PASSPHRASE.into()).await.unwrap();

    // The header records what was used.
    let header = KitHeader::parse(&kit.bytes).unwrap();
    let real = KdfParams {
        m_kib: 65_536,
        t: 3,
        p: 1,
    };
    assert_eq!(header.params, real);

    // A device with the cheap test cost restores it, reading the cost from the kit.
    let other = Dev::new().await;
    let state = other
        .engine
        .restore_identity(kit.text, PASSPHRASE.into())
        .await
        .unwrap();
    assert!(matches!(state, IdentityState::Ready { .. }));
}
