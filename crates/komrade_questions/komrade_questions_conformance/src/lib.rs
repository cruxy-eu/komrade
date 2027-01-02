//! What every [`QuestionStore`] does, as one check: the store in memory and the archive on SQLite both pass it.
//!
//! ```ignore
//! komrade_questions_conformance::check::<MyStoreUnderTest>().await;
//! ```
//!
//! [`examples`] has the questions that hold everything that one can.

mod examples;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::QuestionId;
use komrade_questions::{
    Change, How, KeptQuestion, LoadedQuestions, LogPage, LogRow, Over, Question, QuestionStore,
    QuestionStoreError, Reached, Sent,
};

pub use examples::examples;

use examples::{bare, given, number, words};

/// The store to check, made empty for each part of the check.
pub trait StoreUnderTest {
    type Store: QuestionStore;

    /// A new store that has kept nothing, with whatever it needs to live.
    fn new() -> impl Future<Output = Self>;

    fn store(&self) -> &Self::Store;

    /// Has what is kept of the question `id` be nothing that this build reads, but for when it ended.
    fn damage(&self, id: &QuestionId) -> impl Future<Output = ()>;
}

/// Runs every part of the check, each on a store of its own, and panics at the first that fails.
pub async fn check<T: StoreUnderTest>() {
    an_empty_store_holds_nothing::<T>().await;
    a_question_is_kept_whole_whatever_it_is::<T>().await;
    saving_a_question_again_replaces_it::<T>().await;
    a_new_question_with_the_id_of_an_old_one_leaves_that_as_it_was::<T>().await;
    what_is_loaded_is_every_question_that_is_not_over_and_the_last_ones_that_are::<T>().await;
    pages_follow_one_another_the_last_first::<T>().await;
    a_page_after_a_question_that_is_not_in_the_log_is_none::<T>().await;
    a_question_that_is_damaged_holds_up_no_other::<T>().await;
    one_question_of_the_log_is_found_by_its_id::<T>().await;
    one_whose_asker_is_still_to_be_told_is_loaded_however_long_ago_it_ended::<T>().await;
    of_a_question_that_was_deleted_its_id_alone_stays::<T>().await;
}

/// The ID that is `character` alone, again and again.
fn named(character: char) -> QuestionId {
    let characters = character.to_string().repeat(QuestionId::LENGTH);
    QuestionId::new(&format!("q-{characters}")).expect("an ID")
}

/// Another one, which I am shown as the same and which comes after it.
fn namesake(character: char) -> QuestionId {
    let named = named(character);
    let rest = "z".repeat(named.as_str().len() - named.short().len());
    QuestionId::new(&format!("{}{rest}", named.short())).expect("an ID")
}

fn first_moment() -> DateTime<Utc> {
    // With more than a clock shows, because a question comes back as it was.
    DateTime::UNIX_EPOCH + TimeDelta::days(20_000) + TimeDelta::nanoseconds(123_456_789)
}

fn later(seconds: i64) -> DateTime<Utc> {
    first_moment() + TimeDelta::seconds(seconds)
}

fn asked(character: char) -> KeptQuestion {
    KeptQuestion::new(bare(character), None, None).expect("a question to keep")
}

fn answered(character: char) -> KeptQuestion {
    let question = bare(character);
    let sent = Sent {
        given: given(&question, vec![number(1)]),
        at: later(1),
    };
    KeptQuestion::new(question, Some(sent), None).expect("an answer to keep")
}

fn over_at(character: char, at: DateTime<Utc>) -> KeptQuestion {
    let question = bare(character);
    let ended = Some((How::NotKnown, at));
    KeptQuestion::new(question, None, ended).expect("a question to keep")
}

async fn save(store: &impl QuestionStore, questions: &[KeptQuestion]) {
    for question in questions {
        assert_eq!(store.save(question).await, Ok(()));
    }
}

/// All that `store` loads, by ID, where it can read everything.
async fn loaded(store: &impl QuestionStore, over: usize) -> Vec<KeptQuestion> {
    let LoadedQuestions {
        mut questions,
        unreadable,
        deleted,
    } = store.load(over).await.expect("loaded");
    assert_eq!((unreadable, deleted), (vec![], vec![]));
    questions.sort_by(|one, other| one.question().id.cmp(&other.question().id));
    questions
}

async fn page(store: &impl QuestionStore, before: Option<char>, most: usize) -> LogPage {
    let before = before.map(named);
    let page = store.page(before.as_ref(), most).await;
    page.expect("a page").expect("it is in the log")
}

fn rows(over: impl IntoIterator<Item = KeptQuestion>) -> Vec<LogRow> {
    let row = |it| match it {
        KeptQuestion::Over(over) => LogRow::Over(Box::new(over)),
        KeptQuestion::Open { .. } => panic!("it is not over"),
    };
    over.into_iter().map(row).collect()
}

