# lapis-ipc-types

The wire types of the Lapis local IPC: JSON-RPC 2.0, one object per line, between a running game
(or its companion, such as a HUD) and the engine that started it. The protocol is described in
[`protocol/v1/lapis-ipc.md`](../../protocol/v1/lapis-ipc.md).

- Requests, results, notifications and the JSON-RPC envelope as serde types, for every method.
- The stable `ipc.*` codes (`data.code` of a `-32000` error, and the engine's IPC diagnostics).
- The bounds of every message and their stateless checks (`Validate`), the same ones the engine
  runs: a client may check before sending.
- `PROTOCOL_VERSION` (`1`; IPC 1.1 only added to it).

It depends on `serde` and `serde_json` only, and builds with Rust 1.90 (the MSRV).

## Depending on it

By git tag, from the release that has what you need (IPC 1.1 is in `v0.1.0-beta.7`):

```toml
[dependencies]
lapis-ipc-types = { git = "https://github.com/omgitsyasir/lapis-core", tag = "v0.1.0-beta.7" }
```

## Conformance fixtures

Recorded exchanges for every method are in `protocol/v1/fixtures/` (see its
[README](../../protocol/v1/fixtures/README.md)), relative to the repository root of the same tag.
Cargo checks the tag out under `$CARGO_HOME/git/checkouts/lapis-core-*/<rev>/`, so the IPC
fixtures are at `$CARGO_HOME/git/checkouts/lapis-core-*/<rev>/protocol/v1/fixtures/ipc/`. To pin
them in your own repository, vendor the folder through a git submodule or a sparse checkout of the
same tag.

A minimal conformance test, reading every message of every IPC fixture into its type:

```rust,ignore
use lapis_ipc_types::{Method, Request, Response, Validate, UserIdentityParams};
use serde_json::Value;

#[test]
fn fixtures_read() {
    let dir = std::path::Path::new("vendor/lapis-core/protocol/v1/fixtures/ipc");
    for file in std::fs::read_dir(dir).unwrap() {
        let fixture: Value =
            serde_json::from_str(&std::fs::read_to_string(file.unwrap().path()).unwrap()).unwrap();
        for step in fixture["exchange"].as_array().unwrap() {
            if let Some(sent) = step.get("send").filter(|s| s.get("method").is_some()) {
                let request: Request<Value> = serde_json::from_value(sent.clone()).unwrap();
                if Method::from_name(&request.method) == Some(Method::UserIdentity) {
                    let params = request.params.unwrap_or_default();
                    let mut params: UserIdentityParams = match serde_json::from_value(params) {
                        Ok(params) => params,
                        Err(_) => continue, // a fixture of an invalid request
                    };
                    let _checked = params.validate();
                }
            }
            if let Some(expected) = step.get("expect").filter(|e| e.get("id").is_some()) {
                let _: Response<Value> = serde_json::from_value(expected.clone()).unwrap();
            }
        }
    }
}
```

Core's own version of this test, which types every message and writes it back unchanged, is
`src/fixture_tests.rs`.
