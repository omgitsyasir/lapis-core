# Engine: friends

Entry format: [README](../README.md#doc-standard).

The people this user is friends with, the requests either way and the blocked. A record belongs to this install and is never synced; what a friend published is read with [`friend_documents`](documents.md#friend_documents). Every call needs a ready identity. One user makes an invite and hands it over, the other accepts it, and their engines exchange a `hello` ([protocol §16](../../../protocol/v1/lapis-identity.md)). Messages go through the running `Service` extension that holds `friends` ([sidecar methods](../sidecar.md#friendsend), since 0.1.0-beta.12); without one the invite calls answer `friends.noTransport`.

## Calls

### friends

- **Since:** 0.1.0-beta.12
- **Params:** -
- **Result:** `Result<Vec<FriendDto>>`
- **Errors:** `identity.none`
- **Events:** -
- **Example:** `friends().await?`
- **Notes:** Every record, by UserID. `online` is true for a `friend` while the friend extension reports their transport connected; `inGame` is the game of their presence while they are online and it is under 20 minutes old ([protocol §16.8](../../../protocol/v1/lapis-identity.md)). `lastSeenMs` is what the friend last published. `devices` is the certificate their `hello` carried; `direct` is true when one of its transports was reached since the engine started.

### create_invite

- **Since:** 0.1.0-beta.12
- **Params:** `ttl_seconds: u32`
- **Result:** `Result<InviteDto>`: `{inviteId, payload, text, expiresAtMs}`
- **Errors:** `invite.invalid`, `identity.none`, `friends.noTransport`, `friends.transportFailed`
- **Events:** -
- **Example:** `create_invite(3600).await?.text`
- **Notes:** For one user, once, within 60 to 604800 seconds; outside that `invite.invalid` with `data.paths` `["/ttlSeconds"]`. Hand over `text` (`lapis://friend?v=1&i=...`) or `payload`. Both hold a secret: the engine keeps only its hash, so they cannot be read again.

### invites

- **Since:** 0.1.0-beta.12
- **Params:** -
- **Result:** `Result<Vec<OpenInviteDto>>`: `{inviteId, createdAtMs, expiresAtMs}`
- **Errors:** `identity.none`
- **Events:** -
- **Example:** `invites().await?`
- **Notes:** The invites that can still be accepted, oldest first: used, cancelled and expired ones are left out.

### cancel_invite

- **Since:** 0.1.0-beta.12
- **Params:** `invite_id: &str`
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `invite.invalid`, `invite.used`
- **Events:** -
- **Example:** `cancel_invite(&invite.invite_id).await?`
- **Notes:** A `hello` that carries the secret afterwards becomes an `incoming` request. Cancelling twice is fine; `invite.invalid` for an id that names none.

### accept_invite

- **Since:** 0.1.0-beta.12
- **Params:** `invite: &str`
- **Result:** `Result<UserId>`: the inviter
- **Errors:** `identity.none`, `invite.invalid`, `invite.expired`, `friends.blocked`, `friends.noTransport`, `friends.transportFailed`
- **Events:** `friendChanged` (`outgoing`, later `friend`)
- **Example:** `accept_invite("lapis://friend?v=1&i=...").await?`
- **Notes:** The text or the payload; white space around it is ignored. `invite.invalid` also for this user's own invite and when the pairing is refused. The record is `outgoing` until the inviter's engine answers; one that is `friend` already stays so. Only the `hello` is sent at first: the publication follows once that answer verifies. An invite that was used or cancelled by then is not refused here: it makes an `incoming` request at the inviter.

### set_nickname

- **Since:** 0.1.0-beta.12
- **Params:** `user_id: &str`, `nickname: Option<&str>`
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `friends.unknown`, `document.invalid`
- **Events:** `friendChanged`
- **Example:** `set_nickname("hh3r...", Some("Bo")).await?`
- **Notes:** Trimmed; `None` or an empty text clears it. The rules of a display name apply: at most 64 bytes, no control or bidirectional characters, else `document.invalid` with `data.paths` `["/nickname"]`.

### accept_friend

- **Since:** 0.1.0-beta.12
- **Params:** `user_id: &str`
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `friends.unknown`, `friends.blocked`
- **Events:** `friendChanged`
- **Example:** `accept_friend("hh3r...").await?`
- **Notes:** Accepts an `incoming` request: the record becomes `friend` and a friend token is issued for them. They are sent a `hello` and the publication. `addedAtMs` becomes now. A record that is `friend` already is left as it is; `friends.unknown` for an `outgoing` one, which only they can accept.

### remove_friend

- **Since:** 0.1.0-beta.12
- **Params:** `user_id: &str`
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `friends.unknown`, `friends.blocked`
- **Events:** `friendChanged` (`none`)
- **Example:** `remove_friend("hh3r...").await?`
- **Notes:** For a `friend` or an `outgoing` request: the token issued for them is revoked (`revokedTokens` goes to the friends, held 7 days), and the record, their key and their cached documents are deleted. The removal is local and at once: they are not told, and keep their record until they remove it. Declining an `incoming` request sends nothing either. Then, with no lock held, the extension is asked once to forget each of their transports; never this device's own, nor one another friend or request of ours names (the transport pairing gave is forgotten whoever claims it), and none for a declined request. A call that fails, or finds no extension running, is logged as `friends.transportFailed` and not made again.

### block

- **Since:** 0.1.0-beta.12
- **Params:** `user_id: &str`
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `friends.unknown`
- **Events:** `friendChanged` (`blocked`)
- **Example:** `block("hh3r...").await?`
- **Notes:** Any other UserID, with or without a record; `friends.unknown` for this user's own or a text that is none. The record is kept as `blocked` (which only `unblock` clears) with no token, their key and documents are deleted, the token issued for them is revoked and their peers are forgotten as by `remove_friend`. Nothing is sent to them, and every message they sign or carry is dropped before its signature is checked. Blocking again changes nothing.

### unblock

- **Since:** 0.1.0-beta.12
- **Params:** `user_id: &str`
- **Result:** `Result<()>`
- **Errors:** `identity.none`, `friends.unknown`
- **Events:** `friendChanged` (`none`)
- **Example:** `unblock("hh3r...").await?`
- **Notes:** Deletes the record of a `blocked` user, as if they were never known. Any other record is left as it is, with no event.

### friend_settings

- **Since:** 0.1.0-beta.12
- **Params:** -
- **Result:** `Result<FriendSettings>`: `{toastsInGame}`
- **Errors:** -
- **Events:** -
- **Example:** `friend_settings().await?.toasts_in_game`
- **Notes:** The friend settings of this device; never synced, and no identity is needed. `toastsInGame` is `true` until it is set.

### set_friend_settings

- **Since:** 0.1.0-beta.12
- **Params:** `input: FriendSettingsInput`: `{toastsInGame?}`
- **Result:** `Result<FriendSettings>`: as they now are
- **Errors:** -
- **Events:** -
- **Example:** `set_friend_settings(FriendSettingsInput { toasts_in_game: Some(false) }).await?`
- **Notes:** A member left out keeps its value. `toastsInGame` is the engine setting `friends.toastsInGame`: while `false`, running games are sent no [friend notices](../ipc.md#friendpresencechanged). The host owns the switch in its UI.

## Requests

While a record is `incoming` or `outgoing`, only that user's profile, avatar and `hello` are taken in; presence, stats and relay messages are dropped.
