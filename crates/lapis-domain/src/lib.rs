//! The Lapis domain model. Everything here is pure: no filesystem, network, clock or process access.
//! Callers pass in "now", device ids and reachability.

mod achievement;
mod achievement_source;
mod action_fingerprint;
mod artwork;
mod artwork_media;
mod blob_ref;
mod canonical_id;
mod capabilities;
mod config_change;
mod config_path;
mod config_profile;
mod config_schema;
mod config_secrets;
mod config_value;
mod connectivity;
mod device_value;
mod diagnostic;
mod dlc;
mod document_avatar;
mod document_avatar_chunk;
mod document_error;
mod document_exports;
mod document_kind;
mod document_presence;
mod document_profile;
mod document_rotation;
mod document_stats;
mod document_token;
mod document_wire;
mod effective;
mod error;
mod exe_processor;
mod exe_processor_args;
mod exe_processor_check;
mod extension;
mod extension_capability;
mod extension_parse;
mod extension_record;
mod extension_remote;
mod extension_schemas;
mod extension_service;
mod extension_source;
mod friend_hello;
mod friend_invite;
mod friend_record;
mod game;
mod game_ops;
mod game_split;
mod game_split_doc;
mod game_sync;
mod glob;
mod hlc;
mod identity_base32;
mod identity_base64url;
mod identity_certificate;
mod identity_device_list;
mod identity_envelope;
mod identity_error;
mod identity_join;
mod identity_kit;
mod identity_settings;
mod identity_user_id;
mod installed_version;
mod language_tag;
mod launch;
mod media_ref;
mod metadata;
mod op_blobs;
mod overlay;
mod overlay_binding;
mod overlay_check;
mod overlay_manifest;
mod platform;
mod playtime;
mod playtime_days;
mod prefix;
mod presence_text;
mod probe;
mod profile_value;
mod protection;
mod remote_status;
mod rom;
mod run_attributes;
mod save_dag;
mod save_lineage;
mod save_node;
mod save_path;
mod script;
mod setting_key;
mod settings_keys;
mod setup;
mod snapshot_category;
mod source;
mod stat;
mod state;
mod store_identity;
mod suggestion;
mod sync_batch;
mod sync_dataset;
mod sync_op;
mod synced_settings;
mod transfer;
mod transfer_payload;
mod transfer_state;
mod transport_base64;
mod tree;
mod uninstall;
mod user_details;
mod user_details_check;
mod user_media_check;
mod version;

