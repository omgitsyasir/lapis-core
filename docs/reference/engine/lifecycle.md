# Engine methods: Lifecycle and diagnostics

Opening and shutting down the engine, events and the diagnostics log. Entry format: [README](../README.md#doc-standard).

## Open and shut down

Guide: [engine-api.md](../../engine-api.md#open-and-shut-down). Source: `crates/lapis-engine/src/engine.rs`.

### open

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `config: EngineConfig`
- **Result:** `Result<(Self, StartupReport)>`
- **Errors:** `engine.alreadyRunning`
- **Events:** TODO
- **Example:** `let (engine, report) = LapisEngine::open(EngineConfig::new(data_dir)).await?;`
- **Notes:** Takes the data folder's lock, recovers what an earlier engine left and loads the extensions. With [`EngineConfig.bundled_extensions_dir`](../dtos.md#engineconfigbundled_extensions_dir) set (since 0.1.0-beta.6), it then installs or updates the [bundled extensions](../../extensions.md#bundled-extensions) and reports them in `StartupReport.bundled` ([`BundledReport`](../dtos.md#bundledreport)); a bundled zip never makes opening fail. Opening runs on its own task, so dropping the returned future never cuts a recovery short; the engine it then opens is shut down again.

### subscribe

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `broadcast::Receiver<EngineEvent>`
- **Errors:** -
- **Events:** every event
- **Example:** `let mut events = engine.subscribe();`
- **Notes:** Events from now on. A receiver that falls far behind loses the oldest.

### shutdown

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `()`
- **Errors:** -
- **Events:** `shutDown`
- **Example:** `engine.shutdown().await;`
- **Notes:** Refuses new operations, waits for those in progress, stops transfers and their sidecars, leaves games running and releases the data folder. `EngineEvent::ShutDown` is the last event. Can take as long as a running launch script. Safe to call more than once and from several tasks; it finishes even if the returned future is dropped.

## Host

What the host tells the engine about itself. Source: `crates/lapis-engine/src/host_language.rs`.

### host_language

- **Since:** 0.1.0-beta.8
- **Params:** -
- **Result:** `Option<String>`: the tag last set, exactly as given; `None` until one is set
- **Errors:** -
- **Events:** -
- **Example:** `let tag = engine.host_language().await?; // Some("en-US")`
- **Notes:** Kept in the `host.language` setting ([store.md](../store.md#hostlanguage)), so it survives reopening the data folder. Not exposed over IPC yet.

### set_host_language

- **Since:** 0.1.0-beta.8
- **Params:** `tag: &str`: a BCP 47 language tag such as `en`, `en-US` or `zh-Hant-TW`
- **Result:** `()`
- **Errors:** `engine.invalidLanguageTag` (not of the shape `^[A-Za-z]{2,8}(-[A-Za-z0-9]{1,8})*$`; nothing is stored)
- **Events:** -
- **Example:** `engine.set_host_language("en-US").await?;`
- **Notes:** Only the shape is checked, not whether the subtags are registered. Stored as given (no case folding) under `host.language`, replacing the previous tag. Since 0.1.0-beta.10 a tag equal to the stored one is a no-op (nothing written, nothing sent), and a changed one is sent to every running `Remote` and `Service` process as `hostParamsChanged` with the whole `hostParams` including `language`; no process restarts and no `configure` follows. Processes started later get it in `initialize.hostParams`. There is no event, and no way to unset the tag yet.

## Diagnostics

Guide: [engine-api.md](../../engine-api.md#diagnostics-log). Source: `crates/lapis-engine/src/diagnostics.rs`.

### diagnostics

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `filter: DiagnosticFilter`
- **Result:** `Result<Vec<Diagnostic>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** The log entries `filter` picks, newest first, this engine's and earlier ones'.
