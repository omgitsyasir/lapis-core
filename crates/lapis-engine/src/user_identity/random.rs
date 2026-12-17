//! Random bytes from the operating system. Nothing else in the identity makes randomness.

use chacha20poly1305::aead::Generate;

use super::codes::IdentityError;

/// `N` bytes from the OS generator; a generator that fails is `IdentityError::Random`.
pub(crate) fn random_bytes<const N: usize>() -> Result<[u8; N], IdentityError> {
    <[u8; N]>::try_generate().map_err(|_| IdentityError::Random)
}
