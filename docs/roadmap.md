# Roadmap

## Shipped in `0.1.0-beta.1`

- `LapisEngine`: one facade with serde DTOs, stable error codes, a typed event bus and
  graceful shutdown.
- A game library in SQLite, with computed capabilities and a single-engine data lock.
- Transfers with pause, resume, cancel, verification, atomic swap and crash recovery.
- Launching with hooks, Wine/Proton, emulator templates, playtime, force stop, and pick-up of
  games still running after a restart.
- Save snapshots, history and restore; per-device and per-client config profiles.
- Extensions: signed packages, publisher trust and approval, and sidecar acquisition
  providers over JSON-RPC.
- Overlay layering and protection checks as library code (`lapis-fs`, `lapis-extensions`).
- CI on Windows and Linux, on a current toolchain and Rust 1.90.

## Not in `beta.1`

No built-in acquisition providers, no calls to add or edit a game by hand, no network server,
no packaging tool for extensions, and macOS is untested.

## Planned for `0.1.0-beta.2`

**The `beta.2` scope is not finalized.** These are candidates, not promises, in no order:

- Suspend and resume for single-player games
- Counting playtime for games that exit while the engine is closed
- Engine-managed overlay apply and remove
- Uninstalling games, with a choice about saves, configs and shader caches
- `lapis-rpc`: local IPC that is not tied to any storefront
- `lapis-cored`: a background daemon
- Installing extensions from GitHub
- and more...
