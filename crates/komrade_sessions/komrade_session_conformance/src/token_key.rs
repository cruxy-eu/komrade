//! What every [`TokenKeyStore`] does.

use komrade_session::{TokenKey, TokenKeyStore};

const KEY: TokenKey = TokenKey::from_bytes([7; TokenKey::LENGTH]);
const OTHER: TokenKey = TokenKey::from_bytes([8; TokenKey::LENGTH]);

/// A store of the key to check, made empty for each part of the check.
pub trait TokenKeyStoreUnderTest {
    type Store: TokenKeyStore;

    /// A new, empty store, with whatever it needs to live.
    fn new() -> impl Future<Output = Self>;

    fn store(&self) -> &Self::Store;
}

/// Runs every part of the check, each on a store of its own, and panics at the first that fails.
pub async fn check_token_key<T: TokenKeyStoreUnderTest>() {
    an_empty_store_holds_no_key::<T>().await;
    the_first_key_is_kept_and_no_other_replaces_it::<T>().await;
}

async fn an_empty_store_holds_no_key<T: TokenKeyStoreUnderTest>() {
    let under_test = T::new().await;

    let loaded = under_test.store().load().await;

    assert_eq!(loaded, Ok(None), "an empty store holds no key");
}

async fn the_first_key_is_kept_and_no_other_replaces_it<T: TokenKeyStoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();

    store.save(&KEY).await.expect("the first key is saved");
    let loaded = store.load().await;
    assert_eq!(loaded, Ok(Some(KEY)), "the key is loaded as it was saved");

    for again in [OTHER, KEY] {
        let refused = store.save(&again).await;
        assert!(refused.is_err(), "a second save is refused");
        let loaded = store.load().await;
        assert_eq!(loaded, Ok(Some(KEY)), "the first key stays");
    }
}
