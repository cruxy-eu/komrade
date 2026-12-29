//! What every [`JournalStore`] does, as one check: the store in memory and the archive on SQLite both pass it.
//!
//! ```ignore
//! komrade_journal_conformance::check::<MyStoreUnderTest>().await;
//! ```
//!
//! [`examples`] has the entries that hold everything that one can.

mod examples;

use chrono::TimeDelta;
use komrade_journal::{
    CUT_AT_ONCE, Cut, Entry, EntryNumber, Happened, JournalStore, JournalStoreError, Keep,
    KeptEntry, Kind, Page, Span, Timestamp,
};
use komrade_kernel::JournalId;

pub use examples::all as examples;

/// The store to check, made empty for each part of the check.
pub trait StoreUnderTest {
    type Store: JournalStore;

    /// A new store that has kept nothing, with whatever it needs to live.
    fn new() -> impl Future<Output = Self>;

    fn store(&self) -> &Self::Store;

    /// Has what is kept of the entry `number` be nothing that this build reads, but for its moment.
    fn damage(&self, number: EntryNumber) -> impl Future<Output = ()>;
}

/// Runs every part of the check, each on a store of its own, and panics at the first that fails.
pub async fn check<T: StoreUnderTest>() {
    an_empty_store_holds_nothing::<T>().await;
    an_entry_is_kept_whole_whatever_it_is::<T>().await;
    entries_are_kept_together_or_not_at_all::<T>().await;
    the_same_entries_again_are_no_error_and_other_ones_are_refused::<T>().await;
    pages_follow_one_another::<T>().await;
    what_has_to_go_goes_and_the_numbers_go_on::<T>().await;
    a_large_cut_goes_a_piece_at_a_time::<T>().await;
    an_entry_that_is_damaged_holds_up_no_other::<T>().await;
}

fn journal() -> JournalId {
    JournalId::new("7f3a9c").expect("an ID")
}

fn number(number: u64) -> EntryNumber {
    EntryNumber::new(number.try_into().expect("a number"))
}

fn first_moment() -> Timestamp {
    // With more than a clock shows, because an entry comes back as it was.
    Timestamp::UNIX_EPOCH + TimeDelta::days(20_000) + TimeDelta::nanoseconds(123_456_789)
}

fn days(days: i64) -> TimeDelta {
    TimeDelta::days(days)
}

/// The entry `of`, of `at`, which says that so many events were missed.
fn entry_at(of: u64, at: Timestamp) -> Entry {
    Entry {
        number: number(of),
        at,
        happened: Happened {
            actor: None,
            subject: None,
            kind: Kind::EventsMissed { events: of },
        },
    }
}

fn entry(of: u64) -> Entry {
    entry_at(of, first_moment())
}

fn entries(numbers: impl IntoIterator<Item = u64>) -> Vec<Entry> {
    numbers.into_iter().map(entry).collect()
}

fn kept(entries: impl IntoIterator<Item = Entry>) -> Vec<KeptEntry> {
    let kept = entries.into_iter().map(Box::new);
    kept.map(KeptEntry::Entry).collect()
}

fn span(oldest: u64, newest: u64) -> Span {
    Span {
        oldest: number(oldest),
        newest: number(newest),
    }
}

async fn append(store: &impl JournalStore, entries: &[Entry]) {
    let kept = store.append(&journal(), entries).await;
    assert_eq!(kept, Ok(()));
}

/// The numbers of all that `store` holds.
async fn numbers(store: &impl JournalStore) -> Vec<u64> {
    let page = store.page(&journal(), None, usize::from(u16::MAX)).await;
    let entries = page.expect("a page").map(|page| page.entries);
    let entries = entries.unwrap_or_default().into_iter();
    entries.map(|it| it.number().get().get()).collect()
}

fn keeping(days: u32, entries: u32) -> Keep {
    Keep {
        days: days.try_into().expect("some days"),
        entries: entries.try_into().expect("some entries"),
    }
}

async fn an_empty_store_holds_nothing<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();

    let cut = store.cut(&journal(), Keep::default(), first_moment()).await;
    append(store, &[]).await;

    assert_eq!(cut, Ok(Cut::Done));
    assert_eq!(store.load(10).await, Ok(None), "no entry makes no journal");
    assert_eq!(store.page(&journal(), None, 10).await, Ok(None));
}

