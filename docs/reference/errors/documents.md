# Error codes: Documents

Entry format: [README](../README.md#doc-standard); the message text is not stable, match on the code.

`document.`, `avatar.` and `friends.` codes come from the signed documents (`protocol/v1/lapis-identity.md`
§9 to §14, [engine/documents.md](../engine/documents.md)). No message holds a document's content,
a key or an avatar's bytes.

## `document.`

### document.invalid

- **Since:** 0.1.0-beta.11
- **Meaning:** A document member is not valid: too long, too short, a control or bidirectional character, a bad colour.
- **Returned by:** `set_profile`, `set_avatar` (no profile to belong to)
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
- **Returned by:** `friend_documents`, `accept_rotation`
- **Notes:** A text that is not a UserID is `friends.unknown` too.

### friends.rotationMismatch

- **Since:** 0.1.0-beta.11
- **Meaning:** The pending key rotation names another new UserID than the one given.
- **Returned by:** `accept_rotation`
- **Notes:** A newer statement replaced the one the user was shown. Nothing changed; show the pending one (`identityRotationSeen`) and ask again.

### friends.rateLimited

- **Since:** 0.1.0-beta.11
- **Meaning:** Messages of a sender over 10 documents or 30 messages a minute were dropped.
- **Returned by:** a diagnostic only, never an error: at most one a minute for each sender
- **Notes:** The sender is told nothing. Senders the engine does not know share one limit.