pub use achievement::{Achievement, AchievementDefinition, AchievementProgress, AchievementRarity};
pub use achievement_source::AchievementSource;
pub use action_fingerprint::action_fingerprint;
pub use artwork::{ArtworkImage, ArtworkKind, ArtworkSet, LogoPin, LogoPosition, StreamKind};
pub use artwork_media::{MAX_SCREENSHOTS, MAX_TRAILERS, Screenshot, Trailer};
pub use blob_ref::{BlobRef, is_blob_hex};
pub use canonical_id::CanonicalId;
pub use capabilities::{CapabilityContext, GameCapabilities};
pub use config_change::{config_change_problems, game_settings_problems};
pub use config_path::{ConfigPathRule, pattern_folder_rule};
pub use config_profile::{ConfigFileSwap, ConfigProfile, ConfigTarget, select_profile};
pub use config_schema::{
    MAX_CONFIG_BYTES, SECRET_FORMAT, check_config_schema, check_game_settings_schema, is_secret,
};
pub use config_secrets::{SecretChange, secret_pointers, split_secrets};
pub use config_value::{ConfigProblem, validate_config, with_defaults, without_secrets};
pub use connectivity::{ConnectivityMode, ConnectivityState};
pub use device_value::{DeviceValue, MAX_DEVICE_NAME_BYTES};
pub use diagnostic::{
    Diagnostic, DiagnosticFilter, DiagnosticLevel, DiagnosticSource, NewDiagnostic,
};
pub use dlc::DlcEntry;
pub use document_exports::*;
pub use effective::EffectiveDetails;
pub use error::CoreError;
pub use exe_processor::{
    DEFAULT_PROCESSOR_TIMEOUT_SECONDS, GameProcessor, MAX_PROCESSOR_TIMEOUT_SECONDS,
    MAX_PROCESSOR_TOOLS, MIN_PROCESSOR_TIMEOUT_SECONDS, PROCESSOR_PROVIDER, ProcessorRecord,
    ProcessorSettings, ProcessorStatus, ProcessorTool, default_processor_exe,
    processor_settings_key,
};
pub use exe_processor_args::{
    ArgValues, MAX_ARGS, MAX_ARGS_BYTES, expand_args, expand_pattern, split_args,
};
pub use exe_processor_check::ProcessorError;
pub use extension::{
    ExtensionFile, ExtensionKind, ExtensionManifest, InstalledExtension, SCHEMA_VERSION,
    is_valid_extension_id,
};
pub use extension_capability::{
    AddRule, MachineArch, OverlayRole, OverlayRules, Permission, ReplaceRule,
};
pub use extension_record::{ExtensionLoadError, ReleaseOrigin};
pub use extension_remote::{
    MAX_REMOTE_BLOB_BYTES, REMOTE_PROTOCOL, RemoteEncryption, RemoteManifest,
};
pub use extension_service::{
    SERVICE_EVENTS, ServiceManifest, ServiceStart, is_known_service_event,
};
pub use extension_source::ExtensionSource;
pub use game::{GameEntity, InstallOrigin};
pub use game_ops::{
    GAME_RECORD_FIELDS, diff_fields, fields_document, game_fields, strip_cache_paths,
};
pub use game_split::{DeviceInstall, DlcCatalogEntry, DlcInstall, GameRecord};
pub use game_split_doc::{
    DERIVED_KEYS, DLC_DERIVED_KEYS, DLC_INSTALL_KEYS, INSTALL_KEYS, split_document,
};
pub use game_sync::{GameSyncKind, GameSyncState};
pub use glob::glob_matches;
pub use hlc::{HLC_MAX_COUNTER, HLC_MAX_WALL, HLC_SKEW_LIMIT_MS, Hlc, HlcError, Received};
pub use identity_base32::{Base32Case, base32_decode, base32_encode};
pub use identity_base64url::{base64url_decode, base64url_encode};
pub use identity_certificate::{
    DeviceCertificate, DeviceRevocation, MAX_CERT_DEVICE_ID_BYTES, MAX_CERTIFICATE_PAYLOAD_BYTES,
    MAX_TRANSPORT_ID_BYTES, MAX_TRANSPORT_IDS, TransportId, UserKeyRecord, certificate_entity,
    check_transport_ids, is_serial, revocation_entity,
};
pub use identity_device_list::{DeviceList, MAX_LIVE_DEVICES, merge_device_lists};
pub use identity_envelope::{
    ENVELOPE_OVERHEAD_BYTES, KIND_DEVICE_CERTIFICATE, KIND_DEVICE_LIST, KIND_DEVICE_REVOCATION,
    MAX_ENVELOPE_BYTES, MAX_SIGNED_PAYLOAD_BYTES, SIGNING_PREFIX, SignedEnvelope, signing_bytes,
};
pub use identity_error::IdentityFormatError;
pub use identity_join::{
    JOIN_TTL_MS, JoinGrantRecord, JoinRequestRecord, MAX_JOIN_NAME_BYTES, MAX_JOIN_OS_BYTES,
    MAX_OPEN_PER_DEVICE, MAX_OPEN_TOTAL, clean_label, codes_match, is_request_id, join_code,
};
pub use identity_kit::{
    KDF_ARGON2ID, KIT_CIPHERTEXT_LEN, KIT_HEADER_LEN, KIT_LEN, KIT_MAGIC, KIT_PLAINTEXT_LEN,
    KdfParams, KitHeader, MAX_KIT_BYTES, assemble_kit, kit_ciphertext, kit_from_input,
    kit_from_text, kit_plaintext, kit_to_text, parse_kit_plaintext,
};
pub use identity_settings::{
    DeviceVisibility, IdentitySettings, IdentitySettingsInput, IdentitySettingsPayload,
    RelaySettings,
};
pub use identity_user_id::{USER_ID_CHARS, UserId};
pub use installed_version::{
    DepotRef, VersionCheck, VersionError, VersionSource, check_branch, check_build_id,
    check_depots, check_label, derive_status, is_digit_id,
};
pub use language_tag::validate_language_tag;
pub use launch::{ActionKind, LaunchAction, assign_action_ids};
pub use media_ref::{
    USER_MEDIA_FIELDS, extension_of, media_from_refs, media_to_refs, media_type_of,
};
pub use metadata::{
    AgeRating, Compatibility, CompatibilityLevel, ControllerSupport, GameMetadata, Language,
    MultiplayerMode, Rating,
};
pub use op_blobs::{OpBlobRefs, op_blob_refs};
pub use overlay::{OverlayFileChange, OverlayLayer, OverlaySafety, OverlayState};
pub use overlay_binding::{OverlayBinding, OverlayTextFile, overlay_bindings_key};
pub use overlay_manifest::{OverlayFileRecord, OverlayManifest};
pub use platform::{Arch, Os, Runtime};
pub use playtime::{DevicePlaytime, PlaySession, PlaytimeLedger};
pub use playtime_days::{PlayInterval, PlaytimeDay, playtime_days};
pub use prefix::PrefixTarget;
pub use presence_text::{
    DEFAULT_MAX_AGE, MAX_MAX_AGE, MAX_PRESENCE_BYTES, MAX_PRESENCE_TOKENS, MAX_TOKEN_NAME,
    MAX_TOKEN_VALUE, PresenceTable, PresenceText, capped_max_age,
};
pub use probe::{
    ExeCandidate, FeatureSource, GameProbe, GameVariant, SteamFeatures, SteamworksInfo,
};
pub use profile_value::{ProfileBlobs, profile_op_value};
pub use protection::ProtectionInfo;
pub use remote_status::{RemoteAction, RemoteState, RemoteStatus};
pub use rom::RomEntry;
pub use run_attributes::{
    InvalidRunAttributes, MAX_RUN_ATTRIBUTE_KEY, MAX_RUN_ATTRIBUTE_VALUE, MAX_RUN_ATTRIBUTES,
    PRIVATE_ATTRIBUTE, RunAttributeFault, RunAttributes, apply_run_attribute_changes,
    check_run_attributes, is_private, is_run_attribute_key,
};
pub use save_dag::{HeadsOutcome, NodeInfo, conflict_id, reduce_heads};
pub use save_lineage::SaveLineageEntry;
pub use save_node::{ManifestFile, SaveNodeValue, SnapshotManifest, canonical_json, save_node_id};
pub use save_path::{SavePathKind, SavePathRule};
pub use script::{
    DEFAULT_TIMEOUT_SECONDS, EmulatorSaves, GameScripts, MAX_SCRIPT_BYTES, MAX_TIMEOUT_SECONDS,
    MIN_TIMEOUT_SECONDS, ScriptError, ScriptHook, ScriptHookKind, ScriptShell, ScriptsSettings,
    emulator_saves_key, scripts_settings_key,
};
pub use setting_key::{
    DEFAULT_SYNC_INTERVAL_MINUTES, SettingKey, SettingName, device_id_key, host_language_key,
    ipc_endpoint_key, sync_interval_key, sync_interval_minutes,
};
pub use settings_keys::{
    ALL_SETTINGS, CACHE_PATHS_PREFIX, DEVICE_ID_KEY, EMULATOR_SAVES_KEY, EMULATOR_TEMPLATE_PREFIX,
    FRIENDS_TOASTS_KEY, FixedSetting, HOST_LANGUAGE_KEY, IDENTITY_REVOKED_KEY,
    IDENTITY_TRANSPORT_IDS_KEY, IPC_ENDPOINT_KEY, OVERLAY_BINDINGS_PREFIX, OVERLAY_MARKER_PREFIX,
    PROCESSOR_SETTINGS_KEY, PrefixSetting, RUN_ATTRIBUTES_PREFIX, RUN_RECORD_PREFIX,
    SCRIPTS_SETTINGS_KEY, STORE_IDENTITY_PREFIX, SUSPENDED_PREFIX, SYNC_INITIAL_PULL_KEY,
    SYNC_INTERVAL_KEY, SettingKind, SettingSpec,
};
pub use setup::SetupStatus;
pub use snapshot_category::SnapshotCategory;
pub use source::{GameSource, GameSourceKind};
pub use stat::GameStat;
pub use state::GameState;
pub use store_identity::{StoreIdentity, is_store_id, store_identity_key};
pub use suggestion::{RuleSuggestion, RuleSuggestions};
pub use sync_batch::{BatchError, ChangeBatch, VersionVector};
pub use sync_dataset::Dataset;
pub use sync_op::{
    MAX_BATCH_BYTES, MAX_BATCH_OPS, MAX_ENTITY_BYTES, MAX_OP_BYTES, OP_SCHEMA, OpChange, OpError,
    OpKind, SyncOp, achievement_entity, achievement_field, op_field_allowed, playtime_entity,
};
pub use synced_settings::{
    HostSettingsProblem, MAX_HOST_NAME_BYTES, MAX_HOST_SETTING_BYTES, MAX_HOST_SETTINGS_KEYS,
    MAX_SETTING_KEY_BYTES, check_host_name, check_host_settings, check_settings_entity,
    diff_settings, extension_config_entity, game_extension_settings_entity, overlay_settings,
    setting_field, setting_key,
};
pub use transfer::{TransferError, TransferJob, TransferKind, TransferStep};
pub use transfer_payload::{DeliveredContent, PendingCommit};
pub use transfer_state::TransferState;
pub use transport_base64::{transport_base64_decode, transport_base64_encode};
pub use tree::{TreeEntry, TreeHash, TreeManifest};
pub use uninstall::{
    KeptItem, KeptReason, UninstallCategory, UninstallItem, UninstallOptions, UninstallPlan,
    UninstallReport, cache_paths_key,
};
pub use user_details::{
    CompletionStatus, GameLink, MediaOverride, ScreenshotOverride, TrailerOverride, UserDetails,
};
pub use user_details_check::{
    MAX_DESCRIPTION_CHARS, MAX_ITEM_CHARS, MAX_LABEL_CHARS, MAX_LINKS, MAX_LIST_ITEMS,
    MAX_PLAY_COUNT, MAX_PLAYTIME_SECONDS, MAX_TITLE_CHARS, MAX_URL_CHARS, UserDetailsError,
    check_media_url, check_title,
};
pub use version::GameVersion;
