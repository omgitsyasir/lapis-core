//! Every key of the `settings` table, in one place. A key is declared here with its owner,
//! value type and doc, and nowhere else: the store's settings API only takes handles built
//! from these specs ([`crate::SettingKey`], [`crate::SettingName`]), and the constructors
//! below are private to this crate, so no other key can be written.
//!
//! `docs/reference/store.md` ("Settings keys") documents each entry; `just docs-check`
//! compares the two. A spec's name never changes: stored values are found by it.

/// Whether a spec names one key or a family of keys that share a prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    /// Exactly one key.
    Fixed,
    /// Keys made of the prefix and a suffix, such as a game's id.
    Prefix,
}

/// One registered key or key prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingSpec {
    name: &'static str,
    kind: SettingKind,
    owner: &'static str,
    value_type: &'static str,
    doc: &'static str,
}

impl SettingSpec {
    /// The key, or the prefix (ending in `.`) of a [`SettingKind::Prefix`] spec.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    pub const fn kind(&self) -> SettingKind {
        self.kind
    }

    /// The crates that read and write it.
    pub const fn owner(&self) -> &'static str {
        self.owner
    }

    /// The Rust type of the stored JSON value.
    pub const fn value_type(&self) -> &'static str {
        self.value_type
    }

    pub const fn doc(&self) -> &'static str {
        self.doc
    }
}

/// A spec of exactly one key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FixedSetting(SettingSpec);

/// A spec of keys sharing a prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefixSetting(SettingSpec);

impl FixedSetting {
    pub const fn spec(&self) -> &SettingSpec {
        &self.0
    }

    pub const fn name(&self) -> &'static str {
        self.0.name
    }
}

impl PrefixSetting {
    pub const fn spec(&self) -> &SettingSpec {
        &self.0
    }

    /// The prefix, ending in `.`.
    pub const fn prefix(&self) -> &'static str {
        self.0.name
    }
}

pub(crate) const fn fixed(
    name: &'static str,
    owner: &'static str,
    value_type: &'static str,
    doc: &'static str,
) -> FixedSetting {
    FixedSetting(SettingSpec {
        name,
        kind: SettingKind::Fixed,
        owner,
        value_type,
        doc,
    })
}

pub(crate) const fn prefix(
    name: &'static str,
    owner: &'static str,
    value_type: &'static str,
    doc: &'static str,
) -> PrefixSetting {
    PrefixSetting(SettingSpec {
        name,
        kind: SettingKind::Prefix,
        owner,
        value_type,
        doc,
    })
}

pub const DEVICE_ID_KEY: FixedSetting = fixed(
    "engine.deviceId",
    "lapis-engine",
    "String (UUID)",
    "This device's id, generated once unless the engine config sets one.",
);

pub const IPC_ENDPOINT_KEY: FixedSetting = fixed(
    "engine.ipcEndpoint",
    "lapis-engine",
    "String (pipe name or socket path)",
    "Kept so the IPC endpoint stays the same for a data folder.",
);

pub const HOST_LANGUAGE_KEY: FixedSetting = fixed(
    "host.language",
    "lapis-engine",
    "String (BCP 47 language tag)",
    "The host's language, as the host set it.",
);

pub const PROCESSOR_SETTINGS_KEY: FixedSetting = fixed(
    "processor.settings",
    "lapis-engine, lapis-launch",
    "ProcessorSettings",
    "The executable processor's tools and per-game choices.",
);

pub const SCRIPTS_SETTINGS_KEY: FixedSetting = fixed(
    "scripts.settings",
    "lapis-engine, lapis-launch",
    "ScriptsSettings",
    "Whether scripts run, and the global scripts.",
);

pub const EMULATOR_SAVES_KEY: FixedSetting = fixed(
    "launch.emulatorSaves",
    "lapis-engine, lapis-launch",
    "EmulatorSaves",
    "Where emulated games keep their saves.",
);

pub const SYNC_INTERVAL_KEY: FixedSetting = fixed(
    "sync.intervalMinutes",
    "lapis-engine",
    "u32 (minutes)",
    "How often every sync instance is synced when nothing else triggers it: 1 to 1440, \
     default 15. A value outside that reads as 15.",
);

