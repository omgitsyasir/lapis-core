# Embedding `lapis-engine`

For Tauri apps, CLIs and daemons. `LapisEngine` is `Clone + Send + Sync`, needs a tokio
runtime, and has no Tauri dependency. `cargo doc -p lapis-engine --open` has every type.

## Open and shut down

```rust
let config = EngineConfig::new(data_dir);        // then change any field
let (engine, report) = LapisEngine::open(config).await?;
let events = engine.subscribe();                 // subscribe right away
// ...
engine.shutdown().await;
```

`open` locks the data folder, recovers what an earlier engine left behind and loads the
extensions. A second engine on the same folder fails with `engine.alreadyRunning`.
`StartupReport` carries `device_id`, the `transfers` and `launches` recovery results and
`extension_errors`. Interrupted transfers are listed, not resumed: call `resume` yourself.

| `EngineConfig` field | Default |
| :--- | :--- |
| `data_dir` | the argument of `new` |
| `extension_roots` | empty, meaning `<data_dir>/extensions` |
| `device_id` | `None`: generated once and stored |
| `host` | `None`: read from the process environment |
| `transfer` | 2 concurrent, 10 s cancel grace, keeps 50 completed jobs |
| `hook_timeout` | 60 s |
| `orphan_poll` | 2 s |
| `sidecar` | 5 min idle timeout, 10 s cancel grace |
| `providers` | none |
| `process_runner`, `sidecar_runner` | `TokioRunner`, `OsRunner` (replaceable in tests) |

`shutdown` refuses new calls (`engine.shuttingDown`), waits for those in progress, stops
transfers and their sidecars, **leaves games running**, and releases the folder.

## Calls

All are `async` and return `Result<_, EngineError>`, except `subscribe` and `shutdown`. Each
runs on its own task, so dropping the future does not leave the work half done.

| Method | Returns |
| :--- | :--- |
| `games()`, `game(id)` | `Vec<GameEntity>`, `Option<GameEntity>` |
| `set_config_profiles(game_id, profiles)` | `()` |
| `emulator_template(system)`, `set_emulator_template(system, template)` | `Option<EmulatorTemplate>`, `()` |
| `set_connectivity(state)` | `()` |
| `enqueue(TransferRequestDto)` | `EnqueueResult { job, already_active }` |
| `pause(id)`, `resume(id)`, `cancel(id)` | `TransferJob` |
| `discard(id)` | `()` |
| `job(id)`, `jobs(limit)` | `Option<TransferJob>`, `Vec<TransferJob>` |
| `launch(LaunchRequestDto)` | `LaunchResult { session_id, pid, notices }` |
| `stop(game_id)` | `()` |
| `snapshot_saves(request)` | `SnapshotResult { fingerprint, change, skipped_links, conflict_copy }` |
| `restore_saves(request, save_id)` | `RestoreResult { diverged, preserved }` |
| `save_history(game_id, limit)` | `Vec<SaveLineageEntry>` |
| `reload()` | `()` |
| `extensions()`, `registry()` | `ExtensionsOverview`, `RegistryDto` |
| `approve(id, version)`, `set_enabled(id, enabled)` | `()` |
| `revoke_approval(id, version)` | `bool` |
| `trust_publisher(key, name)`, `untrust_publisher(key)` | `()`, `bool` |

The extension calls are described in [extensions.md](extensions.md).

## Installing a game

Game records are created by transfers. Something must fetch the files: an extension, or an
`AcquisitionProvider` you pass in `EngineConfig::providers`. A built-in keeps its key over an
extension. This one copies the top-level files of a folder:

```rust
/// Copies the files of one folder. Serves the driver key `local`.
#[derive(Debug)]
struct LocalFolder {
    source: PathBuf,
}

impl AcquisitionProvider for LocalFolder {
    fn key(&self) -> &str {
        "local"
    }

    fn acquire(&self, context: AcquisitionContext) -> ProviderFuture<'_> {
        let source = self.source.clone();
        Box::pin(async move {
            let (staging, cancel) = (context.staging_dir, context.cancel);
            let copy = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
                for entry in std::fs::read_dir(source)? {
                    let entry = entry?;
                    if cancel.is_cancelled() {
                        break;
                    }
                    if entry.file_type()?.is_file() {
                        std::fs::copy(entry.path(), staging.join(entry.file_name()))?;
                    }
                }
                Ok(())
            });
            let failed = |message: String| ProviderError {
                code: "local.copy".to_owned(),
                message,
                retryable: true,
                action: None,
            };
            copy.await
                .map_err(|e| failed(e.to_string()))?
                .map_err(|e| failed(e.to_string()))?;
            Ok(Delivery {
                expected_tree_hash: None,
                content: DeliveredContent {
                    actions: vec![LaunchAction::primary("Play", "game.exe")],
                    ..Default::default()
                },
            })
        })
    }
}
```