async fn an_empty_store_holds_nothing<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();

    assert_eq!(store.load(10).await, Ok(LoadedQuestions::default()));
    let nothing = LogPage {
        rows: Vec::new(),
        older: None,
    };
    assert_eq!(store.page(None, 10).await, Ok(Some(nothing)));
}

async fn a_question_is_kept_whole_whatever_it_is<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let examples = examples();

    save(store, &examples).await;

    assert_eq!(loaded(store, examples.len()).await, examples);
    let mut over = examples;
    over.retain(|it| matches!(it, KeptQuestion::Over(_)));
    // They ended in one moment.
    over.reverse();
    assert_eq!(page(store, None, 10).await.rows, rows(over));
}

async fn one_question_of_the_log_is_found_by_its_id<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let over = [over_at('a', later(1)), over_at('c', later(2))];
    save(store, &over).await;
    save(store, &[asked('b')]).await;

    let [first, _] = over;
    let found = store.one(&named('a')).await;
    assert_eq!(found, Ok(rows([first]).pop()));
    assert_eq!(store.one(&named('b')).await, Ok(None), "it is open");
    assert_eq!(store.one(&namesake('a')).await, Ok(None), "it is another");
    under_test.damage(&named('c')).await;
    let damaged = store.one(&named('c')).await;
    assert!(matches!(
        damaged,
        Ok(Some(LogRow::Unreadable { id, .. })) if id == named('c')
    ));
}

async fn saving_a_question_again_replaces_it<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    for open in [asked('a'), answered('a')] {
        save(store, std::slice::from_ref(&open)).await;

        assert_eq!(loaded(store, 10).await, [open]);
        assert_eq!(page(store, None, 10).await.rows, [], "it is not over yet");
    }
    let KeptQuestion::Open { question, sent } = answered('a') else {
        panic!("it is not over");
    };
    let over = |how| Over {
        question: question.clone(),
        sent: sent.clone(),
        how,
        at: later(9),
        changes: Vec::new(),
    };
    for how in [How::NotKnown, How::Answered] {
        let over = KeptQuestion::Over(over(how));
        save(store, std::slice::from_ref(&over)).await;

        assert_eq!(loaded(store, 10).await, std::slice::from_ref(&over));
        assert_eq!(page(store, None, 10).await.rows, rows([over]));
    }
}

async fn a_new_question_with_the_id_of_an_old_one_leaves_that_as_it_was<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let old = over_at('a', later(1));
    let question = Question {
        id: namesake('a'),
        ..bare('a')
    };
    let new = |ended| KeptQuestion::new(question.clone(), None, ended).expect("a question to keep");
    let ended = new(Some((How::AskerGone, later(2))));

    save(store, &[old.clone(), new(None)]).await;
    assert_eq!(loaded(store, 10).await, [old.clone(), new(None)]);
    save(store, std::slice::from_ref(&ended)).await;

    let both = page(store, None, 10).await;
    assert_eq!(both.rows, rows([ended, old.clone()]));
    let before = store.page(Some(&namesake('a')), 10).await;
    let before = before.expect("a page").expect("it is in the log");
    assert_eq!(before.rows, rows([old]));
}

async fn what_is_loaded_is_every_question_that_is_not_over_and_the_last_ones_that_are<
    T: StoreUnderTest,
>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let all = [
        answered('a'),
        over_at('b', later(20)),
        over_at('c', later(40)),
        over_at('d', later(30)),
        asked('e'),
    ];
    save(store, &all).await;

    let [a, b, c, d, e] = all;
    let not_over = [a.clone(), e.clone()];
    assert_eq!(loaded(store, 0).await, not_over);
    assert_eq!(
        loaded(store, 2).await,
        [a.clone(), c.clone(), d.clone(), e.clone()]
    );
    assert_eq!(loaded(store, 10).await, [a, b, c, d, e]);
}

async fn one_whose_asker_is_still_to_be_told_is_loaded_however_long_ago_it_ended<
    T: StoreUnderTest,
>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let changed = |character, at, reached| {
        let question = bare(character);
        let sent = |answer, at| Sent {
            given: given(&question, vec![answer]),
            at: later(at),
        };
        // It has the words that say in a document that one waits.
        let quoted = words(&[], r#""reached":"not-yet""#);
        let first = Some(sent(quoted, 1));
        let ended = Some((How::Answered, later(at)));
        let kept = KeptQuestion::new(question.clone(), first, ended).expect("a question");
        let change = Change {
            sent: sent(number(1), at + 1),
            reached,
        };
        kept.with_changes(vec![change]).expect("a change to keep")
    };
    let waits = changed('a', 10, Reached::NotYet);
    let told = changed('b', 11, Reached::ItsSession);
    let last = changed('c', 12, Reached::NotYet);
    save(store, &[waits.clone(), told.clone(), last.clone()]).await;

    assert_eq!(loaded(store, 0).await, [waits.clone(), last.clone()]);
    assert_eq!(
        loaded(store, 1).await,
        [waits.clone(), last.clone()],
        "once"
    );
    assert_eq!(loaded(store, 10).await, [waits, told, last]);
}

