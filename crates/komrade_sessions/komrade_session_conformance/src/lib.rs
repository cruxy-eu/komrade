//! What every [`SessionStore`] does, as one check: the store in memory, the one in the archive and the files of
//! before it pass it, so a test over memory says something about a machine. [`check_token_key`] is the same for every
//! [`TokenKeyStore`](komrade_session::TokenKeyStore), and [`check_seat`] for every [`Seat`](komrade_session::Seat).
//!
//! ```ignore
//! komrade_session_conformance::check::<MyStoreUnderTest>().await;
//! ```

use chrono::DateTime;
use komrade_session::{Place, Session, SessionName, SessionStore, TerminalName};

mod seat;
mod token_key;

pub use seat::{SeatUnderTest, check_seat};
pub use token_key::{TokenKeyStoreUnderTest, check_token_key};

/// A store to check, made empty for each part of the check.
pub trait StoreUnderTest {
    type Store: SessionStore;

    /// A new, empty store, with whatever it needs to live.
    fn new() -> impl Future<Output = Self>;

    fn store(&self) -> &Self::Store;
}

/// Runs every part of the check, each on a store of its own, and panics at the first that fails.
pub async fn check<T: StoreUnderTest>() {
    an_empty_store_holds_no_session::<T>().await;
    a_saved_session_is_loaded_whole::<T>().await;
    saving_a_session_again_replaces_it::<T>().await;
    sessions_are_loaded_the_newest_first::<T>().await;
    a_removed_session_is_not_loaded::<T>().await;
    the_ids_are_those_of_every_kept_session::<T>().await;
    removing_a_session_that_is_not_kept_changes_nothing::<T>().await;
    a_place_is_kept_in_the_record_as_it_is_now_and_brings_none_back::<T>().await;
}

fn session(id: &str, day: u32) -> Session {
    Session::builder()
        .id(id)
        .path(format!("/work/{id}"))
        .branch(format!("feat/{id}"))
        .prompt(format!("work on {id}"))
        .created_at(
            DateTime::parse_from_rfc3339(&format!("2026-12-{day:02}T12:00:00Z"))
                .expect("a moment")
                .to_utc(),
        )
        .build()
}

async fn an_empty_store_holds_no_session<T: StoreUnderTest>() {
    let under_test = T::new().await;

    let loaded = under_test
        .store()
        .load()
        .await
        .expect("an empty store loads");

    assert_eq!(loaded, [], "an empty store holds no session");
}

async fn a_saved_session_is_loaded_whole<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let session = Session {
        source_path: Some("/work/main".into()),
        source_branch: Some("main".to_owned()),
        terminal: Some(TerminalName::new("fix-2")),
        place: Place::Home {
            komrade: "yuri".parse().expect("a name"),
        },
        name: Some(SessionName::new("yuri").expect("a name")),
        owner: Some("issue/42".into()),
        ..session("fix", 10)
    };

    store.save(&session).await.expect("a session is saved");

    assert_eq!(
        store.load().await.expect("the store loads"),
        [session],
        "a saved session is loaded whole"
    );
}

async fn saving_a_session_again_replaces_it<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = session("fix", 10);
    let again = Session {
        terminal: Some(TerminalName::new("fix-2")),
        ..first.clone()
    };

    store.save(&first).await.expect("a session is saved");
    store.save(&again).await.expect("a session is saved again");

    assert_eq!(
        store.load().await.expect("the store loads"),
        [again],
        "saving a session again replaces it"
    );
}

async fn sessions_are_loaded_the_newest_first<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let old = session("old", 9);
    let new = session("new", 11);
    let middle = session("middle", 10);

    for session in [&old, &new, &middle] {
        store.save(session).await.expect("a session is saved");
    }

    assert_eq!(
        store.load().await.expect("the store loads"),
        [new, middle, old],
        "sessions are loaded the newest first"
    );
}

