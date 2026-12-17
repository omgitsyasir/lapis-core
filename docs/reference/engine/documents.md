# Engine: Signed documents

Entry format: [README](../README.md#doc-standard). The user's public documents (`protocol/v1/lapis-identity.md` §9 to §14): the profile, the avatar, the identity settings, what the engine publishes as presence and stats, and the key rotation. The own profile, the avatar's blob and the settings are signed ops of the `identity` dataset, so they reach the user's other devices through sync; each is read as the newest version that verifies, and a garbled, forged or future-dated newer op never hides a good one. Every call needs a ready identity and fails with `identity.none` or `identity.revoked` otherwise. Opening the engine creates nothing here. Source: `crates/lapis-engine/src/user_documents/`.

## Own documents

### set_profile

- **Since:** 0.1.0-beta.11
- **Params:** `input: ProfileInput`
- **Result:** `Result<ProfileDto>`
- **Errors:** `identity.none`, `document.invalid`, `document.tooLarge`
- **Events:** -
- **Example:** `set_profile(ProfileInput { display_name: "Ada".into(), status_text: Some("hi".into()), accent: Some("#7aa2f7".into()) }).await?`
- **Notes:** Publishes a new version (a clock from the store, so versions only go up, also across restarts) signed with the user key. The three members of the input are the call's own: an absent `statusText` or `accent` clears it. The avatar, the store ids and the relay settings are kept. `displayName` is 1 to 64 bytes after trimming, `statusText` at most 140 characters, `accent` is `#rrggbb` (stored in lower case); control and bidirectional characters are refused, not stripped. A refusal lists every bad member in `data.paths` as JSON Pointers (`/displayName`, `/statusText`, `/accent`) and writes nothing.

### set_avatar

- **Since:** 0.1.0-beta.11
- **Params:** `bytes: Vec<u8>`
- **Result:** `Result<AvatarDto>`
- **Errors:** `identity.none`, `avatar.invalid`, `document.invalid`, `document.tooLarge`
- **Events:** -
- **Example:** `set_avatar(std::fs::read("me.png")?).await?`
- **Notes:** A PNG or a still WebP of at most 256 KiB and 512 by 512 pixels. The checks read the header only; nothing is decoded. The bytes are stored as a blob named by their BLAKE3 hash and the profile names `{hash, format, size}`; they never travel inside a document. Without a profile there is no name for the avatar to belong to: `document.invalid` at `/displayName`. A bad image is `avatar.invalid` with `data.reason` and nothing is written.

### clear_avatar

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<()>`
- **Errors:** `identity.none`
- **Events:** -
- **Example:** `clear_avatar().await?`
- **Notes:** Publishes the profile without an avatar. When there is none, nothing is written. The image stays on disk until the blob collector removes it.

### avatar

- **Since:** 0.1.0-beta.11
- **Params:** `hash: &str`
- **Result:** `Result<Vec<u8>>`
- **Errors:** `identity.none`, `avatar.unknown`
- **Events:** -
- **Example:** `avatar(&profile.avatar.unwrap().hash).await?`
- **Notes:** Serves only a hash the engine knows as an avatar: named by an own `profile` op or held for a friend. Any other hash, including that of any other blob in the store (a save snapshot), is `avatar.unknown`, so the call cannot read arbitrary blobs. A hash whose bytes have not arrived yet is `avatar.unknown` too. The bytes are checked against the hash and their header again.

### identity_settings

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<IdentitySettings>`
- **Errors:** `identity.none`
- **Events:** -
- **Example:** `identity_settings().await?` -> `{ deviceVisibility: "type", relay: { profile: true, stats: true } }`
- **Notes:** The settings in force: the newest `identitySettings` op that verifies, else the defaults (`type`, relay profile and stats). `deviceVisibility` (`type`, `name`, `hidden`) says what friends learn of the devices that are online; `relay` says which documents a friend's friend may be handed. Reading writes nothing.

### set_identity_settings

- **Since:** 0.1.0-beta.11
- **Params:** `input: IdentitySettingsInput`
- **Result:** `Result<IdentitySettings>`
- **Errors:** `identity.none`
- **Events:** -
- **Example:** `set_identity_settings(IdentitySettingsInput { device_visibility: Some(DeviceVisibility::Name), relay: None }).await?`
- **Notes:** A member left out keeps its value; an input that changes nothing writes nothing. The settings are a signed document of their own; it is not synced. A change of `relay` also publishes a new profile, which carries the relay settings (when there is a profile).

### my_documents

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<MyDocuments>`
- **Errors:** `identity.none`
- **Events:** -
- **Example:** `my_documents().await?` -> `{ profile: {...}, presence: { state: "online", ... }, stats: { totalSeconds: 3600, games: [...], recent: [...] }, publishedAtMs: 1700000000000 }`
- **Notes:** What this user publishes about themselves. `profile` is absent until `set_profile`. `presence` and `stats` are the documents this device published last: the engine publishes them by itself, once the identity is ready (so `presence` is absent only for the first moments), when a game starts or ends, when a run's attributes change, when an achievement is unlocked, when the device visibility changes and every 15 minutes. At most one presence goes out in 5 seconds (the first at once, then one trailing) and one stats in 60. A presence or stats that say what the last ones said (only the version and times would differ) are not sent, except by the 15-minute timer and in a hello (stats too since 0.1.0-beta.12). A device that is not ready publishes nothing, and no document ever says offline. Until a stats document was published it is computed on the spot with a version from the clock. `publishedAtMs` is the time of the newest presence or stats published, and absent when none was.

`presence` merges this device with the user's other devices: `online`, or `inGame` with the game of the run that started last. A run whose attributes hold `private` = `true` counts as `online` with no game, and so does a run of a game the user hid. `devices` is present only with the visibility `type` or `name` and never holds a device id. A game is named by its canonical id and its title (cut to 128 bytes), never by a local id.

`stats` names each game by its canonical id and its title (cut to 96 bytes) and gives the seconds of every device together, the newest play, the achievement counts and up to 5 unlocked achievements that under 15 percent of players have. Games the user hid and games with no playtime are left out, `totalSeconds` included. At most 200 games, most played first; when the document would be over 25,000 bytes the least played games are dropped one at a time, and `totalSeconds` still counts them. The numbers are the user's own claims and are never checked.

What is published goes to the transport P9-core-03 attaches (friends: profile, avatar chunks, presence, stats); without one it is built, signed and shown here, and nothing is sent. A change of the profile sends the profile and, only when its avatar is another one (since 0.1.0-beta.12), the avatar chunks, and nothing else; a friend who missed them gets them with the next such change or hello. A hello sends everything: the profile with its chunks, the presence and the stats.

## Friends' documents

A friend is a UserID the engine holds a public key for; P9-core-03 adds and removes them. What a friend's device sends is verified with that key, checked (sizes, limits, the 10-minute rule) and cached; an older or equal version changes nothing. Unknown members are dropped. Nothing of a friend is synced or written to the op log. `friendDocumentsChanged` says when to read again.

### friend_documents

- **Since:** 0.1.0-beta.11
- **Params:** `user_id: &str`
- **Result:** `Result<FriendDocuments>`
- **Errors:** `identity.none`, `friends.unknown`
- **Events:** -
- **Example:** `friend_documents("hh3r...").await?`
- **Notes:** The newest profile, presence and stats the friend published, each with `receivedAtMs`; a part not yet received is absent. `updatedAtMs` is the newest `receivedAtMs` and `viaRelay` says whether that one came through a relay. `profile.avatarHash` is present only when the image is held, so that `avatar(hash)` works. `presence.state` is what the friend published, or absent when a relay only said when they were last seen; it does not say the friend is online now, which needs their transport connected and is decided with the friend list.
