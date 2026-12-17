//! The signed public documents' types, re-exported from the crate root.

pub use crate::document_avatar::{AvatarInfo, inspect_avatar};
pub use crate::document_avatar_chunk::{
    ChunkHeader, decode_chunk_payload, encode_chunk_payload, join_chunks, split_chunks,
};
pub use crate::document_error::{AvatarProblem, DocumentFormatError};
pub use crate::document_kind::*;
pub use crate::document_presence::{
    DeviceEntry, GameRef, MAX_PRESENCE_TEXT_BYTES, MergedPresence, OWN_PRESENCE_TTL_MS,
    OwnDeviceState, PresencePayload, PresenceState, merge_presence,
};
pub use crate::document_profile::{AvatarFormat, AvatarRef, ProfilePayload, StoreIdRef};
pub use crate::document_rotation::{KeyRotationPayload, RotationAccept};
pub use crate::document_stats::{
    AchievementCounts, MAX_STATS_GAMES, MAX_STATS_ID_BYTES, MAX_STATS_RARE,
    MAX_STATS_RARE_NAME_BYTES, MAX_STATS_RECENT, RareUnlock, StatsGame, StatsPayload,
};
pub use crate::document_token::{
    FriendTokenPayload, KIND_LAST_SEEN, LastSeenHint, MAX_REVOKED_TOKENS, RELAY_KINDS,
    RelayRequestPayload, RevokedTokensPayload,
};
pub use crate::document_wire::{
    KIND_FORWARD, Wire, encode_envelope, encode_forward, encode_last_seen, parse_wire,
};
pub use crate::friend_hello::{
    FriendRemovePayload, HELLO_MAX_AGE_MS, HelloPayload, MAX_HELLO_PAYLOAD_BYTES,
};
pub use crate::friend_invite::{
    INVITE_SECRET_BYTES, INVITE_TEXT_PREFIX, InvitePayload, InviteRecordPayload, InviteState,
    MAX_INVITE_TEXT_BYTES, MAX_INVITE_TTL_SECONDS, MAX_PAIRING_BYTES, MIN_INVITE_TTL_SECONDS,
    check_invite_ttl, effective_invite, invite_secret_hash,
};
pub use crate::friend_record::{
    FriendField, FriendState, MAX_DEFERRED_TRANSPORTS, TokenRef, effective_friend_state,
};
