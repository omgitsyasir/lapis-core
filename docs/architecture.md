# Architecture

## Crates

Dependencies point downwards; only `lapis-engine` sees everything.

```text
lapis-engine
├── lapis-extensions ── lapis-transfers, lapis-fs, lapis-store
├── lapis-launch ────── lapis-proc, lapis-saves, lapis-fs, lapis-store
├── lapis-transfers ─── lapis-fs, lapis-store
├── lapis-saves ─────── lapis-fs, lapis-store
├── lapis-rpc ───────── lapis-proc (Windows only)
├── lapis-fs
└── lapis-store
every crate but proc and rpc ── lapis-domain

lapis-extpack (a binary, not used by the engine) ── lapis-extensions, lapis-fs, lapis-domain
```

| Crate | Boundary |
| :--- | :--- |
| `lapis-domain` | Types and rules. No filesystem, network, clock or processes |
| `lapis-store` | The only SQL. Calls block |
| `lapis-fs` | Tree hashing, protection guard, overlays, Unix execute bits. Calls block |
| `lapis-saves` | Where saves are, snapshots, config swapping. Calls block |
| `lapis-transfers` | Job lifecycle. Knows providers only through a trait |
| `lapis-launch` | Game processes. Processes are started through a trait |
| `lapis-proc` | Suspends and resumes one process, checked by PID and start mark; makes the user-only pipe that `lapis-rpc` listens on |
| `lapis-rpc` | Local IPC for running games and companions: JSON-RPC 2.0 over a named pipe or Unix socket |
| `lapis-extensions` | Package loading and integrity, GitHub Release installs, and the sidecar host |
| `lapis-extpack` | Publisher command-line tool: pack, verify |
| `lapis-engine` | Wires the above, serde DTOs, events. Moves blocking work off async threads |

The workspace forbids `unsafe`, and library code may not `unwrap` or `expect`. The one
exception is the Windows modules of `lapis-proc`, which call the system to suspend a process
and to make a named pipe that only the current user can open.

## Data folder

```text
<data_dir>/
  engine.lock              held while an engine is open
  records.db               games, transfers, sessions, playtime, save history,
                           extensions, settings
  extensions/<id>/<version>/        packages (default root)
  extensions/.replaced/<id>/        the previous version after an install or update
  extensions/.incoming/<uuid>/      a package being unpacked
  extension-data/<id>/              each sidecar's own files
  media/<game>/                     artwork copies; achievements/, dlc/ and user/ below
  metadata-staging/<game>/          a metadata provider's files during a refresh, cleared at open
  blobs/<2 hex>/<64 hex>            the blob store: snapshot files, manifests, config profile copies
  blobs/.incoming/<uuid>            a blob being written, hashed, then renamed in
  save-snapshots/<game>/            snapshots/ listing the files of each save (older builds: blobs/)
  config-profiles/<game>/           the profile copies of config files (working copies; hashed into blobs/)
  config-sessions/<game>/           journal and backups while a profile is swapped in
  emulator-saves/<game>/            GseSavePath of a game in perGame emulator-saves mode
  exe-cache/<sha256>/<tool>/        output of the executable processor, by original's hash
  exe-processor/runs/<uuid>/        a processor run's working copy, cleared at open
  scripts/tmp/                      inline hook scripts while they run
```

The local IPC endpoint is not in the data folder: `\\.\pipe\lapis-*` on Windows, and under
`$XDG_RUNTIME_DIR/lapis` (else `/tmp/lapis-<euid>`) on Unix.

Next to installs, outside the data folder:

```text
<destination's parent>/.lapis-staging/<job>/   files arriving, and the replaced install
<install>/.lapis-vanilla/                      tree manifest, overlay records and originals
```

Staging sits beside the destination so that the final step is a rename on one volume.

## One engine per folder

`engine.lock` is an operating-system file lock, so it is released even if the process dies.
`records.db` is SQLite in WAL mode. A second `open` fails with `engine.alreadyRunning`.

