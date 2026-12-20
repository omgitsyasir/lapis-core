# lapis-core

**The headless Rust engine of a game launcher, without the UI.** `lapis-core` keeps the game library, installs and verifies games, launches and supervises processes, snapshots and syncs saves, and hosts integrity-checked sidecar extensions.

> **Branch:** `lapis-core-gpui` · **Version:** `0.1.0-gpui.1`
>
> This branch is the **P2P-free Local + Server/Cloud engine** powering [`lapis-launcher-gpui`](https://github.com/omgitsyasir/lapis-launcher) (`0.1.0-gpui.1`). CI targets Windows and Linux on Rust `1.90+`.

## GPUI Branch Scope (`0.1.0-gpui.1`)

- **Local + Server/Cloud Only (No P2P):** Peer-to-peer capability flags and methods—specifically `set_p2p_available` on `LapisEngine` and `can_share_p2p` on `GameCapabilities`—have been removed.
- **Backward-Compatible SQLite Deserialization:** Existing `records.db` databases remain readable; legacy P2P columns/fields are tolerated during SQLite deserialization so existing libraries open cleanly without manual migration.
- **Strict Safety Lints:** `#![forbid(unsafe_code)]` workspace-wide, with `unwrap_used` and `expect_used` denied outside tests.

## What It Does

- **Library:** One canonical record per game with computed `GameCapabilities` (play, install, uninstall, overlay, tree-hash verification, save sync, server tools).
- **Transfers:** Pause, resume, cancel, and crash-recover installs; files are staged and verified before replacing anything.
- **Launching:** Pre/post hooks, Wine/Proton support, filesystem overlays, emulator templates, playtime tracking, force stop, and re-attachment to running games across engine restarts.
- **Saves & Sync:** Versioned local save snapshots with restore, per-device/per-client config profiles, and server/cloud sync via `Remote` extensions.
- **Extensions:** Integrity-checked sidecar programs (BLAKE3 manifest verification) communicating via JSON-RPC over stdio.

## Crate Map

Embed `lapis-engine`; the remaining crates are its internal building blocks:

| Crate | Responsibility |
| :--- | :--- |
| [`lapis-engine`](crates/lapis-engine) | Public facade: `LapisEngine`, DTOs, errors, and typed `EngineEvent` stream |
| [`lapis-domain`](crates/lapis-domain) | Pure domain data model, capabilities, and schemas (zero I/O) |
| [`lapis-store`](crates/lapis-store) | SQLite `records.db`, migrations, backward-compatible deserialization, and data-folder lock |
| [`lapis-fs`](crates/lapis-fs) | Tree hashing, protection checks, and file overlays |
| [`lapis-saves`](crates/lapis-saves) | Save paths, snapshots, and config profiles |
| [`lapis-transfers`](crates/lapis-transfers) | Transfer queue and acquisition provider trait |
| [`lapis-launch`](crates/lapis-launch) | Launching, process supervision, and crash recovery |
| [`lapis-proc`](crates/lapis-proc) | Suspend/resume process control and user-scoped local pipe |
| [`lapis-rpc`](crates/lapis-rpc) | Local IPC server for running games (JSON-RPC 2.0) |
| [`lapis-ipc-types`](crates/lapis-ipc-types) | Shared local IPC wire types for running games and companions |
| [`lapis-extensions`](crates/lapis-extensions) | Extension packages, BLAKE3 integrity checks, and sidecar host |
| [`lapis-extpack`](crates/lapis-extpack) | Publisher CLI tool: pack and verify extension archives |

## Quick Start

The crates are not published on crates.io. Depend on the `lapis-core-gpui` branch (or a pinned release tag):

```toml
[dependencies]
lapis-engine = { git = "https://github.com/omgitsyasir/lapis-core", branch = "lapis-core-gpui" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

```rust
use lapis_engine::{EngineConfig, EngineEvent, LapisEngine, LaunchRequestDto};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Everything the engine keeps lives here, one engine lock per folder.
    let data_dir = std::env::current_dir()?.join("lapis-data");
    let (engine, _recovered) = LapisEngine::open(EngineConfig::new(data_dir)).await?;
    let mut events = engine.subscribe();

    let games = engine.games().await?;
    println!("{} game(s)", games.len());

    if let Some(game) = games.iter().find(|g| g.capabilities.can_play) {
        let request = LaunchRequestDto {
            game_id: game.id,
            ..Default::default()
        };
        match engine.launch(request).await {
            Ok(_) => {
                while let Ok(event) = events.recv().await {
                    if matches!(event, EngineEvent::GameExited { .. }) {
                        break;
                    }
                }
            }
            Err(error) => eprintln!("{}: {error}", error.code),
        }
    }

    engine.shutdown().await;
    Ok(())
}
```

A new library starts empty. Games arrive through transfers or local folder probing, and the engine ships no built-in provider—pass your own or install an extension. See [Installing a game](docs/engine-api.md#installing-a-game).

## Build and Test

Requires Rust **1.90+** (Edition 2024). The `just` recipes use [`just`](https://github.com/casey/just) and PowerShell 7 (`pwsh`) on both Windows and Linux:

```sh
just verify                  # fmt check, clippy -D warnings, all workspace tests, docs-check
just check-crate lapis-engine
just deny                    # cargo-deny license compliance check
```

Without `just`:

```sh
cargo test --workspace
```

## Documentation

- [Embedding guide](docs/engine-api.md) — API calls, events, errors, and known limitations
- [Architecture](docs/architecture.md) — Crates, data folder layout, processes, and recovery
- [Writing extensions](docs/extensions.md) — Manifest v2, integrity, packaging, and the sidecar protocol
- [Roadmap](docs/roadmap.md) — Shipped milestones and scope
- [`protocol/v1`](protocol/v1) — Exact wire, package, and hashing specifications

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