async fn an_entry_is_kept_whole_whatever_it_is<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let happened = examples();
    let entries: Vec<Entry> = (1..)
        .zip(happened)
        .map(|(of, happened)| Entry {
            number: number(of),
            // A clock that is set back changes no order.
            at: first_moment() - TimeDelta::microseconds(of.try_into().expect("a small number")),
            happened,
        })
        .collect();

    append(store, &entries).await;

    let loaded = store.load(entries.len()).await.expect("loaded");
    let loaded = loaded.expect("a journal");
    assert_eq!(loaded.id, journal());
    assert_eq!(loaded.tail, kept(entries));
}

async fn entries_are_kept_together_or_not_at_all<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();

    // The second does not come after the first.
    let refused = store.append(&journal(), &entries([2, 1])).await;
    let given = |of| JournalStoreError::NumberGiven { number: number(of) };
    assert_eq!(refused, Err(given(1)));
    assert_eq!(store.load(10).await, Ok(None), "the journal was not made");

    append(store, &entries([1, 2])).await;
    let refused = store.append(&journal(), &entries([3, 4, 3, 1, 9, 8])).await;
    assert_eq!(refused, Err(given(8)));
    assert_eq!(numbers(store).await, [1, 2]);

    // What was never kept leaves a hole.
    append(store, &entries([5, 6])).await;
    assert_eq!(numbers(store).await, [1, 2, 5, 6]);
    let refused = store.append(&journal(), &entries([3])).await;
    assert_eq!(refused, Err(given(3)));
}

async fn the_same_entries_again_are_no_error_and_other_ones_are_refused<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    append(store, &entries([1, 2])).await;

    append(store, &entries([1, 2, 3])).await;
    assert_eq!(numbers(store).await, [1, 2, 3]);

    let other = entry_at(2, first_moment() + TimeDelta::nanoseconds(1));
    let refused = store.append(&journal(), &[other]).await;
    let given = JournalStoreError::NumberGiven { number: number(2) };
    assert_eq!(refused, Err(given));

    let another = JournalId::new("000000").expect("an ID");
    let error = JournalStoreError::AnotherJournal {
        kept: journal(),
        journal: another.clone(),
    };
    let refused = store.append(&another, &entries([4])).await;
    assert_eq!(refused, Err(error.clone()));
    assert_eq!(store.page(&another, None, 10).await, Err(error.clone()));
    let cut = store.cut(&another, keeping(1, 1), first_moment()).await;
    assert_eq!(cut, Err(error));
    assert_eq!(numbers(store).await, [1, 2, 3]);
}

async fn pages_follow_one_another<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    append(store, &entries((1..=4).chain(7..=9))).await;
    let page = |entries_of: &[u64]| {
        Ok(Some(Page {
            entries: kept(entries(entries_of.iter().copied())),
            span: span(1, 9),
        }))
    };

    for (after, most, expected) in [
        (None, 3, &[1, 2, 3][..]),
        (Some(3), 3, &[4, 7, 8]),
        (Some(5), 3, &[7, 8, 9]),
        (Some(8), 3, &[9]),
        (Some(9), 3, &[]),
        (Some(20), 3, &[]),
        (Some(u64::MAX), 3, &[]),
        (None, 0, &[]),
    ] {
        let read = store.page(&journal(), after.map(number), most).await;
        assert_eq!(read, page(expected), "{most} after {after:?}");
    }

    for (tail, expected) in [(0, &[][..]), (2, &[8, 9]), (20, &[1, 2, 3, 4, 7, 8, 9])] {
        let loaded = store.load(tail).await.expect("loaded");
        let loaded = loaded.expect("a journal");
        assert_eq!(loaded.span, span(1, 9));
        assert_eq!(loaded.tail, kept(entries(expected.iter().copied())));
    }
}

