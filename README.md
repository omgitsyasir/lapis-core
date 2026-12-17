# lapis-core

**The engine of a game launcher, without the launcher.** `lapis-core` is a headless,
UI-agnostic Rust engine that keeps a game library, installs games, launches them and watches
their processes, snapshots their saves, and runs sidecar extensions. You bring the interface:
a desktop app, a CLI or a daemon.

> **Status:** `0.1.0-beta.11`. Expect the API to change. CI covers Windows and Linux; macOS is
> not tested. Friends and one store id per user come in `0.1.0-beta.12`.

## What it does

- **Library:** one record per game, with what can be done with it right now.
- **Transfers:** pause, resume and recover installs. Files are staged and checked before they
  replace anything.
- **Launching:** hooks, Wine/Proton, emulator templates, playtime, stop. Running games survive
  an engine restart.
- **Saves:** snapshots with history and restore, plus per-device or per-client config profiles.
- **Extensions:** integrity-checked programs the player enables, talking JSON-RPC over stdio.

## Crates

Embed `lapis-engine`; the others are its parts.

| Crate | What it holds |
| :--- | :--- |
| [`lapis-engine`](crates/lapis-engine) | The facade: `LapisEngine`, DTOs, errors, events |
| [`lapis-domain`](crates/lapis-domain) | Pure data model, no IO |
| [`lapis-store`](crates/lapis-store) | SQLite `records.db` and the data-folder lock |
| [`lapis-fs`](crates/lapis-fs) | Tree hashing, protection checks, file overlays |
| [`lapis-saves`](crates/lapis-saves) | Save paths, snapshots, config profiles |
| [`lapis-transfers`](crates/lapis-transfers) | The transfer queue and provider trait |
| [`lapis-launch`](crates/lapis-launch) | Launching, supervision, recovery |
| [`lapis-proc`](crates/lapis-proc) | Suspend and resume one process; the user-only pipe |
| [`lapis-rpc`](crates/lapis-rpc) | Local IPC for running games (JSON-RPC 2.0) |
| [`lapis-extensions`](crates/lapis-extensions) | Packages, integrity and the sidecar host |
| [`lapis-extpack`](crates/lapis-extpack) | Publisher tool: pack, verify |

## Quick start

The crates are not on crates.io. Depend on a release tag:

```toml
[dependencies]
lapis-engine = { git = "https://github.com/omgitsyasir/lapis-core", tag = "v0.1.0-beta.11" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

```rust
use lapis_engine::{EngineConfig, EngineEvent, LapisEngine, LaunchRequestDto};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Everything the engine keeps lives here, one engine per folder.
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

A new library is empty. Games arrive through transfers, and the engine ships no built-in
provider: pass your own or install an extension. See
[Installing a game](docs/engine-api.md#installing-a-game).

## Build and test

Rust **1.90** or newer. The `just` recipes need [just](https://github.com/casey/just) and
PowerShell 7 (`pwsh`), on Linux too.

```sh
just verify                  # fmt check, clippy -D warnings, all tests
just check-crate lapis-engine
```

Without `just`:

```sh
cargo test --workspace
```

## Documentation

- [Embedding guide](docs/engine-api.md): calls, events, errors and known limitations
- [Architecture](docs/architecture.md): crates, data folder, processes and recovery
- [Writing extensions](docs/extensions.md): manifest, integrity, packaging and the sidecar protocol
- [Roadmap](docs/roadmap.md): what each beta shipped and what is not built
- [`protocol/v1`](protocol/v1): the exact wire, package and hashing rules

## License

Licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in this work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
