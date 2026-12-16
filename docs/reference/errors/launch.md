# Error codes: Launch, scripts, processor and playtime

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

Launch notices are logged as `diagnostic` entries with the code `launch.notice.<notice>` (for
example `launch.notice.overlayPrepareSkipped`, a warning since 0.1.0-beta.8 whose message names the
extension, the code it carries, `overlay.prepareFailed` or `overlay.prepareTooLarge`, and the
reason); they never fail a launch. See [dtos.md](../dtos.md#launchnotice).

## `launch.`

### launch.dlcRequired

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** '…' needs the DLC ….
- **Returned by:** TODO
- **Notes:** From `LaunchError::DlcRequired`. Source: `lapis-engine/src/error.rs`.

### launch.exitFailed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Clean-up after a game exited failed.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** Also in `gameExited.summary`. Source: `lapis-engine/src/notices.rs`.

### launch.invalidPath

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Invalid path '…'.
- **Returned by:** TODO
- **Notes:** From `LaunchError::InvalidPath`. Source: `lapis-engine/src/error.rs`.

### launch.noEmulator

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** No emulator is set up for '…'.
- **Returned by:** TODO
- **Notes:** From `LaunchError::NoEmulator`. Source: `lapis-engine/src/error.rs`.

### launch.nothingToRun

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The game has nothing to run.
- **Returned by:** TODO
- **Notes:** From `LaunchError::NothingToRun`. Source: `lapis-engine/src/error.rs`.

### launch.runnerRequired

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A Windows game needs Wine or Proton here.
- **Returned by:** TODO
- **Notes:** From `LaunchError::RunnerRequired`. Source: `lapis-engine/src/error.rs`.

### launch.scriptFailed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The … script failed.
- **Returned by:** TODO
- **Notes:** From `LaunchError::ScriptFailed`. Source: `lapis-engine/src/error.rs`.

### launch.scriptTimedOut

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The … script ran longer than … s.
- **Returned by:** TODO
- **Notes:** From `LaunchError::ScriptTimedOut`. Source: `lapis-engine/src/error.rs`.

### launch.startFailed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Could not start the process.
- **Returned by:** TODO
- **Notes:** From `LaunchError::Io`. Source: `lapis-engine/src/error.rs`.

### launch.actionPending

- **Since:** 0.1.0-beta.9
- **Meaning:** The requested action came from another device and has not been accepted on this one (`LaunchAction.pending`).
- **Returned by:** `launch`
- **Notes:** From `LaunchError::ActionPending`. Accept it with `accept_actions`, or reject it. The automatic choice skips pending actions and fails with this code only when nothing else would run. Source: `lapis-engine/src/error.rs`.

### launch.unknownAction

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The game has no action '…' for this device.
- **Returned by:** TODO
- **Notes:** From `LaunchError::UnknownAction`. Source: `lapis-engine/src/error.rs`.

### launch.unknownRom

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The game has no ROM '…'.
- **Returned by:** TODO
- **Notes:** From `LaunchError::UnknownRom`. Source: `lapis-engine/src/error.rs`.

## `run.`

### run.invalidAttribute

- **Since:** 0.1.0-beta.10
- **Meaning:** Run attributes break the rules: a key outside `^[a-z][A-Za-z0-9.]{0,63}$`, a value over 256 bytes, or more than 32 attributes on a run.
- **Returned by:** `launch` (`data.paths` like `['/attributes/Bad']`), `set_run_attributes` (`data.paths` like `['/Bad']`), and the IPC `setRunAttribute` (`-32000` with `data.paths` `['/key']` or `['/value']`)
- **Notes:** From `LaunchError::InvalidAttributes`. `data.paths` are JSON Pointers (RFC 6901, `~` as `~0`, `/` as `~1`), one for each offending key; for too many attributes, one for every key the call adds. The message holds no key or value. Nothing changes and no event is sent. Source: `lapis-engine/src/run_attributes.rs`.

## `script.`

### script.failed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A hook script failed.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event); launch notices
- **Notes:** Before a launch it is `launch.scriptFailed`. Source: `lapis-engine/src/notices.rs`, `lapis-launch/src/script_plan.rs`.

### script.invalid

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The … script can't be used.
- **Returned by:** `set_game_scripts`
- **Notes:** From `LibraryError::InvalidScript`. Source: `lapis-engine/src/library_error.rs`.

### script.skipped

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Scripts were skipped because they are switched off.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event); launch notices
- **Notes:** Info. Source: `lapis-engine/src/notices.rs`.

### script.timedOut

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A hook script ran longer than its timeout.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event); launch notices
- **Notes:** Source: `lapis-engine/src/notices.rs`, `lapis-launch/src/script_plan.rs`.

## `processor.`

### processor.failed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The executable processor tool failed.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event); `ProcessorRecord`
- **Notes:** Source: `lapis-engine/src/forward_launch.rs`, `lapis-engine/src/processor/trigger.rs`, `lapis-launch/src/processor/mount.rs`.

### processor.invalidConfig

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The processor choice can't be used.
- **Returned by:** `set_game_processor`
- **Notes:** From `LibraryError::InvalidProcessorConfig`. Source: `lapis-engine/src/library_error.rs`.

### processor.invalidTool

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The processor tool '…' can't be used.
- **Returned by:** `set_processor_settings`
- **Notes:** From `LibraryError::InvalidProcessorTool`. Source: `lapis-engine/src/library_error.rs`.

### processor.mountFailed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The processed executable could not be mounted for the launch.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** The launch goes on with the original. Source: `lapis-launch/src/processor/mount.rs`.

### processor.notConfigured

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** Game … has no executable processor set up.
- **Returned by:** `rerun_processor`
- **Notes:** From `LaunchError::ProcessorNotConfigured`. Source: `lapis-engine/src/error.rs`.

### processor.pathOwned

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The executable already belongs to another overlay.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** The launch goes on with the original. Source: `lapis-launch/src/processor/mount.rs`.

### processor.protected

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The title is protected, so the processed executable is not mounted.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** The launch goes on with the original. Source: `lapis-launch/src/processor/mount.rs`.

## `companion.`

### companion.failed

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** The run's companion (such as a HUD) could not be started.
- **Returned by:** a `diagnostic` log entry (`diagnostics`, `diagnostic` event)
- **Notes:** Warning; the game still runs. Source: `lapis-engine/src/companion.rs`.

## `playtime.`

### playtime.invalidOffset

- **Since:** 0.1.0-beta.5 or earlier
- **Meaning:** A UTC offset of … minutes is a day or more.
- **Returned by:** TODO
- **Notes:** From `LibraryError::InvalidOffset`. Source: `lapis-engine/src/library_error.rs`.
