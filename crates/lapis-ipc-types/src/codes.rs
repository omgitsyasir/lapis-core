//! Every stable `ipc.*` code: the `data.code` of a `-32000` error, or of a diagnostic the engine
//! logs about a run.

/// The run has ended; the connection closes after the answer.
pub const RUN_OVER: &str = "ipc.runOver";
/// Missing, mistyped or out-of-bounds params; answered as `-32602`, never as `data.code`.
pub const INVALID_PARAMS: &str = "ipc.invalidParams";
/// Too many requests; try again shortly.
pub const RATE_LIMITED: &str = "ipc.rateLimited";
/// The run already has as many connections as it may; the connection closes.
pub const TOO_MANY_CONNECTIONS: &str = "ipc.tooManyConnections";
/// `userIdentity` for a platform the game has nothing to do with.
pub const PLATFORM_UNKNOWN: &str = "ipc.platformUnknown";
/// Over 10000 different `apiName`s in one run.
pub const TOO_MANY_ACHIEVEMENTS: &str = "ipc.tooManyAchievements";
/// Over 10000 different stat names for one game and platform.
pub const TOO_MANY_STATS: &str = "ipc.tooManyStats";
/// `setRunAttribute` with a key or value that breaks the rules, or a 33rd attribute (since
/// IPC 1.3). Answered as `-32000` with `data.paths`.
pub const RUN_INVALID_ATTRIBUTE: &str = "run.invalidAttribute";
/// Diagnostic: the `appId` of a `userIdentity` is not the game's canonical id. Never a refusal.
pub const APP_ID_MISMATCH: &str = "ipc.appIdMismatch";
/// Diagnostic: a flush was not recorded during the run.
pub const FLUSH_SKIPPED: &str = "ipc.flushSkipped";
/// Diagnostic: a flush failed.
pub const FLUSH_FAILED: &str = "ipc.flushFailed";
