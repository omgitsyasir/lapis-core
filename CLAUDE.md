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
| Suspend/resume one process, user-only pipe (the only `unsafe` code) | `crates/lapis-proc` |
| `lapis-extension.json` v1, GitHub Releases, BLAKE3/ed25519 trust | `crates/lapis-extensions` |
| `lapis-extension.json` publisher tool: keygen, pack, verify, fingerprint | `crates/lapis-extpack` |
| `LapisEngine` facade: open/shutdown, async API, DTOs, events | `crates/lapis-engine` |
| Local IPC for running games: JSON-RPC 2.0 over named pipe / Unix socket | `crates/lapis-rpc` |
| External JSON schemas (`v1`) for launcher, server, addons | `protocol/v1` |

## Workflow (`.lapis/`)
- **Git:** Never run `git commit` or `git push` directly unless asked; `just ship` handles it.
- **Fast Track** (small change, `plan.json` `id` empty): edit, fill `.lapis/change.json`, `just ship`.
- **Full Track:** Planner -> Worker -> Auditor, each in a fresh session, then `just ship`.
- **Planner:** Write `.lapis/plan.json` (shape in `.lapis/templates/`) with a unique `id`, narrow `crates`/`files`, testable `acceptance`. No code edits. Then `just prompt-worker`.
- **Worker:** Read `CLAUDE.md` + `.lapis/plan.json`; touch only listed crates/files; pass `check_cmd` and `just verify`; fill `.lapis/change.json`; stop. Then `just prompt-audit`.
- **Auditor:** Check the diff against `acceptance`, safety rules, edge cases, crate boundaries; write `.lapis/audit.json` (`pass`/`fail` + notes); no code edits; stop.
- **Release:** `just release <beta|stable> <version>` from a clean `dev`.

## Terminology
- **Filesystem overlay (`lapis-fs`)**: generic `.lapis-vanilla/` layering mechanism (used by emulators, patches, mods).
- **Storefront emulators (`lapis-emu-*`)**: emulator extensions (`lapis-emu-steam`, `lapis-emu-epic`, etc.) applied via a filesystem overlay.
- **In-game HUD (`lapis-hud`)**: rendered in-game overlay UI talking over Lapis IPC.

## Session Handoff (1-Click)
- Keep handoff prompts short (<= 6 lines): state the next role, plan id, and which `.lapis/*.json` file to read. Never paste code or diffs into the prompt.
- **Planner** -> after writing `.lapis/plan.json`, start a new **Worker** session (Sonnet medium).
- **Worker** -> after `check_cmd`, `just verify`, and `.lapis/change.json` are done, start a new **Auditor** session (Sonnet high).
- **Auditor** -> on `fail`, start a new **Worker** fix session (Sonnet medium) scoped to `.lapis/audit.json` (after 2 failed loops, pause and ask the user whether to escalate the model). On `pass`, stop and hand off to `just ship-push`.