## Transfers

The job is written before anything moves. A provider fills the staging folder; the engine
checks the files (including the expected [tree hash](../protocol/v1/lapis-tree-v1.md), when
one is known), then records its intent and swaps the folder into place. A job can be paused
while it waits or downloads, and cancelled until the swap begins.

## Launching and process tracking

A launch claims the game (`Running`) in one transaction, removes overlays from a protected
game and any an earlier run left, records the saves, swaps in the config profile, applies the
bound overlay packs, runs the pre-launch hook and starts the process. So the save snapshot is of
the game's own files. After the exit it counts playtime, runs the post-exit hook, removes the
overlays, restores the config, records changed saves and releases the game. Overlays always
come off before the config is restored, since one may have gone over a swapped file. While one
can't be taken off, the restore waits and the profile's journal is kept: restoring would keep the
overlay's content as the profile's. That holds after an exit, a failed launch, `forget_run`,
recovery and a save operation, which fails instead.

Before the first overlay goes on, the setting `launch.overlay.<game>` notes the install folder;
it is removed once every overlay is off. A launch that fails takes them off again. A pack
can't add the launched program, which must exist before overlays apply, and files that the game
or an emulator creates itself are not removed.

A process is remembered by PID **and start mark**, so a reused PID is never mistaken for the
game. The mark is the process start time; on Linux it is the start tick from `/proc` with the
boot id, which a clock change does not move.

| | Games | Sidecars |
| :--- | :--- | :--- |
| Tied to the engine's life | No, they outlive it | Yes |
| Tree kill | Walks parent links from the PID | Job object (Windows), process group (Unix) |
| Escapes a kill | A process re-parented out of the tree | A Unix child that leaves the group |

## Suspending

A suspension freezes the root first and then, search by search, the descendants of what is
already frozen, which can start nothing new. Windows uses `NtSuspendProcess`, Linux `SIGSTOP`
through a pidfd; either way the start mark is checked on the very handle that is acted on.

The `(pid, mark)` set is stored as the setting `launch.suspended.<game>` **before** any process
in it is frozen. Resuming (on request, at exit, at shutdown or at the next `open`) reads that
journal and removes it only once every entry is resumed or gone. Playtime is counted in
`play_intervals`, which are closed while a game is `Suspended`.

Hook scripts are files or inline text. A file ending `.ps1` runs with `pwsh`, `.sh` with
`sh`; anything else runs directly. Inline text is written to `scripts/tmp/` and run with
PowerShell (`pwsh`, else `powershell.exe` on Windows), `cmd` (Windows) or `sh`. A timeout
kills the script's whole process tree.

## Executable processor

The player may name command-line tools that rewrite a game's executable (none ship with
Lapis). A run works on a copy, and its one output is cached by the original's SHA-256. At
launch the cached file goes on as an overlay layer (`lapis-exe-processor`), journalled like
the others, so exit and recovery take it off. It never fails a launch.

## Recovery

Every `open` puts right what a crash or exit left:

- **Suspended games:** every journaled process is resumed first.
- **Transfers:** a swap that was under way is finished. Other active jobs become
  `Interrupted`; no provider is started.
- **Dead games:** the session is closed without counting playtime, the game is released and
  swapped configs are restored.
- **Live games (orphans):** left running and polled every `orphan_poll`. When one exits it gets
  the normal clean-up, with playtime counted from its original start. The exit code is unknown.
- **Save restores:** an interrupted restore is finished at the next launch, snapshot or
  restore of that game, keeping anything changed since as a conflict copy.
- **Overlays:** every noted game that isn't running any more has its overlays removed, before
  the configs are restored. Until that `open` the install stays overlaid. A failure is reported
  and tried again at the next `open` or launch, and that game's config is restored only then. An interrupted apply or strip is journalled and
  finished first.

Shutting down cleanly resumes suspended games and leaves running ones, with their overlays,
exactly as an orphan expects them.
