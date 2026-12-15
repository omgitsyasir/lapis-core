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
