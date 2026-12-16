# Engine methods: Launch, scripts, overlays and processor

Running games, suspending them, hook scripts, overlays and the executable processor. Entry format: [README](../README.md#doc-standard).

## Launch and suspend

Guide: [engine-api.md](../../engine-api.md#launching-and-saves). Source: `crates/lapis-engine/src/launch.rs`.

### launch

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `request: LaunchRequestDto`
- **Result:** `Result<LaunchResult>`
- **Errors:** TODO; for bound overlay packs also `overlay.archMismatch`, `overlay.prepareFailed`, `overlay.prepareTooLarge` (since 0.1.0-beta.8); `launch.actionPending` (since 0.1.0-beta.9); `run.invalidAttribute` (since 0.1.0-beta.10)
- **Events:** `gameExited`; `diagnostic` for each notice (e.g. `launch.notice.overlayPrepareSkipped`, warning) and for the error of a failed launch
- **Example:** TODO
- **Notes:** Starts a game. `EngineEvent::GameExited` reports how it ends. Since 0.1.0-beta.8 each bound pack with `overlay.prepare` runs its [`prepare`](../overlay-packs.md#overlay-prepare) first, before any pack goes on; a failure stops the launch unless the pack sets `prepareOptional`, which turns it into the notice `overlayPrepareSkipped` ([LaunchNotice](../dtos.md#launchnotice)). Since 0.1.0-beta.9 an action another device wrote and this one has not accepted (`LaunchAction.pending`) is never run: naming it fails with [`launch.actionPending`](../errors/launch.md#launchactionpending), and the automatic choice skips it, falling to a disc, else the same error. Also since 0.1.0-beta.9, when a sync instance carries saves, the clean-up after the game exits ends with a sync of that game's saves (capped at 10 s from the exit; a slower one goes on in the background): `gameExited` and the closing of the game's IPC connections come after it, `syncStateChanged` and `conflictDetected` are sent to the run's own connections meanwhile, and a [companion](../../../protocol/v1/lapis-companion.md) is stopped 5 s after the clean-up ends and never later than 15 s after the exit. With no sync instance nothing changes. Since 0.1.0-beta.10 `request.attributes` gives the run its first [run attributes](#run_attributes); a map that breaks the rules is refused with `run.invalidAttribute` (`data.paths` like `['/attributes/Bad']`) before the game is claimed, so nothing changes. Since 0.1.0-beta.10 a `Service` extension with the `library` permission hears of the run as `runStarted` and `runEnded` (see [Service](../../extensions.md#service)); while any such service lists `runPidsChanged`, the engine looks at the run's process tree every 2 s and sends the full set when it differs (nothing for an unchanged set or an empty answer).

### stop

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Kills a running or suspended game and what it started.

### forget_run

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`
- **Result:** `Result<()>`
- **Errors:** `game.running`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Ends the run of a game an earlier engine started **without killing anything**, for one that reads as `Running` but isn't, or that shouldn't be waited for. Its playtime is estimated and the game is `Installed` again, so it can be launched anew. A game this engine started is refused with `game.running`: `stop` it.

### suspend_game

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Freezes a running game and what it started; the time it stays frozen is not played time. Does nothing if it is suspended already. A multiplayer-only game and one with kernel anti-cheat are refused. The engine grabs no hotkey: that is the host's.

### resume_game

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `game_id: Uuid`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Lets a suspended game run again. Does nothing if it is running already.

### run_attributes

- **Since:** 0.1.0-beta.10
- **Params:** `game_id: Uuid`
- **Result:** `Result<BTreeMap<String, String>>`
- **Errors:** `game.notRunning`
- **Events:** -
- **Example:** `let attributes = engine.run_attributes(game_id).await?;`
- **Notes:** The attributes of the game's live run: opaque string key/values that a host or the running game set, never interpreted by core. `LaunchRequestDto.attributes` sets the first ones at launch; [`set_run_attributes`](#set_run_attributes) and the IPC method `setRunAttribute` change them. A key matches `^[a-z][A-Za-z0-9.]{0,63}$`, a value is at most 256 bytes and a run holds at most 32. The well-known key `private` marks a run private only when its value is exactly `"true"`; hosts send it only when set, and core never acts on it. Each launch gets a new `runId` (a UUID, carried by [`runAttributesChanged`](../events.md#runattributeschanged)); it and the attributes survive an engine restart while the game keeps running, are kept in the device-local setting [`launch.runAttributes.*`](../store.md#launchrunattributes) and are gone when the run ends. Values are never logged or put in an error message. Source: `crates/lapis-engine/src/run_attributes.rs`.

### set_run_attributes

- **Since:** 0.1.0-beta.10
- **Params:** `game_id: Uuid`, `changes: BTreeMap<String, Option<String>>`: `Some` sets a key, `None` removes it
- **Result:** `Result<BTreeMap<String, String>>`: the whole map as it now is
- **Errors:** `run.invalidAttribute` (`data.paths`: one JSON Pointer per offending key, `/<key>` with `~` as `~0` and `/` as `~1`; for a map that would hold more than 32, every key the call adds), `game.notRunning`
- **Events:** `runAttributesChanged`, once, and only when something really changed
- **Example:** `engine.set_run_attributes(id, BTreeMap::from([("private".into(), Some("true".into()))])).await?`
- **Notes:** Applies all the changes or none. Removing a key the run lacks and setting a key to the value it has change nothing: no write, no event. A real change is stored and announced before the next one starts, so hosts, the game (over IPC, as `runAttributesChanged`) and services hear changes in the order they were made. The rules are those of [`run_attributes`](#run_attributes). Source: `crates/lapis-engine/src/run_attributes.rs`.

## Scripts

Guide: [engine-api.md](../../engine-api.md#scripts). Source: `crates/lapis-engine/src/scripts.rs`.

### scripts_settings

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `Result<ScriptsSettings>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Whether scripts run, and the global ones. A new data folder has them off.

### set_scripts_settings

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `settings: ScriptsSettings`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the global scripts and the switch. Every hook must be valid (see `set_game_scripts`); `runGlobal` means nothing on a global hook and is stored as it came.

### set_game_scripts

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `scripts: GameScripts`
- **Result:** `Result<GameEntity>`
- **Errors:** `script.invalid`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the game's scripts. A hook is a file (an absolute path to an existing file) or inline text with a shell that works on this OS, at most 64 KiB, with a timeout of 1 to 600 seconds if it has one; otherwise `script.invalid` and nothing is stored. They run only while `scripts.enabled` is on.

### test_script

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Option<Uuid>`, `hook: Hook`, `script: ScriptHook`
- **Result:** `Result<ScriptReport>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Runs one hook now and reports its exit code, whether it timed out, how long it took and the end of what it wrote. A non-zero exit and a timeout are in the report, not errors. With a game it runs in the game's folder with the game's environment, and the game must be installed here; without one, in an empty folder that goes afterwards. It is the player's own request, so it runs while `scripts.enabled` is off.

## Overlays

Guide: [engine-api.md](../../engine-api.md#overlays). Source: `crates/lapis-engine/src/overlays.rs`.

### set_game_overlays

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `bindings: Vec<OverlayBinding>`
- **Result:** `Result<()>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Sets the overlay packs applied to the game, in this order, for the length of each launch; an empty list removes them. Takes effect at the next launch, which is also when integrity, enablement and the game's protection are checked. What an engine that stopped mid-run left applied is removed at the next `open`.

### game_overlays

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<Vec<OverlayBinding>>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** What `set_game_overlays` stored for the game.

## Processor

Guide: [engine-api.md](../../engine-api.md#executable-processor). Source: `crates/lapis-engine/src/processor/mod.rs`.

### processor_settings

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** -
- **Result:** `Result<ProcessorSettings>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** The tools the player set up; a new data folder has none.

### set_processor_settings

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `settings: ProcessorSettings`
- **Result:** `Result<()>`
- **Errors:** `processor.invalidTool`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Replaces the tools. At most 32; each needs a unique lowercase id, a name, an absolute path to an existing file, arguments that parse (quotes group, `{input}` `{output}` `{dir}` `{exeName}` are the placeholders), a relative output pattern and a timeout of 1 to 600 seconds; otherwise `processor.invalidTool` and nothing is stored.

### set_game_processor

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`, `config: GameProcessorConfig`
- **Result:** `Result<GameEntity>`
- **Errors:** `processor.invalidConfig`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Chooses the game's tool and executable and switches the processor on or off. The tool must exist (`processor.invalidConfig`), and an executable that is given must be a relative path to a file in the game's folder when it is installed here. The record of the last run is kept only if the tool and executable are the same. Refused while the game runs. When on, a run follows in the background.

### rerun_processor

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<ProcessorRecord>`
- **Errors:** `game.notInstalled`, `game.running`, `processor.notConfigured`
- **Events:** TODO
- **Example:** TODO
- **Notes:** Runs the game's tool now, whatever is cached, and returns what it stored. Waits for it. `game.running` while the game runs, `game.notInstalled` if it isn't installed here and `processor.notConfigured` if the processor is off.

### clear_processor_cache

- **Since:** 0.1.0-beta.5 or earlier
- **Params:** `id: Uuid`
- **Result:** `Result<GameEntity>`
- **Errors:** TODO
- **Events:** TODO
- **Example:** TODO
- **Notes:** Deletes what the game's last run cached, and only that (the folder of the recorded executable hash and tool), and drops the record: the status becomes `pending` if the processor is on, else `off`. Nothing to delete is fine. Refused while the game runs.