A provider writes only into `staging_dir`, never blocks the async thread, and must be safe to
drop: a later attempt continues in the same folder. `context.progress` reports bytes and log
lines. **A delivery with no `actions` or `roms` leaves a new game `Staged`, not `Installed`.**

Then queue it and follow the job:

```rust
let mut events = engine.subscribe();
let queued = engine
    .enqueue(TransferRequestDto {
        canonical_id: CanonicalId::steam(app_id),
        title: "Example Game".to_owned(),
        source: GameSource::new(GameSourceKind::Depot, driver_key, app_id.to_string()),
        driver_key: driver_key.to_owned(),
        kind: TransferKind::Depot,
        destination,                    // absolute; empty or this game's own install
        expected_tree_hash: None,
        driver_state: None,
        metadata: Default::default(),
    })
    .await?;

let mut job = queued.job;
while !matches!(
    job.state,
    TransferState::Completed | TransferState::Failed | TransferState::Cancelled
) {
    match events.recv().await {
        Ok(EngineEvent::TransferChanged { job: changed }) if changed.id == job.id => {
            job = changed;
        }
        // Events were missed: read the job again.
        Ok(EngineEvent::Resync) | Err(broadcast::error::RecvError::Lagged(_)) => {
            job = engine.job(job.id).await?.ok_or("the job is gone")?;
        }
        Ok(_) => {}
        Err(broadcast::error::RecvError::Closed) => break,
    }
}
```

On failure `job.error` has a stable `code`, a `message`, `retryable` and maybe an `action`.

## Launching and saves

`LaunchRequestDto` needs only `game_id`. Optional: `action` (by name), `rom` (by path),
`client_id` (picks a config profile), `compat` (Wine or Proton: `program`, `args`, `env`,
`prefix`) and `extra_args`. `launch` returns once the game has started; `GameExited` reports
the end, after clean-up. `stop` force-kills the game and its child processes.

A launch records the saves before and after on its own. `snapshot_saves` and `restore_saves`
take the same request, since `compat` decides where saves are. They are refused while the game
runs, and `restore_saves` keeps a copy of what it replaces.

## Events

`subscribe` gives a `tokio::sync::broadcast::Receiver<EngineEvent>`. JSON is tagged by `type`
in camelCase, so a Tauri host can forward events unchanged.

| Event | Fields |
| :--- | :--- |
| `TransferChanged`, `TransferRemoved` | `job`; `id` |
| `GameStarted` | `game_id`, `session_id`, `pid` |
| `GameExited` | `game_id`, `summary` (exit code, seconds, save id, notices, errors) |
| `GameStateChanged` | `game_id`, `state` (`None`: record gone) |
| `SaveConflict` | `game_id`, `reason` (`conflictCopy`, `changedOutside`, `diverged`), `save_id` |
| `ExtensionsChanged`, `ConnectivityChanged` | none: read again |
| `Resync` | none: the engine missed events, so read everything again |
| `ShutDown` | none: always last |

A receiver more than 256 events behind gets `RecvError::Lagged`; treat it like `Resync`.

## Errors

`EngineError { code, message, notices }` serializes as is. Match on `code`; `message` may
change. `notices` is present when a failed launch had noticed something.

| Prefix | Examples |
| :--- | :--- |
| `engine.` | `alreadyRunning`, `shuttingDown` |
| `game.` | `notFound`, `running`, `notInstalled`, `notRunning`, `stillStarting` |
| `launch.` | `unknownAction`, `noEmulator`, `runnerRequired`, `scriptFailed` |
| `transfer.` | `unknownProvider`, `invalidDestination`, `notPausable`, `halfApplied` |
| `saves.` | `snapshotMissing`, `prefixMissing`, `configInUse` |
| `extension.` | `notFound`, `notUsable`, `notExecutable`, `invalidPublisherKey` |
| other | `store.unsupportedSchema`, `internal` |

## `beta.1` caveats

- **Stale `Running`.** `games()` and `game()` can report `Running` while saves are being
  snapshotted or restored, or while a launch is being prepared. No event follows if the launch
  never starts. **Read `game()` again after those calls return.**
- **Slow shutdown.** It can take as long as a running hook script: 60 s by default, or the
  script's own timeout. Always call it before your process exits.
- **Playtime.** A game that exits while the engine is closed is not counted. Its save changes
  are picked up at the next launch or snapshot.
- **No library editing.** There is no call to add a game without a transfer, or to edit a
  game's actions, ROMs, scripts or save paths.
- **Not exposed yet:** applying or removing overlays, and uninstalling games.
- Disabling an extension does not stop an operation it is already running.
- A failed `set_enabled(id, true)` can change `extensions().errors` without an event.
- A leftover run whose process start time was never recorded can show as `Running` until
  whatever holds that process id exits. `stop` will not kill it.
