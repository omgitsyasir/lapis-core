//! The wire types of the Lapis local IPC: JSON-RPC 2.0, one object per line, between a running
//! game (or its companion) and the engine that started it. Described in
//! `protocol/v1/lapis-ipc.md`; conformance fixtures are in `protocol/v1/fixtures/ipc/`.
//!
//! Only serde and serde_json, so that games, HUDs and emulators can share the exact shapes the
//! engine speaks. Each params type also carries the stateless checks the engine makes
//! ([`Validate`]): a client may run them before sending, and the engine runs the same ones.
//!
//! Optional members are left out when absent; on reading, a member that is `null` counts as
//! absent and unknown members are ignored.

mod codes;
mod envelope;
mod limits;
mod method;
mod notifications;
mod params;
mod results;
mod validate;

pub use codes::{
    APP_ID_MISMATCH, FLUSH_FAILED, FLUSH_SKIPPED, INVALID_PARAMS, PLATFORM_UNKNOWN, RATE_LIMITED,
    RUN_INVALID_ATTRIBUTE, RUN_OVER, TOO_MANY_ACHIEVEMENTS, TOO_MANY_CONNECTIONS, TOO_MANY_STATS,
};
pub use envelope::{
    ErrorData, ErrorObject, INVALID_PARAMS_CODE, INVALID_REQUEST, JSONRPC, METHOD_NOT_FOUND,
    Notification, PARSE_ERROR, REFUSED, Request, Response,
};
pub use limits::{
    ATTRIBUTE_REQUESTS_PER_SECOND, MAX_APP_ID, MAX_ATTRIBUTE_KEY, MAX_ATTRIBUTE_VALUE,
    MAX_ATTRIBUTES, MAX_CODE, MAX_DISPLAY_NAME, MAX_FIELD_KEY, MAX_FIELD_VALUE, MAX_FIELDS,
    MAX_FRIEND_NAME, MAX_FRIEND_USER_ID, MAX_IN_PROGRESS, MAX_LABEL, MAX_PLATFORM, MAX_RECENT,
    MAX_STAT_NAME, MAX_STAT_NAMES, MAX_STATS, MAX_STATUS, MAX_SYNC_NAME, SYNC_DATASETS,
    SYNC_STATES, is_app_id, is_attribute_key, is_stable_code, normalize_platform,
};
pub use method::{Method, NotificationMethod};
pub use notifications::{
    AchievementDetails, AchievementUnlockedNotice, ConflictDetectedNotice, FriendGame,
    FriendPresenceChangedNotice, FriendRequestReceivedNotice, RunAttributesChangedNotice,
    SyncStateChangedNotice,
};
pub use params::{
    AchievementUnlockedParams, EmptyParams, HelloParams, PlatformParams, RichPresenceParams,
    SetRunAttributeParams, StatsUpdatedParams, TakeSnapshotParams, UserIdentityParams,
};
pub use results::{
    AchievementSummaryResult, AchievementUnlockedResult, EmptyResult, HelloResult,
    InProgressAchievement, RecentAchievement, ScheduledResult, SessionInfoResult,
    SetRunAttributeResult,
};
pub use validate::{Invalid, Validate};

/// The protocol version the engine speaks. IPC 1.1 to 1.4 only added to version 1.
pub const PROTOCOL_VERSION: u32 = 1;
/// The minor version of protocol 1 (`hello.protocolMinor`). A `hello` result without it comes
/// from an engine of minor 2 or less.
pub const PROTOCOL_MINOR: u32 = 4;

#[cfg(test)]
#[path = "fixture_tests.rs"]
mod fixture_tests;

#[cfg(test)]
#[path = "run_attribute_tests.rs"]
mod run_attribute_tests;

#[cfg(test)]
#[path = "validate_tests.rs"]
mod validate_tests;
