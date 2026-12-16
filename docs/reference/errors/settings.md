# Error codes: Settings

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

`settings.` codes come from the host settings of [sync.md](../engine/sync.md#host-settings). Both
carry `data.paths`, the JSON pointers at fault. Per-game extension settings use the
`extension.` codes instead ([extension.invalidGameSettings](extensions.md#extensioninvalidgamesettings)).

## `settings.`

### settings.invalid

- **Since:** 0.1.0-beta.10
- **Meaning:** A host name that is not 1 to 64 bytes of `^[a-z][a-z0-9.-]*$`, or a settings key that is empty, over 128 bytes or has a control character.
- **Returned by:** `host_settings`, `set_host_settings`
- **Notes:** `data.paths` is `["/host"]` for the host name, else one pointer per bad key (`~` as `~0`, `/` as `~1`; the empty key is `"/"`). Nothing is written. Source: `lapis-engine/src/settings_codes.rs`.

### settings.tooLarge

- **Since:** 0.1.0-beta.10
- **Meaning:** The settings of a host would hold more than 256 keys, or a value over 16 KiB serialized.
- **Returned by:** `set_host_settings`
- **Notes:** `data.paths` is `["/"]` for too many keys, else one pointer per value that is too large. The limits apply to the map as it would be after the call; nothing is written. Source: `lapis-engine/src/settings_codes.rs`.
