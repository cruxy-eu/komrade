//! What proves that a request comes from a session: its ID, signed.
//!
//! The ID is signed, and not the address: a session that is renamed, or whose directory is adopted, has another address
//! while its agent runs, and that agent keeps the token it was started with.

use std::fmt;

use blake3::Hash;
use komrade_kernel::SessionId;

/// What is signed in front of the ID, so that a signature of this key for anything else is never one of a session.
const SIGNED: &[u8] = b"komrade session token 1\0";

/// The key that signs the tokens of the sessions of this machine. Whoever has it can speak as any of them, so its
/// `Debug` does not say it.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenKey([u8; Self::LENGTH]);

impl TokenKey {
    /// How many bytes it has.
    pub const LENGTH: usize = 32;

    /// The key of `bytes`, which are random when it is a new one.
    pub const fn from_bytes(bytes: [u8; Self::LENGTH]) -> Self {
        Self(bytes)
    }

    /// The key itself, to be kept and never to be shown.
    pub const fn as_bytes(&self) -> &[u8; Self::LENGTH] {
        &self.0
    }

    /// The token of the session `id`: `<id>.<signature>`. It is the same each time.
    pub fn token_of(&self, id: &SessionId) -> String {
        format!("{id}.{}", self.signature_of(id).to_hex())
    }

    /// The session whose token `token` is, or `None` when this key did not sign it. Whether that session is still there
    /// is not said.
    pub fn session_of(&self, token: &str) -> Option<SessionId> {
        let (id, signature) = token.rsplit_once('.')?;
        let id = SessionId::from(id);
        let signature = Hash::from_hex(signature).ok()?;
        // Comparing two hashes takes as long wherever they differ.
        (self.signature_of(&id) == signature).then_some(id)
    }

    fn signature_of(&self, id: &SessionId) -> Hash {
        let mut signing = blake3::Hasher::new_keyed(&self.0);
        signing.update(SIGNED);
        signing.update(id.as_str().as_bytes());
        signing.finalize()
    }
}

impl fmt::Debug for TokenKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TokenKey(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: TokenKey = TokenKey::from_bytes([7; TokenKey::LENGTH]);

    #[test]
    fn a_token_names_the_session_that_it_was_made_for() {
        let id = SessionId::from("a1b2c3d4");

        let token = KEY.token_of(&id);

        assert!(token.starts_with("a1b2c3d4."), "it names its session");
        assert_eq!(KEY.session_of(&token), Some(id));
    }

    #[test]
    fn a_token_that_is_changed_anywhere_is_nobodys() {
        let token = KEY.token_of(&SessionId::from("a1b2c3d4"));

        for at in 0..token.len() {
            let mut changed = token.clone().into_bytes();
            changed[at] = if changed[at] == b'0' { b'1' } else { b'0' };
            let changed = String::from_utf8(changed).expect("ASCII");
            assert_eq!(KEY.session_of(&changed), None, "changed at {at}");
        }
        for changed in ["", ".", "a1b2c3d4", "a1b2c3d4.", &token[..token.len() - 1]] {
            assert_eq!(KEY.session_of(changed), None, "{} bytes", changed.len());
        }
        assert_eq!(KEY.session_of(&format!("{token}0")), None);
    }

    #[test]
    fn another_key_did_not_sign_it() {
        let token = KEY.token_of(&SessionId::from("a1b2c3d4"));
        let other = TokenKey::from_bytes([8; TokenKey::LENGTH]);

        assert_eq!(other.session_of(&token), None);
    }

    #[test]
    fn what_is_written_for_a_programmer_does_not_say_the_key() {
        assert_eq!(format!("{KEY:?}"), "TokenKey(..)");
    }
}
