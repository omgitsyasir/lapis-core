# Error codes: Documents

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

`document.`, `avatar.`, `friends.` and `invite.` codes come from the signed documents and friends (`protocol/v1/lapis-identity.md`
§9 to §14, [engine/documents.md](../engine/documents.md)). No message holds a document's content,
a key or an avatar's bytes.

## `document.`

### document.invalid

- **Since:** 0.1.0-beta.11
- **Meaning:** A document member is not valid: too long, too short, a control or bidirectional character, a bad colour.
- **Returned by:** `set_profile`, `set_avatar` (no profile to belong to), `set_nickname`
- **Notes:** `data.paths` lists every bad member as JSON Pointers (RFC 6901), such as `["/displayName"]` or `["/statusText", "/accent"]`. Nothing was written.

### document.tooLarge

- **Since:** 0.1.0-beta.11
- **Meaning:** The signed document would be over the size limit (25,000 bytes of payload; 34 KiB as an envelope).
- **Returned by:** `set_profile`, `set_identity_settings`
- **Notes:** Nothing was written.

## `avatar.`

### avatar.invalid

- **Since:** 0.1.0-beta.11
- **Meaning:** The image is not an acceptable avatar.
- **Returned by:** `set_avatar`, `avatar`
- **Notes:** `data.reason` is one of `badMagic` (not a PNG or WebP file), `tooLarge` (over 256 KiB), `dimensions` (empty or over 512 by 512), `truncated` (the file ends inside the header, or its sizes disagree), `unsupported` (an animated or unknown WebP encoding), `hashMismatch` (the bytes do not match the hash). Nothing was written.

### avatar.unknown

- **Since:** 0.1.0-beta.11
- **Meaning:** The hash is not the avatar of this user or of a friend, or its bytes have not arrived yet.
- **Returned by:** `avatar`
- **Notes:** Only avatars are served, never another blob. On another device of the user the bytes arrive with sync; `identityChanged` follows.

## `friends.`

### friends.tooLarge

- **Since:** 0.1.0-beta.11
- **Meaning:** A message is over what a transport carries: 46 KiB, a `forward` wrapper included.
- **Returned by:** nothing a host calls in this version: the engine checks every message it builds before it hands it to the transport, and a message over the limit is not sent
- **Notes:** An envelope over 34 KiB is `document.tooLarge` instead. The engine trims what it can (the stats drop the least played games), so a message of its own is never over the limit; the code is for the calls P9-core-03 adds to forward a friend's message.

### document.badSignature

- **Since:** 0.1.0-beta.11
- **Meaning:** A received document does not verify with the key of the user it names.
- **Returned by:** the receipt of a friend's document; nothing a host calls in this version
- **Notes:** Nothing was stored. P9-core-03, which hands the engine what a transport carries, reports it.

### document.stale

- **Since:** 0.1.0-beta.11
- **Meaning:** A newer or equal version of the received document is held already.
- **Returned by:** the receipt of a friend's document; nothing a host calls in this version
- **Notes:** Nothing changed and no event is sent. It is ordinary: a hello sends documents again. A `keyRotation` statement heard again is not an error.

### friends.unknown

- **Since:** 0.1.0-beta.11
- **Meaning:** The UserID is not a friend's, or no rotation of it is pending.
- **Returned by:** `friend_documents` (also for a blocked user), `set_nickname`, `accept_friend`, `remove_friend`, `block`, `unblock`
- **Notes:** A text that is not a UserID is `friends.unknown` too.

### friends.blocked

- **Since:** 0.1.0-beta.12
- **Meaning:** The user is blocked.
- **Returned by:** `accept_friend`, `remove_friend`, `accept_invite`
- **Notes:** `unblock` first. Nothing changed.

### friends.busy

- **Since:** 0.1.0-beta.12
- **Meaning:** The friend transport is busy.
- **Returned by:** none by itself: the extension's code, as `data.code` of `friends.transportFailed`
- **Notes:** `friend.send` is tried once more after 1 s. The other codes of the extension are in the [sidecar protocol](../../../protocol/v1/lapis-extension-sidecar.md#friends-service-with-friends).

### friends.noTransport

- **Since:** 0.1.0-beta.12
- **Meaning:** No extension that carries friend messages is available.
- **Returned by:** `create_invite`, `accept_invite`
- **Notes:** Install or enable one.

### friends.transportFailed

- **Since:** 0.1.0-beta.12
- **Meaning:** The extension that carries friend messages failed.
- **Returned by:** `create_invite`, `accept_invite`; also a diagnostic when a peer could not be forgotten, and, at most once a minute, when a `friend.send` failed
- **Notes:** `data` is `{code, retryable}` as the extension answered.

### friends.tooManyRequests

- **Since:** 0.1.0-beta.12
- **Meaning:** An incoming friend request beyond the 50 kept was dropped.
- **Returned by:** none: a diagnostic only
- **Notes:** Decide or decline some of the waiting requests.

### friends.sendDropped

- **Since:** 0.1.0-beta.12
- **Meaning:** A friend message was dropped: 256 were waiting to be sent.
- **Returned by:** none: a diagnostic only, once until the queue is empty again
- **Notes:** What is published is sent again with the next change.

### friends.transportConflict

- **Since:** 0.1.0-beta.12
- **Meaning:** Several running extensions hold `friends`; the lowest id carries.
- **Returned by:** none: a diagnostic only, once
- **Notes:** Disable all but one.

### friends.rateLimited

- **Since:** 0.1.0-beta.11
- **Meaning:** Messages of a sender over 10 documents or 30 messages a minute were dropped.
- **Returned by:** a diagnostic only, never an error: at most one a minute for each sender
- **Notes:** The sender is told nothing. Senders the engine does not know share one limit.

## `invite.`

### invite.expired

- **Since:** 0.1.0-beta.12
- **Meaning:** The invite is past its time.
- **Returned by:** `accept_invite`
- **Notes:** Ask for a new one.

### invite.used

- **Since:** 0.1.0-beta.12
- **Meaning:** The invite was accepted already.
- **Returned by:** `cancel_invite`
- **Notes:** An invite works once.

### invite.invalid

- **Since:** 0.1.0-beta.12
- **Meaning:** The text is not an invite, its time to live is out of range or the other side refused it.
- **Returned by:** `create_invite`, `accept_invite`, `cancel_invite`
- **Notes:** `data.paths` names the member at fault when there is one.