async fn of_a_question_that_was_deleted_its_id_alone_stays<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let [a, b, c] = [('a', 1), ('b', 2), ('c', 3)].map(|(name, at)| over_at(name, later(at)));
    save(store, &[a.clone(), b, c.clone()]).await;
    under_test.damage(&named('c')).await;

    // One that is not there may have been asked while nothing was kept.
    for gone in ['b', 'c', 'd', 'b'] {
        assert_eq!(store.delete(&named(gone)).await, Ok(()));
    }

    let mut loaded = store.load(10).await.expect("loaded");
    loaded.deleted.sort();
    let expected = LoadedQuestions {
        questions: vec![a.clone()],
        unreadable: Vec::new(),
        deleted: ['b', 'c', 'd'].map(named).into(),
    };
    assert_eq!(loaded, expected);
    assert_eq!(store.one(&named('b')).await, Ok(None));
    assert_eq!(page(store, None, 10).await.rows, rows([a]));
}

async fn pages_follow_one_another_the_last_first<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    // They are saved in another order than that in which they ended, and two ended in one moment.
    let a_moment = TimeDelta::nanoseconds(1);
    let [a, b, c, d, e] = [
        over_at('a', later(20)),
        over_at('b', later(10)),
        over_at('c', later(20)),
        over_at('d', later(20) + a_moment),
        over_at('e', later(20) - a_moment),
    ];
    let all = [a.clone(), b.clone(), c.clone(), d.clone(), e.clone()];
    save(store, &all).await;
    save(store, &[asked('f')]).await;

    let first = page(store, None, 2).await;
    assert_eq!(first.rows, rows([d.clone(), c.clone()]));
    assert_eq!(first.older, Some(named('c')));
    let second = page(store, Some('c'), 2).await;
    assert_eq!(second.rows, rows([a.clone(), e.clone()]));
    assert_eq!(second.older, Some(named('e')));
    let third = page(store, Some('e'), 2).await;
    assert_eq!((third.rows, third.older), (rows([b.clone()]), None));
    let past_the_end = page(store, Some('b'), 2).await;
    assert_eq!((past_the_end.rows, past_the_end.older), (Vec::new(), None));
    let all = page(store, None, 5).await;
    assert_eq!((all.rows, all.older), (rows([d, c, a, e, b]), None));
}

async fn a_page_after_a_question_that_is_not_in_the_log_is_none<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    save(store, &[answered('a'), over_at('b', later(1))]).await;

    for before in ['a', 'c'] {
        let page: Result<_, QuestionStoreError> = store.page(Some(&named(before)), 10).await;
        assert_eq!(page, Ok(None));
    }
}

async fn a_question_that_is_damaged_holds_up_no_other<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = over_at('a', later(1));
    let last = over_at('c', later(3));
    save(
        store,
        &[first.clone(), over_at('b', later(2)), last.clone()],
    )
    .await;
    save(store, &[asked('d'), answered('e')]).await;

    under_test.damage(&named('b')).await;
    under_test.damage(&named('d')).await;

    let mut loaded = store.load(10).await.expect("loaded");
    let id = |it: &KeptQuestion| it.question().id.clone();
    loaded.questions.sort_by_key(id);
    let questions = vec![first.clone(), last.clone(), answered('e')];
    let unreadable = vec![named('d')];
    let expected = LoadedQuestions {
        questions,
        unreadable,
        deleted: Vec::new(),
    };
    assert_eq!(loaded, expected, "the log says what of it cannot be read");
    let two = page(store, None, 2).await;
    assert_eq!(two.rows[..1], rows([last]));
    let damaged = |row: &LogRow| matches!(row, LogRow::Unreadable { id, .. } if *id == named('b'));
    assert!(damaged(&two.rows[1]), "{:?}", two.rows[1]);
    assert_eq!(two.older, Some(named('b')));
    assert_eq!(page(store, Some('b'), 2).await.rows, rows([first]));
}

#[cfg(test)]
mod tests {
    use komrade_questions::MemoryQuestionStore;

    use super::*;

    struct InMemory(MemoryQuestionStore);

    impl StoreUnderTest for InMemory {
        type Store = MemoryQuestionStore;

        async fn new() -> Self {
            Self(MemoryQuestionStore::new())
        }

        fn store(&self) -> &MemoryQuestionStore {
            &self.0
        }

        async fn damage(&self, id: &QuestionId) {
            self.0.make_unreadable(id.clone());
        }
    }

    #[tokio::test]
    async fn the_store_in_memory_passes() {
        check::<InMemory>().await;
    }
}
