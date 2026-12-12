# lapis-core

Headless Rust engine for Lapis (games, native saves/configs, transfers, overlays, extensions, JSON-RPC).

## Rules
- **Scope:** Only read crates listed in the task. Never scan unrelated crates or `_ref/` unless explicitly asked to translate from `_ref/`.
- **Safety:** Workspace forbids `unwrap()`/`expect()` in library code (allowed in tests). Return typed `thiserror` errors.
- **Size:** Keep files under ~300 lines. One concern per file.
- **Verify:** After any edit, run `just check-crate <crate>` (or `.\scripts\dev.ps1 check <crate>`). Before finishing, run `just verify`.
- **Commits:** No `Co-Authored-By` trailers. Keep `CLAUDE.md` under 60 lines.

## Crate Map (Read ONLY what matches the issue)
| Area | Crate |
| :--- | :--- |
| Game model, states, capabilities, errors, DTOs | `crates/lapis-domain` |
| SQLite `records.db`, migrations, repositories | `crates/lapis-store` |
| `lapis-tree-v1` BLAKE3, DRM/exe scan, `.lapis-vanilla/`, `+x` | `crates/lapis-fs` |
| Native save paths, Wine/Proton prefix, per-client config swap | `crates/lapis-saves` |
| Record-first `TransferManager`, download pipeline, recovery | `crates/lapis-transfers` |
| `GameLauncher`, pre/post/exit scripts, playtime ledger | `crates/lapis-launch` |
| `lapis-extension.json` v1, GitHub Releases, BLAKE3/ed25519 trust | `crates/lapis-extensions` |
| JSON-RPC 2.0 / HTTP+WS server (`lapis-cored`) & Tauri facade | `crates/lapis-rpc` |
| External JSON schemas (`v1`) for launcher, server, addons | `protocol/v1` |