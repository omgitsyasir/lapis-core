# Lapis companions, version 1

A companion is a program that runs beside a game, such as a HUD that shows what the engine
says over the [local IPC](lapis-ipc.md). It does not speak the
[sidecar protocol](lapis-extension-sidecar.md): its standard streams are closed.

## The package

A [manifest](lapis-extension.schema.json) (schema version 2; version 1 still loads) of kind
`Companion` that provides `companion:hud`.
The first of its `entryPoints` is what runs, without arguments. It is executable, so it starts
disabled and runs once it is enabled and its files are intact (see
[package and integrity](lapis-extension-package.md)). Its integrity is checked again before
every start. When several provide `companion:hud`, the lowest id wins. Disabling the package is how
the player turns it off.

```json
{
  "schemaVersion": 2,
  "kind": "Companion",
  "provides": ["companion:hud"],
  "entryPoints": ["bin/hud.exe"]
}
```

## What it is given

Its working folder is its data folder, `extension-data/<id>` under the engine's data folder,
with the id in lower case. Never write into the package folder.

The environment is cleared. It holds these five, and a sixth when secrets are stored:

| Variable | Holds |
| :--- | :--- |
| `LAPIS_IPC_ENDPOINT` | As a [game gets it](lapis-ipc.md#finding-the-engine) |
| `LAPIS_IPC_TOKEN` | The run's secret, the same one as the game's |
| `LAPIS_EXTENSION_ID` | The package's id |
| `LAPIS_EXTENSION_DATA_DIR` | The data folder |
| `LAPIS_EXTENSION_CONFIG` | Since 0.1.0-beta.7: the path of `.lapis/extension-config.json` in the data folder, written before the start and read-only; the extension's config with defaults filled and secrets left out (see [lapis-extension-sidecar.md](lapis-extension-sidecar.md#process-model)) |
| `LAPIS_EXTENSION_SECRETS` | Since 0.1.0-beta.7, only when at least one secret is stored: a JSON object of the extension's secrets from the OS keychain, `{"<json pointer>": "<value>"}` |

and those of the following that the engine's own environment has, with UTF-8 values:

- **Windows:** `PATH`, `SystemRoot`, `SystemDrive`, `windir`, `TEMP`, `TMP`, `USERPROFILE`,
  `APPDATA`, `LOCALAPPDATA`, `ProgramData`.
- **Elsewhere:** `PATH`, `HOME`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE`, `DISPLAY`,
  `WAYLAND_DISPLAY`, `XAUTHORITY`, `XDG_RUNTIME_DIR`, `XDG_SESSION_TYPE`,
  `XDG_CURRENT_DESKTOP`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_DATA_DIRS`,
  `DBUS_SESSION_BUS_ADDRESS`.

The token is the run's own, so the companion may call every method the game may. It takes one
of the run's 4 connections and shares the run's request budget.

A companion is a native program, so it also starts beside a game run through Wine or Proton,
and gets both variables there although the game gets neither. There is none when the engine's
IPC is off.

## Lifecycle

- It is started after the game has started, and nothing it does, or fails to do, fails a
  launch. A native launch never waits for it. A Wine or Proton launch first asks whether one is
  installed, so it can wait while an extension package is being verified. A game that is over
  before the companion is ready gets none. What the engine sent before it connected is lost.
- One that exits by itself is not started again. One that can't be started is noted in the
  engine's log as `companion.failed`.
- It is kept at least 5 seconds after the run's connections close, to exit by itself, as long as
  they close within 10 seconds of the game's exit (the usual case: the sync of the game's saves is
  capped at 10 seconds). It is killed no later than 15 seconds after the exit; a clean-up that runs
  past 10 seconds shortens the time after the close, to none past 15 seconds. Then it and every
  process it started are killed. The
  connections close once the clean-up after the game is done, which includes the sync of the
  game's saves (itself capped at 10 seconds after the exit, [IPC 1.2](lapis-ipc.md#notifications-added-in-ipc-12)).
  Without such a sync the connections close as soon as the clean-up is done, as before, and the
  5 seconds run from the game's exit.
- A companion that connects while a dataset of the run is `syncing`, `error` or `offline` is told
  that state right after its `hello` answer (IPC 1.3, see
  [lapis-sync.md §5.5](lapis-sync.md#55-ipc-notifications-for-a-run-ipc-12-additive-protocolversion-stays-1)),
  so it need not have been connected when the pass began.
- When the engine shuts down it is killed at once, although the game keeps running.
- A later engine that finds the game still running starts no new one. A companion left behind
  by an engine that crashed [reconnects](lapis-ipc.md#reconnecting) with the same token.
