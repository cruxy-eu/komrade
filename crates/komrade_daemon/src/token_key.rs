//! The key that signs the tokens of the sessions, made once and kept from then on.

use komrade_session::{TokenKey, TokenKeyStore};

/// The key that `store` keeps, or a new one, which it then keeps.
///
/// `None` when it could not be read or kept, which is logged: the daemon goes on, gives no token, and takes none. A key
/// that cannot be read is never replaced, and one that was not kept never used: its tokens would not outlive the daemon.
pub async fn token_key(store: &impl TokenKeyStore) -> Option<TokenKey> {
    let kept = match store.load().await {
        Ok(kept) => kept,
        Err(error) => {
            tracing::error!(%error, "no session can prove who it is");
            return None;
        }
    };
    if kept.is_some() {
        return kept;
    }
    let key = TokenKey::from_bytes(rand::random());
    match store.save(&key).await {
        Ok(()) => Some(key),
        Err(error) => {
            tracing::error!(%error, "no session can prove who it is");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use komrade_session::{MemoryTokenKeyStore, SessionId, TokenKeyStoreError};

    use super::*;

    /// A store that fails at what the test says.
    struct Failing {
        reads: bool,
    }

    impl TokenKeyStore for Failing {
        async fn load(&self) -> Result<Option<TokenKey>, TokenKeyStoreError> {
            if self.reads { Ok(None) } else { Err(failed()) }
        }

        async fn save(&self, _: &TokenKey) -> Result<(), TokenKeyStoreError> {
            assert!(self.reads, "a key that cannot be read is not replaced");
            Err(failed())
        }
    }

    fn failed() -> TokenKeyStoreError {
        TokenKeyStoreError {
            reason: "the disk is full".to_owned(),
        }
    }

    #[tokio::test]
    async fn a_key_is_made_once() {
        let store = MemoryTokenKeyStore::new();
        let first = token_key(&store).await.expect("a key");
        let token = first.token_of(&SessionId::from("a1b2c3d4"));

        let again = token_key(&store).await.expect("a key");
        let of_another = token_key(&MemoryTokenKeyStore::new()).await;

        assert!(again.session_of(&token).is_some());
        assert!(of_another.expect("a key").session_of(&token).is_none());
    }

    #[tokio::test]
    async fn without_a_key_that_is_kept_there_is_none() {
        assert_eq!(token_key(&Failing { reads: false }).await, None);
        assert_eq!(token_key(&Failing { reads: true }).await, None);
    }
}