async fn the_ids_are_those_of_every_kept_session<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let none = store.ids().await.expect("an empty store has its IDs");
    let [one, two, removed] = ["one", "two", "removed"].map(|id| session(id, 10));
    for session in [&one, &two, &removed] {
        store.save(session).await.expect("a session is saved");
    }
    store
        .remove(&removed.id)
        .await
        .expect("a session is removed");

    let ids = store.ids().await.expect("the store has its IDs");

    assert!(none.is_empty(), "an empty store has no ID");
    assert_eq!(
        ids,
        [one.id, two.id].into(),
        "the IDs are those that are kept"
    );
}

async fn a_removed_session_is_not_loaded<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let kept = session("kept", 10);
    let removed = session("removed", 11);
    store.save(&kept).await.expect("a session is saved");
    store.save(&removed).await.expect("a session is saved");

    store
        .remove(&removed.id)
        .await
        .expect("a session is removed");

    assert_eq!(
        store.load().await.expect("the store loads"),
        [kept],
        "a removed session is not loaded"
    );
}

async fn a_place_is_kept_in_the_record_as_it_is_now_and_brings_none_back<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let place = Place::Workspace {
        workspace: "komrade/fix-inbox".parse().expect("a workspace"),
    };
    let renamed = Session {
        name: Some(SessionName::new("claude").expect("a name")),
        ..session("a", 1)
    };
    store.save(&renamed).await.expect("saves");

    let kept = store.save_place(&renamed.id, &place, None).await;
    let gone = store.save_place(&session("b", 2).id, &place, None).await;

    assert_eq!((kept, gone), (Ok(()), Ok(())));
    let placed = Session { place, ..renamed };
    assert_eq!(
        store.load().await.expect("loads"),
        std::slice::from_ref(&placed),
        "the rest of the record stays, and one that is gone is not made"
    );

    let name = SessionName::new("claude-2").expect("a name");
    store
        .save_place(&placed.id, &placed.place, Some(&name))
        .await
        .expect("saves");

    assert_eq!(
        store.load().await.expect("loads"),
        [Session {
            name: Some(name),
            ..placed
        }],
        "the name is kept with the place when it is another one"
    );
}

async fn removing_a_session_that_is_not_kept_changes_nothing<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let kept = session("kept", 10);
    store.save(&kept).await.expect("a session is saved");

    store
        .remove(&"nobody".into())
        .await
        .expect("removing a session that is not kept succeeds");

    assert_eq!(
        store.load().await.expect("the store loads"),
        [kept],
        "removing a session that is not kept changes nothing"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use komrade_session::{MemorySeat, MemorySessionStore, MemoryTokenKeyStore, SeatName, Show};

    struct Memory(MemorySessionStore);

    impl StoreUnderTest for Memory {
        type Store = MemorySessionStore;

        async fn new() -> Self {
            Memory(MemorySessionStore::new())
        }

        fn store(&self) -> &MemorySessionStore {
            &self.0
        }
    }

    #[tokio::test]
    async fn the_store_in_memory_keeps_the_contract() {
        check::<Memory>().await;
    }

    struct KeyInMemory(MemoryTokenKeyStore);

    impl TokenKeyStoreUnderTest for KeyInMemory {
        type Store = MemoryTokenKeyStore;

        async fn new() -> Self {
            Self(MemoryTokenKeyStore::new())
        }

        fn store(&self) -> &MemoryTokenKeyStore {
            &self.0
        }
    }

    #[tokio::test]
    async fn the_key_in_memory_keeps_the_contract() {
        check_token_key::<KeyInMemory>().await;
    }

    struct SeatInMemory(MemorySeat);

    impl SeatUnderTest for SeatInMemory {
        type Seat = MemorySeat;

        async fn new() -> Self {
            Self(MemorySeat::outside().with_seat("mine"))
        }

        fn seat(&self) -> &MemorySeat {
            &self.0
        }

        fn mine(&self) -> SeatName {
            SeatName::new("mine")
        }

        fn shows(&self) -> TerminalName {
            let here = Show::At { seat: self.mine() };
            let shown = self.0.shown().into_iter().rfind(|(_, how)| *how == here);
            shown.map_or_else(|| TerminalName::new("notes"), |(terminal, _)| terminal)
        }
    }

    #[tokio::test]
    async fn the_seat_in_memory_keeps_the_contract() {
        check_seat::<SeatInMemory>().await;
    }
}