async fn what_has_to_go_goes_and_the_numbers_go_on<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let start = first_moment();
    let of_days = (1..=6).zip([0, 1, 5, 1, 6, 7]);
    let of_days: Vec<_> = of_days
        .map(|(of, at)| entry_at(of, start + days(at)))
        .collect();
    append(store, &of_days).await;

    let cut = store
        .cut(&journal(), keeping(5, 100), start + days(7))
        .await;
    assert_eq!(cut, Ok(Cut::Done));
    // The fourth is too old, and the third before it is not.
    assert_eq!(numbers(store).await, [3, 4, 5, 6]);

    assert_eq!(
        store.cut(&journal(), keeping(5, 2), start + days(7)).await,
        Ok(Cut::Done)
    );
    assert_eq!(numbers(store).await, [5, 6]);

    let much_later = start + days(1_000);
    assert_eq!(
        store.cut(&journal(), keeping(5, 100), much_later).await,
        Ok(Cut::Done)
    );
    assert_eq!(numbers(store).await, [6], "the newest one stays");
    let refused = store.append(&journal(), &entries([5])).await;
    assert_eq!(
        refused,
        Err(JournalStoreError::NumberGiven { number: number(5) }),
    );
    append(store, &entries([7])).await;
    let loaded = store.load(0).await.expect("loaded").expect("a journal");
    assert_eq!(loaded.span, span(6, 7));
}

async fn a_large_cut_goes_a_piece_at_a_time<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let at_once: u64 = CUT_AT_ONCE.try_into().expect("a number");
    let last = at_once + 10;
    append(store, &entries(1..=last)).await;
    let only_one = keeping(90, 1);

    let first = store.cut(&journal(), only_one, first_moment()).await;
    let left: Vec<u64> = (at_once + 1..=last).collect();
    assert_eq!(first, Ok(Cut::MoreMayGo));
    assert_eq!(numbers(store).await, left);

    let second = store.cut(&journal(), only_one, first_moment()).await;
    assert_eq!(second, Ok(Cut::Done));
    assert_eq!(numbers(store).await, [last]);
}

async fn an_entry_that_is_damaged_holds_up_no_other<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    append(store, &entries(1..=4)).await;

    under_test.damage(number(2)).await;

    let is_as_expected = |entries: &[KeptEntry]| {
        let [first, second, third, fourth] = entries else {
            panic!("four entries: {entries:?}");
        };
        let whole = [first.clone(), third.clone(), fourth.clone()];
        assert_eq!(whole.as_slice(), kept([entry(1), entry(3), entry(4)]));
        let is_named =
            matches!(second, KeptEntry::Unreadable { number: it, .. } if *it == number(2));
        assert_eq!(second.at(), Some(first_moment()));
        assert!(is_named, "{second:?}");
    };
    let page = store.page(&journal(), None, 10).await.expect("a page");
    is_as_expected(&page.expect("a journal").entries);
    let loaded = store.load(10).await.expect("loaded");
    is_as_expected(&loaded.expect("a journal").tail);

    append(store, &entries([5])).await;
    let cut = store.cut(&journal(), keeping(90, 2), first_moment()).await;
    assert_eq!(cut, Ok(Cut::Done));
    assert_eq!(numbers(store).await, [4, 5]);

    // It goes by its age, as every other one does.
    under_test.damage(number(4)).await;
    let later = first_moment() + days(6);
    append(store, &[entry_at(6, later), entry_at(7, later)]).await;
    let cut = store
        .cut(&journal(), keeping(5, 100), first_moment() + days(5))
        .await;
    assert_eq!(cut, Ok(Cut::Done));
    assert_eq!(numbers(store).await, [4, 5, 6, 7]);
    under_test.damage(number(5)).await;
    let cut = store.cut(&journal(), keeping(5, 100), later).await;
    assert_eq!(cut, Ok(Cut::Done));
    assert_eq!(numbers(store).await, [6, 7]);
}

#[cfg(test)]
mod tests {
    use komrade_journal::MemoryJournalStore;

    use super::*;

    struct InMemory(MemoryJournalStore);

    impl StoreUnderTest for InMemory {
        type Store = MemoryJournalStore;

        async fn new() -> Self {
            Self(MemoryJournalStore::new())
        }

        fn store(&self) -> &MemoryJournalStore {
            &self.0
        }

        async fn damage(&self, number: EntryNumber) {
            self.0.make_unreadable(number);
        }
    }

    #[tokio::test]
    async fn the_store_in_memory_passes() {
        check::<InMemory>().await;
    }
}
