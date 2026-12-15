# Developing against a local lapis-core

lapis-core is the producer. Downstream repositories depend on its crates through git, pinned to
a release tag (currently `v0.1.0-beta.5`), for example:

```toml
[dependencies]
lapis-engine = { git = "https://github.com/omgitsyasir/lapis-core", tag = "v0.1.0-beta.5" }
```

To build a downstream repository against a lapis-core checkout next to it (`../lapis-core`)
without touching its `Cargo.toml`, add a **gitignored** `.cargo/config.toml` to the downstream
repository:

```toml
# .cargo/config.toml (downstream, never committed)
[patch."https://github.com/omgitsyasir/lapis-core"]
lapis-domain = { path = "../lapis-core/crates/lapis-domain" }
lapis-proc = { path = "../lapis-core/crates/lapis-proc" }
lapis-store = { path = "../lapis-core/crates/lapis-store" }
lapis-fs = { path = "../lapis-core/crates/lapis-fs" }
lapis-saves = { path = "../lapis-core/crates/lapis-saves" }
lapis-transfers = { path = "../lapis-core/crates/lapis-transfers" }
lapis-launch = { path = "../lapis-core/crates/lapis-launch" }
lapis-extensions = { path = "../lapis-core/crates/lapis-extensions" }
lapis-extpack = { path = "../lapis-core/crates/lapis-extpack" }
lapis-engine = { path = "../lapis-core/crates/lapis-engine" }
lapis-rpc = { path = "../lapis-core/crates/lapis-rpc" }
```

- List every lapis-core crate. Cargo patches the whole dependency graph, so a crate you use
  indirectly is patched too; a line for a crate the repository never uses only produces a
  harmless `warning: Patch ... was not used in the crate graph`.
- Add `.cargo/config.toml` to the downstream `.gitignore`. Committed, it would make CI and
  everyone else look for `../lapis-core`.
- CI always builds against the pinned tag. A downstream change that needs unreleased core work
  waits for that core release.
- When lapis-core releases, downstream only bumps the `tag` (every lapis-core dependency to the
  same tag) and runs `cargo update`. Delete or keep the local `.cargo/config.toml` as you like;
  it is never part of the change.
- Run `cargo tree -i lapis-engine` downstream to see which source is in use: a path means the
  patch is active.

lapis-core itself has no `.cargo/config.toml`.