pub const SYNC_INITIAL_PULL_KEY: FixedSetting = fixed(
    "sync.initialPull",
    "lapis-engine",
    "Vec<String> (dataset names)",
    "The datasets whose first full pull has finished on this device; device-local.",
);

pub const IDENTITY_TRANSPORT_IDS_KEY: FixedSetting = fixed(
    "identity.transportIds",
    "lapis-engine",
    "Vec<TransportId>",
    "The transport ids this device's certificate names; device-local.",
);

pub const IDENTITY_REVOKED_KEY: FixedSetting = fixed(
    "identity.revoked",
    "lapis-engine",
    "bool",
    "Set when another device revoked this one; cleared by create, restore and join. Device-local.",
);

pub const FRIENDS_TOASTS_KEY: FixedSetting = fixed(
    "friends.toastsInGame",
    "lapis-engine",
    "bool",
    "Whether friend notices are sent to running games; device-local, default true.",
);

pub const OVERLAY_BINDINGS_PREFIX: PrefixSetting = prefix(
    "overlay.bindings.",
    "lapis-engine, lapis-launch",
    "Vec<OverlayBinding>",
    "<gameId>: the overlay packs applied to the game at each launch.",
);

pub const STORE_IDENTITY_PREFIX: PrefixSetting = prefix(
    "launch.storeIdentity.",
    "lapis-engine, lapis-launch, lapis-transfers",
    "StoreIdentity",
    "<platform> lowercased: the host's account; <platform>@<gameId>: what a game reported.",
);

pub const RUN_RECORD_PREFIX: PrefixSetting = prefix(
    "launch.run.",
    "lapis-launch",
    "RunRecord",
    "<gameId>: what a later engine needs to finish a run it didn't start.",
);

pub const RUN_ATTRIBUTES_PREFIX: PrefixSetting = prefix(
    "launch.runAttributes.",
    "lapis-launch",
    "RunAttributesRecord",
    "<gameId>: the runId and attributes of a live run.",
);

pub const OVERLAY_MARKER_PREFIX: PrefixSetting = prefix(
    "launch.overlay.",
    "lapis-launch",
    "Marker { installDir }",
    "<gameId>: overlays are on for a run; stripped at the next open after a crash.",
);

pub const SUSPENDED_PREFIX: PrefixSetting = prefix(
    "launch.suspended.",
    "lapis-launch",
    "Vec<ProcessMark>",
    "<gameId>: the processes of a suspended game, resumed by recovery at open.",
);

pub const EMULATOR_TEMPLATE_PREFIX: PrefixSetting = prefix(
    "launch.emulator.",
    "lapis-engine, lapis-launch",
    "EmulatorTemplate",
    "<system> lowercased: how ROMs of the system are run.",
);

pub const CACHE_PATHS_PREFIX: PrefixSetting = prefix(
    "uninstall.cachePaths.",
    "lapis-engine, lapis-launch",
    "Vec<SavePathRule>",
    "<gameId>: the folders an uninstall may remove as the game's caches.",
);

/// Every spec above.
pub const ALL_SETTINGS: &[&SettingSpec] = &[
    &DEVICE_ID_KEY.0,
    &IPC_ENDPOINT_KEY.0,
    &HOST_LANGUAGE_KEY.0,
    &PROCESSOR_SETTINGS_KEY.0,
    &SCRIPTS_SETTINGS_KEY.0,
    &EMULATOR_SAVES_KEY.0,
    &SYNC_INTERVAL_KEY.0,
    &SYNC_INITIAL_PULL_KEY.0,
    &IDENTITY_TRANSPORT_IDS_KEY.0,
    &IDENTITY_REVOKED_KEY.0,
    &FRIENDS_TOASTS_KEY.0,
    &OVERLAY_BINDINGS_PREFIX.0,
    &STORE_IDENTITY_PREFIX.0,
    &RUN_RECORD_PREFIX.0,
    &RUN_ATTRIBUTES_PREFIX.0,
    &OVERLAY_MARKER_PREFIX.0,
    &SUSPENDED_PREFIX.0,
    &EMULATOR_TEMPLATE_PREFIX.0,
    &CACHE_PATHS_PREFIX.0,
];

#[cfg(test)]
#[path = "settings_keys_tests.rs"]
mod tests;
