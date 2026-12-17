# Engine: Signed documents

Entry format: [README](../README.md#doc-standard). The user's public documents (`protocol/v1/lapis-identity.md` §9 to §14): the profile, the avatar, the identity settings, what the engine publishes as presence and stats, and the key rotation. The own profile, the avatar's blob and the settings are signed ops of the `identity` dataset, so they reach the user's other devices through sync; each is read as the newest version that verifies, and a garbled, forged or future-dated newer op never hides a good one. Every call needs a ready identity and fails with `identity.none` or `identity.revoked` otherwise. Opening the engine creates nothing here. Source: `crates/lapis-engine/src/user_documents/`.

## Own documents

### set_profile

- **Since:** 0.1.0-beta.11
- **Params:** `input: ProfileInput`
- **Result:** `Result<ProfileDto>`
- **Errors:** `identity.none`, `identity.revoked`, `document.invalid`, `document.tooLarge`
- **Events:** -
- **Example:** `set_profile(ProfileInput { display_name: "Ada".into(), status_text: Some("hi".into()), accent: Some("#7aa2f7".into()) }).await?`
- **Notes:** Publishes a new version (a clock from the store, so versions only go up, also across restarts and across the user's devices) signed with the user key. The three members of the input are the call's own: an absent `statusText` or `accent` clears it. The avatar, the store ids and the relay settings are kept. `displayName` is 1 to 64 bytes after trimming, `statusText` at most 140 characters, `accent` is `#rrggbb` (stored in lower case); control and bidirectional characters are refused, not stripped. A refusal lists every bad member in `data.paths` as JSON Pointers (`/displayName`, `/statusText`, `/accent`) and writes nothing.

### set_avatar

- **Since:** 0.1.0-beta.11
- **Params:** `bytes: Vec<u8>`
- **Result:** `Result<AvatarDto>`
- **Errors:** `identity.none`, `identity.revoked`, `avatar.invalid`, `document.invalid`, `document.tooLarge`
- **Events:** -
- **Example:** `set_avatar(std::fs::read("me.png")?).await?`
- **Notes:** A PNG or a still WebP of at most 256 KiB and 512 by 512 pixels. The checks read the header only; nothing is decoded. The bytes are stored as a blob named by their BLAKE3 hash and the profile names `{hash, format, size}`; they never travel inside a document, and sync as a blob. Without a profile there is no name for the avatar to belong to: `document.invalid` at `/displayName`. A bad image is `avatar.invalid` with `data.reason` and nothing is written.

### clear_avatar

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `identity.revoked`
- **Events:** -
- **Example:** `clear_avatar().await?`
- **Notes:** Publishes the profile without an avatar. When there is none, nothing is written. The image stays on disk until the blob collector removes it.

### avatar

- **Since:** 0.1.0-beta.11
- **Params:** `hash: &str`
- **Result:** `Result<Vec<u8>>`
- **Errors:** `identity.none`, `identity.revoked`, `avatar.unknown`
- **Events:** -
- **Example:** `avatar(&profile.avatar.unwrap().hash).await?`
- **Notes:** Serves only a hash the engine knows as an avatar: named by an own `profile` op or held for a friend. Any other hash, including that of any other blob in the store (a save snapshot), is `avatar.unknown`, so the call cannot read arbitrary blobs. A hash whose bytes have not arrived yet is `avatar.unknown` too: on another device of the user, `identityChanged` (`ready`) is sent once more when the blob arrives. The bytes are checked against the hash and their header again.

### identity_settings

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<IdentitySettings>`
- **Errors:** `identity.none`, `identity.revoked`
- **Events:** -
- **Example:** `identity_settings().await?` -> `{ deviceVisibility: "type", relay: { profile: true, stats: true } }`
- **Notes:** The settings in force: the newest `identitySettings` op that verifies, else the defaults (`type`, relay profile and stats). `deviceVisibility` (`type`, `name`, `hidden`) says what friends learn of the devices that are online; `relay` says which documents a friend's friend may be handed. Reading writes nothing.

### set_identity_settings

- **Since:** 0.1.0-beta.11
- **Params:** `input: IdentitySettingsInput`
- **Result:** `Result<IdentitySettings>`
- **Errors:** `identity.none`, `identity.revoked`
- **Events:** -
- **Example:** `set_identity_settings(IdentitySettingsInput { device_visibility: Some(DeviceVisibility::Name), relay: None }).await?`
- **Notes:** A member left out keeps its value; an input that changes nothing writes nothing. The settings are a signed document of their own, so they sync and a device with an older value cannot overwrite a newer one. A change of `relay` also publishes a new profile, which carries the relay settings (when there is a profile). A device that finds a profile with other relay settings than the newest settings (written by a device that had not seen the change) publishes it again after the merge.

### my_documents

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<MyDocuments>`
- **Errors:** `identity.none`, `identity.revoked`
- **Events:** -
- **Example:** `my_documents().await?` -> `{ profile: {...}, presence: { state: "online", ... }, stats: { totalSeconds: 3600, games: [...], recent: [...] }, publishedAtMs: 1700000000000 }`
- **Notes:** What this user publishes about themselves. `profile` is absent until `set_profile`. `presence` and `stats` are the documents this device published last: the engine publishes them by itself, once the identity is ready (so `presence` is absent only for the first moments), when a game starts or ends, when a run's attributes change, when an achievement is unlocked, when the device visibility changes and every 15 minutes. At most one presence goes out in 5 seconds (the first at once, then one trailing) and one stats in 60. A presence that says what the last one said (only its version and times would differ) is not sent, except by the 15-minute timer and in a hello. A device that is not ready publishes nothing, and no document ever says offline. Until a stats document was published it is computed on the spot with a version from the clock. `publishedAtMs` is the time of the newest presence or stats published, and absent when none was.

`presence` merges this device with the user's other devices: `online`, or `inGame` with the game of the run that started last. A run whose attributes hold `private` = `true` counts as `online` with no game, and so does a run of a game the user hid. `devices` is present only with the visibility `type` or `name` and never holds a device id. A game is named by its canonical id and its title (cut to 128 bytes), never by a local id.

`stats` names each game by its canonical id and its title (cut to 96 bytes) and gives the seconds of every device together, the newest play, the achievement counts and up to 5 unlocked achievements that under 15 percent of players have. Games the user hid and games with no playtime are left out, `totalSeconds` included. At most 200 games, most played first; when the document would be over 25,000 bytes the least played games are dropped one at a time, and `totalSeconds` still counts them. The numbers are the user's own claims and are never checked.

What is published goes to the transport P9-core-03 attaches (friends: profile, avatar chunks, presence, stats; the user's other devices: `ownPresence`); without one it is built, signed and shown here, and nothing is sent. A change of the profile sends the profile and its avatar chunks, and nothing else; a friend who missed them gets them with the next change or hello. A rotation and a hello send everything: the rotation statements, the profile with its chunks, the presence and the stats.

## Key rotation

### rotate_user_key

- **Since:** 0.1.0-beta.11
- **Params:** -
- **Result:** `Result<IdentityState>`
- **Errors:** `identity.none`, `identity.revoked`, `identity.keychain`
- **Events:** `identityChanged`, `devicesChanged`
- **Example:** `rotate_user_key().await?`
- **Notes:** For a user who lost control of the old key (a copy of a recovery kit, a stolen device). Makes a new key and keeps it in the keychain as `user-key-next` first: when the keychain refuses, nothing is written. In one store write it then writes the new `userKey`, this device's certificate under the new key, a `keyRotation` signed by both keys (the old one signs the document, the new one an acceptance nested in it), a profile with the same members under the new key, and identity settings with the same values. Last, `user-key` becomes the new key and `user-key-next` is deleted. A rotation that was written but not promoted (a refusing keychain, a crash) is finished at the next open or merge, when the log holds a verified rotation naming `user-key-next`; a `user-key-next` no rotation names is deleted. The other devices of the user hold the old key: when a merge brings them the rotation they delete it, set the `identity.revoked` marker and send `identityChanged` (`none`), and the user joins them again through this device ([`begin_join`](identity.md#begin_join), [`approve_join`](identity.md#approve_join)). A recovery kit made earlier still restores the old key, and the device that did so becomes `none` at the next merge that brings the rotation. Ops of the replaced identity are not reported as `identity.badSignature` once a rotation names it. Friends see the rotation as `identityRotationSeen` and accept it. Two devices that each rotate before hearing of the other fork the key, and so can someone else who holds the old key: each device that holds a new key keeps it and stays ready, and reports [`identity.rotationConflict`](../errors/identity.md#identityrotationconflict) once per competing key per run; a device still holding the old key is `identity.revoked` and gets the key of whichever device approves its join. The two identities stay separate until the user settles it. The signed `version` is the signer's own word and decides nothing among the user's devices. Friends keep the newest statement, so they should confirm a new fingerprint outside Lapis before `accept_rotation`: a compromised old key can sign statements too.

## Friends' documents

A friend is a UserID the engine holds a public key for; P9-core-03 adds and removes them. What a friend's device sends is verified with that key, checked (sizes, limits, the 10-minute rule) and cached; an older or equal version changes nothing. Unknown members are dropped. Nothing of a friend is synced or written to the op log. `friendDocumentsChanged` says when to read again.

### friend_documents

- **Since:** 0.1.0-beta.11
- **Params:** `user_id: &str`
- **Result:** `Result<FriendDocuments>`
- **Errors:** `identity.none`, `identity.revoked`, `friends.unknown`
- **Events:** -
- **Example:** `friend_documents("hh3r...").await?`
- **Notes:** The newest profile, presence and stats the friend published, each with `receivedAtMs`; a part not yet received is absent. `updatedAtMs` is the newest `receivedAtMs` and `viaRelay` says whether that one came through a relay. `profile.avatarHash` is present only when the image is held, so that `avatar(hash)` works. `presence.state` is what the friend published, or absent when a relay only said when they were last seen; it does not say the friend is online now, which needs a recent direct contact and is decided with the friend list.

### accept_rotation

- **Since:** 0.1.0-beta.11
- **Params:** `old_user_id: &str`, `new_user_id: &str`
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `identity.revoked`, `friends.unknown`, `friends.rotationMismatch`
- **Events:** `friendRotated`
- **Example:** `accept_rotation("hh3r...", "k5a2...").await?`
- **Notes:** Accepts the rotation announced by `identityRotationSeen`. In one store write the friend gets the new UserID and key, the cached documents and the avatar move with them, and the pending rotation is removed. The moved documents can no longer be relayed; the first ones signed by the new key replace them. `new_user_id` is the `newUserId` the user was shown: when a newer statement has replaced it, the call fails with `friends.rotationMismatch` and changes nothing. `friends.unknown` when no rotation of `old_user_id` is pending. The P9 contract names only the old UserID; the second parameter is an approved change to it.
