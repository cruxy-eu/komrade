//! What every [`MailStore`] does, as one check: the store in memory and the archive on SQLite both pass it.
//!
//! ```ignore
//! komrade_walkie_talkie_conformance::check::<MyStoreUnderTest>().await;
//! ```

use std::collections::BTreeSet;
use std::num::NonZeroU64;

use chrono::{DateTime, TimeDelta, Utc};
use komrade_kernel::{Address, MailMark, MessageId, SafehouseId};
use komrade_walkie_talkie::{
    Among, Body, Entry, Envelope, Follows, Handed, Holder, InList, KeptReplies, KeptReply,
    KeptSafehouse, Kind, LastMessage, LastOf, ListFilter, ListOf, MailBook, MailChanges, MailOf,
    MailStore, MailStoreError, Mailbox, Message, MessageSummary, NewMessage, OpenToReply, Origin,
    Reader, RepliedTo, RequestId, Scope, ScopePage, Since, Subject, Wakes, Writer,
};

/// The store to check, made empty for each part of the check.
pub trait StoreUnderTest {
    type Store: MailStore;

    /// A new store that has kept nothing, with whatever it needs to live.
    fn new() -> impl Future<Output = Self>;

    fn store(&self) -> &Self::Store;

    /// Has what is kept of the message `id` be nothing that this build reads. Who sent and received it is known still.
    fn damage_message(&self, id: &MessageId) -> impl Future<Output = ()>;

    /// Has the body alone of the message `id` be nothing that this build reads.
    fn damage_body(&self, id: &MessageId) -> impl Future<Output = ()>;

    /// Has what the sender of the message `id` was called be nothing that this build reads. Who it was is known still.
    fn damage_sender(&self, id: &MessageId) -> impl Future<Output = ()>;

    /// Has who sent the message `id` be nothing that this build reads.
    fn damage_writer(&self, id: &MessageId) -> impl Future<Output = ()>;

    /// Has the mailbox that is kept of `holder` be nothing that this build reads.
    fn damage_mailbox(&self, holder: &Holder) -> impl Future<Output = ()>;
}

/// Runs every part of the check, each on a store of its own, and panics at the first that fails.
pub async fn check<T: StoreUnderTest>() {
    an_empty_store_holds_nothing::<T>().await;
    a_message_is_kept_whole_whatever_it_is::<T>().await;
    a_safehouse_grows_in_the_order_in_which_its_messages_are_kept::<T>().await;
    mail_is_there_only_for_whoever_sees_it::<T>().await;
    a_request_is_found_by_its_writer_alone::<T>().await;
    the_replies_to_a_message_are_found_with_who_wrote_them::<T>().await;
    a_damaged_message_may_be_a_reply_to_one_before_it::<T>().await;
    a_damaged_text_keeps_no_message_from_a_reply::<T>().await;
    a_message_of_a_sender_that_is_not_known_is_replied_to_by_nobody::<T>().await;
    whoever_is_in_the_safehouse_of_a_message_of_nobody_is_known_still::<T>().await;
    what_nobody_is_known_to_have_sent_is_nobodys::<T>().await;
    a_mailbox_replaces_the_one_before_and_no_other::<T>().await;
    a_save_is_kept_whole_or_not_at_all::<T>().await;
    a_list_has_the_newest_message_first::<T>().await;
    a_list_has_what_its_filter_lets_through::<T>().await;
    a_list_of_a_scope_has_each_safehouse_with_a_message_in_it::<T>().await;
    a_list_says_how_the_last_message_begins_when_it_is_asked::<T>().await;
    a_last_message_without_its_body_is_a_damaged_one::<T>().await;
    mail_is_its_holders_whatever_they_are_called::<T>().await;
    a_workspace_holds_mail_apart_from_the_one_that_had_its_address::<T>().await;
    a_message_is_kept_with_every_mailbox_or_not_at_all::<T>().await;
    what_is_damaged_is_an_error_and_holds_up_nothing_else::<T>().await;
    the_messages_of_a_scope_follow_one_another::<T>().await;
}

const API: &str = "claude@kp/0.19/api";
const MAIN: &str = "claude@kp/0.19/main";
const ME: &str = "tom";

fn address(text: &str) -> Address {
    text.parse().expect("an address")
}

fn mark() -> MailMark {
    MailMark::new("7f3a9c").expect("a mark")
}

fn number(number: u64) -> NonZeroU64 {
    NonZeroU64::new(number).expect("a number")
}

fn message_id(of: u64) -> MessageId {
    MessageId::new(mark(), number(of))
}

fn safehouse_id(of: u64) -> SafehouseId {
    SafehouseId::new(mark(), number(of))
}

fn request(of: u64) -> RequestId {
    RequestId::new(&format!("r-{of:08}")).expect("a request ID")
}

fn sent_at(of: u64) -> DateTime<Utc> {
    // A clock that is set back does not change the order in which messages were kept.
    let seconds = i64::try_from(of).expect("a small number");
    DateTime::UNIX_EPOCH + TimeDelta::days(1) - TimeDelta::seconds(seconds)
}

/// Me, or the session that is at `address` in these checks.
fn writer(address: &str) -> Writer {
    if address == ME {
        return Writer::Me;
    }
    Writer::Session { id: address.into() }
}

/// Whoever is at `address` in these checks.
fn holder(address: &str) -> Holder {
    Holder::from(&writer(address))
}

/// The message with the number `of`, which opens a safehouse, or goes on in that of another one.
fn message(of: u64, from: &str, to: &str, after: Option<&Message>) -> Message {
    Message {
        id: message_id(of),
        safehouse: after.map_or_else(|| safehouse_id(of), |it| it.safehouse.clone()),
        from: address(from),
        by: writer(from),
        to: address(to),
        holder: holder(to),
        typed_to: Some(format!("as typed: {to}")),
        kind: Kind::Note,
        subject: Some(Subject::new(&format!("Message {of}")).expect("a subject")),
        body: Body::new("One line.\n\n\t> \"Another\" one, with 'quotes' and é.\n")
            .expect("a body"),
        follows: after.map(|it| Follows::Last(it.id.clone())),
        request: request(of),
        sent_at: sent_at(of),
    }
}

/// The save that keeps `message`, and nothing else.
fn sending(message: &Message) -> MailChanges {
    MailChanges {
        sent: Some(NewMessage {
            book: MailBook {
                mark: mark(),
                last: message.id.number(),
            },
            message: message.clone(),
        }),
        mailboxes: Vec::new(),
    }
}

async fn keep(store: &impl MailStore, messages: &[&Message]) {
    for message in messages {
        let kept = store.save(&sending(message)).await;
        kept.expect("a message is kept");
    }
}

fn entry(of: &Message) -> Entry {
    Entry {
        message: of.id.clone(),
        safehouse: of.safehouse.clone(),
        from: of.from.clone(),
        by: of.by.clone(),
        // Both, so that a store has to keep which it is.
        wakes: match of.id.number().get() % 2 {
            0 => Wakes::Nobody,
            _ => Wakes::AnIdleAgent,
        },
        position: of.id.number().get(),
    }
}

fn all_of(of: &str) -> ListFilter {
    ListFilter {
        of: ListOf::Mail(MailOf::Holders(vec![holder(of)])),
        among: Among::All,
        most: 10,
        last: LastOf::LeftOut,
    }
}

async fn listed(store: &impl MailStore, filter: &ListFilter) -> Vec<SafehouseId> {
    let listed = store.list(filter).await.expect("the store lists");
    let ids = listed.into_iter().map(|it| match it {
        InList::Safehouse(safehouse) => safehouse.id,
        InList::Unreadable { id } => panic!("`{id}` cannot be read"),
    });
    ids.collect()
}

async fn an_empty_store_holds_nothing<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();

    assert_eq!(store.book().await, Ok(None), "it has no book");
    assert_eq!(store.message(&message_id(1)).await, Ok(None));
    assert_eq!(
        store.safehouse(&safehouse_id(1), &Reader::Everything).await,
        Ok(None)
    );
    let of_message = store
        .safehouse_of(&message_id(1), &Reader::Everything)
        .await;
    assert_eq!(of_message, Ok(None));
    assert_eq!(store.sent_with(&writer(ME), &request(1)).await, Ok(None));
    assert_eq!(
        store.mailbox(&Holder::Me).await,
        Ok(Mailbox::empty(Holder::Me)),
        "whoever has nothing kept has an empty mailbox"
    );
    assert_eq!(listed(store, &all_of(ME)).await, []);
}

async fn a_message_is_kept_whole_whatever_it_is<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = Message {
        kind: Kind::Escalation,
        ..message(1, API, ME, None)
    };
    // A reply has no subject.
    let reply = Message {
        follows: Some(Follows::Reply(RepliedTo {
            message: first.id.clone(),
            from: first.from.clone(),
        })),
        subject: None,
        body: Body::default(),
        typed_to: None,
        ..message(2, ME, API, Some(&first))
    };
    let messages = [first, reply];
    keep(store, &messages.iter().collect::<Vec<_>>()).await;

    for message in &messages {
        assert_eq!(
            store.message(&message.id).await,
            Ok(Some(message.clone())),
            "a message is read as it was kept"
        );
    }
    let book = store.book().await.expect("the store has a book");
    let last = MailBook {
        mark: mark(),
        last: number(2),
    };
    assert_eq!(book, Some(last), "the book has the last number");
}

async fn a_safehouse_grows_in_the_order_in_which_its_messages_are_kept<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = message(1, API, MAIN, None);
    let other = message(2, API, ME, None);
    let second = message(3, MAIN, API, Some(&first));
    let third = message(12, API, MAIN, Some(&second));
    keep(store, &[&first, &other, &second, &third]).await;

    for reader in [Reader::Everything, Reader::These(vec![holder(MAIN)])] {
        let safehouse = store.safehouse(&first.safehouse, &reader).await;
        let safehouse = safehouse.expect("the store reads it").expect("it was kept");
        assert_eq!(
            safehouse.messages().collect::<Vec<_>>(),
            [&first, &second, &third],
            "the messages of one safehouse are read in the order in which they were kept"
        );
    }
}

async fn mail_is_there_only_for_whoever_sees_it<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = message(1, API, MAIN, None);
    let second = message(2, MAIN, ME, Some(&first));
    keep(store, &[&first, &second]).await;

    let one = |of: &str| Reader::These(vec![holder(of)]);
    let readers = [
        (Reader::Everything, [true, true]),
        (one(MAIN), [true, true]),
        (one(API), [true, false]),
        (one("claude@kp/other"), [false, false]),
        (
            Reader::These(vec![holder("claude@kp/other"), Holder::Me]),
            [false, true],
        ),
    ];
    for (reader, sees) in readers {
        for (message, sees) in [&first, &second].into_iter().zip(sees) {
            let safehouse = store.safehouse_of(&message.id, &reader).await;
            let expected = sees.then(|| first.safehouse.clone());
            assert_eq!(safehouse, Ok(expected), "{reader:?}: {}", message.id);
        }
        let safehouse = store.safehouse(&first.safehouse, &reader).await;
        let safehouse = safehouse.expect("the store reads it");
        assert_eq!(
            safehouse.map_or(0, |it| it.count()),
            if sees.contains(&true) { 2 } else { 0 },
            "{reader:?}: a safehouse is whole, or not there"
        );
    }
}

async fn a_request_is_found_by_its_writer_alone<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let mine = message(1, ME, API, None);
    let theirs = Message {
        request: mine.request.clone(),
        ..message(2, API, ME, None)
    };
    // The session was renamed before it sent this, and another one has its former address.
    let renamed = Message {
        by: writer(API),
        ..message(3, "worker@kp/0.19/api", ME, None)
    };
    keep(store, &[&mine, &theirs, &renamed]).await;

    let found = async |from: &str, of: &RequestId| {
        let found = store.sent_with(&writer(from), of).await;
        found.expect("the store looks").map(|it| it.id)
    };
    assert_eq!(found(ME, &mine.request).await, Some(mine.id.clone()));
    assert_eq!(found(API, &mine.request).await, Some(theirs.id.clone()));
    assert_eq!(found(API, &renamed.request).await, Some(renamed.id.clone()));
    assert_eq!(found(MAIN, &mine.request).await, None);
    assert_eq!(found(ME, &request(2)).await, None);
}

/// The message with the number `of` as a reply to `to`, from `from`. It goes to whoever wrote that, or where that went.
fn reply(of: u64, from: &str, to: &Message) -> Message {
    let recipient = if to.by == writer(from) {
        to.to.to_string()
    } else {
        to.from.to_string()
    };
    Message {
        subject: None,
        follows: Some(Follows::Reply(RepliedTo {
            message: to.id.clone(),
            from: to.from.clone(),
        })),
        ..message(of, from, &recipient, Some(to))
    }
}

fn kept_reply(message: &Message) -> KeptReply {
    KeptReply::Reply {
        id: message.id.clone(),
        by: message.by.clone(),
    }
}

async fn the_replies_to_a_message_are_found_with_who_wrote_them<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let asked = message(1, API, MAIN, None);
    let more = reply(2, API, &asked);
    let to_more = reply(3, MAIN, &more);
    let aside = message(4, MAIN, API, Some(&asked));
    let first = reply(5, MAIN, &asked);
    let second = reply(6, ME, &asked);
    let elsewhere = message(7, MAIN, API, None);
    keep(
        store,
        &[&asked, &more, &to_more, &aside, &first, &second, &elsewhere],
    )
    .await;

    let found = store.replies_to(&asked.id).await;
    let expected = KeptReplies {
        origin: Origin::Read { by: writer(API) },
        replies: vec![kept_reply(&more), kept_reply(&first), kept_reply(&second)],
    };
    assert_eq!(found, Ok(Some(expected)));
    let none = KeptReplies {
        origin: Origin::Read { by: writer(MAIN) },
        replies: Vec::new(),
    };
    assert_eq!(store.replies_to(&elsewhere.id).await, Ok(Some(none)));
    assert_eq!(store.replies_to(&message_id(9)).await, Ok(None));
}

async fn a_damaged_message_may_be_a_reply_to_one_before_it<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let before = message(1, MAIN, API, None);
    let asked = message(2, API, MAIN, Some(&before));
    let to_another = message(3, MAIN, ME, Some(&asked));
    let answer = reply(4, ME, &asked);
    keep(store, &[&before, &asked, &to_another, &answer]).await;
    // It is known still who sent the one that is asked about.
    for damaged in [&before, &asked, &to_another] {
        under_test.damage_message(&damaged.id).await;
    }

    let found = store.replies_to(&asked.id).await;
    let unreadable = KeptReply::Unreadable {
        id: to_another.id.clone(),
        by: Some(writer(MAIN)),
        holder: Some(Holder::Me),
    };
    let expected = KeptReplies {
        origin: Origin::Read { by: writer(API) },
        replies: vec![unreadable, kept_reply(&answer)],
    };
    assert_eq!(found, Ok(Some(expected.clone())));

    // Its text is not needed to know that it is one.
    under_test.damage_body(&answer.id).await;
    let found = store.replies_to(&asked.id).await;
    assert_eq!(found, Ok(Some(expected)), "it reads no body");
}

async fn a_damaged_text_keeps_no_message_from_a_reply<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = message(1, API, MAIN, None);
    let aside = message(2, ME, API, Some(&first));
    let answer = reply(3, MAIN, &first);
    let elsewhere = message(4, MAIN, API, None);
    keep(store, &[&first, &aside, &answer, &elsewhere]).await;
    under_test.damage_message(&first.id).await;
    under_test.damage_message(&aside.id).await;
    under_test.damage_body(&answer.id).await;

    let open = |message: &Message, others: &[[&str; 2]]| {
        let others = others.iter().map(|ends| ends.map(holder).to_vec());
        Some(OpenToReply::new(Envelope::from(message), others))
    };
    let main = Reader::These(vec![holder(MAIN)]);
    let api = Reader::These(vec![holder(API)]);
    let of_first = open(&first, &[[ME, API], [MAIN, API]]);
    let of_answer = open(&answer, &[[API, MAIN], [ME, API]]);
    for (message, reader, found) in [
        (&first, &Reader::Everything, of_first.clone()),
        (&first, &main, of_first),
        (&answer, &api, of_answer),
        (&elsewhere, &Reader::Everything, open(&elsewhere, &[])),
        // They see another message of that safehouse, and not this one.
        (&aside, &main, None),
    ] {
        assert_eq!(store.open_to_reply(&message.id, reader).await, Ok(found));
    }
    let none = store
        .open_to_reply(&message_id(9), &Reader::Everything)
        .await;
    assert_eq!(none, Ok(None));
}

async fn a_message_of_a_sender_that_is_not_known_is_replied_to_by_nobody<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let asked = message(1, API, MAIN, None);
    let answer = reply(2, MAIN, &asked);
    keep(store, &[&asked, &answer]).await;
    under_test.damage_sender(&asked.id).await;

    let main = Reader::These(vec![holder(MAIN)]);
    let me = Reader::These(vec![Holder::Me]);
    let refused = store.open_to_reply(&asked.id, &main).await;
    assert!(matches!(refused, Err(MailStoreError::Unreadable { .. })));
    assert_eq!(store.open_to_reply(&asked.id, &me).await, Ok(None));
    let found = store.replies_to(&asked.id).await;
    let found = found.expect("the store reads").expect("it is there");
    assert_eq!(found.replies, [kept_reply(&answer)], "it came before");
    match found.origin {
        Origin::Unreadable { by, holders, .. } => {
            assert_eq!(by, Some(writer(API)));
            assert_eq!(holders, [API, MAIN].map(holder).into());
        }
        Origin::Read { .. } => panic!("its sender cannot be read"),
    }
}

async fn whoever_is_in_the_safehouse_of_a_message_of_nobody_is_known_still<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let asked = message(1, API, MAIN, None);
    let aside = message(2, ME, MAIN, Some(&asked));
    keep(store, &[&asked, &aside]).await;
    under_test.damage_writer(&asked.id).await;

    let api = Reader::These(vec![holder(API)]);
    assert_eq!(store.open_to_reply(&asked.id, &api).await, Ok(None));
    let found = store.replies_to(&asked.id).await;
    let found = found.expect("the store reads").expect("it is there");
    match found.origin {
        Origin::Unreadable { by, holders, .. } => {
            assert_eq!(by, None);
            assert_eq!(holders, [ME, MAIN].map(holder).into());
        }
        Origin::Read { .. } => panic!("nobody knows who sent it"),
    }
}

async fn what_nobody_is_known_to_have_sent_is_nobodys<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let asked = message(1, API, MAIN, None);
    let answer = reply(2, ME, &asked);
    keep(store, &[&asked, &answer]).await;
    under_test.damage_writer(&answer.id).await;

    let found = store.replies_to(&asked.id).await;
    let unreadable = KeptReply::Unreadable {
        id: answer.id.clone(),
        by: None,
        holder: Some(holder(API)),
    };
    let expected = KeptReplies {
        origin: Origin::Read { by: writer(API) },
        replies: vec![unreadable],
    };
    assert_eq!(found, Ok(Some(expected)));
    let sent = store.sent_with(&writer(ME), &answer.request).await;
    assert_eq!(sent, Ok(None));
    let me = Reader::These(vec![Holder::Me]);
    assert_eq!(store.safehouse_of(&answer.id, &me).await, Ok(None));
    assert_eq!(store.safehouse(&asked.safehouse, &me).await, Ok(None));
}

async fn a_mailbox_replaces_the_one_before_and_no_other<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let (one, two) = (message(1, API, ME, None), message(2, MAIN, ME, None));
    let mailbox = |of: &str, entries: Vec<Entry>, checks: Vec<Handed>| {
        Mailbox::from_parts(holder(of), entries, checks).expect("a mailbox")
    };
    let mine = mailbox(
        ME,
        vec![entry(&one), entry(&two)],
        vec![Handed {
            request: request(7),
            messages: vec![two.id.clone()],
        }],
    );
    let of_api = mailbox(API, vec![entry(&one)], Vec::new());
    let save = async |mailboxes: Vec<Mailbox>| {
        let changes = MailChanges {
            sent: None,
            mailboxes,
        };
        store.save(&changes).await.expect("the mailboxes are kept");
    };

    save(vec![mine.clone(), of_api.clone()]).await;
    assert_eq!(store.mailbox(&Holder::Me).await, Ok(mine));
    assert_eq!(store.mailbox(&holder(API)).await, Ok(of_api.clone()));

    let read = Mailbox::empty(Holder::Me);
    save(vec![read.clone()]).await;
    assert_eq!(
        store.mailbox(&Holder::Me).await,
        Ok(read),
        "a mailbox is replaced whole"
    );
    assert_eq!(store.mailbox(&holder(API)).await, Ok(of_api));
    assert_eq!(store.book().await, Ok(None), "no message was kept");
}

async fn a_save_is_kept_whole_or_not_at_all<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = message(5, API, ME, None);
    let with_mailbox = |message: &Message| {
        let entries = vec![entry(message)];
        MailChanges {
            mailboxes: vec![
                Mailbox::from_parts(Holder::Me, entries, Vec::new()).expect("a mailbox"),
            ],
            ..sending(message)
        }
    };
    let both = with_mailbox(&first);
    store.save(&both).await.expect("both are kept");
    assert_eq!(
        store.message(&first.id).await,
        Ok(Some(first.clone())),
        "the message is kept with the mailbox"
    );
    assert_eq!(
        store.mailbox(&Holder::Me).await,
        Ok(both.mailboxes[0].clone())
    );

    // The book never goes back, so neither number is given to a message again.
    for used in [5, 4] {
        let again = Message {
            request: request(99),
            ..message(used, MAIN, ME, None)
        };
        let refused = store.save(&with_mailbox(&again)).await;

        assert!(refused.is_err(), "a number that was used is refused");
        assert_eq!(
            store.mailbox(&Holder::Me).await,
            Ok(both.mailboxes[0].clone()),
            "nothing of a save that failed is kept"
        );
        assert_eq!(store.message(&first.id).await, Ok(Some(first.clone())));
        assert_eq!(store.sent_with(&writer(MAIN), &request(99)).await, Ok(None));
    }
    let book = store.book().await.expect("the store has a book");
    assert_eq!(book.map(|it| it.last), Some(number(5)));
}

async fn a_list_has_the_newest_message_first<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = message(1, API, ME, None);
    let second = message(2, MAIN, ME, None);
    let third = message(3, ME, MAIN, Some(&first));
    keep(store, &[&first, &second, &third]).await;

    let listed = store.list(&all_of(ME)).await.expect("the store lists");

    let safehouse = |of: &Message, with: &[&str], messages, last: &Message| {
        InList::Safehouse(Box::new(KeptSafehouse {
            id: of.safehouse.clone(),
            subject: of.subject.clone().expect("a subject"),
            opened_by: of.by.clone(),
            opened_from: of.from.clone(),
            with: with.iter().map(|it| address(it)).collect(),
            messages,
            last_at: last.sent_at,
            last: None,
        }))
    };
    assert_eq!(
        listed,
        [
            safehouse(&first, &[API, MAIN, ME], 2, &third),
            safehouse(&second, &[MAIN, ME], 1, &second),
        ],
        "each has the subject of its first message, who wrote that, everybody in it, and the time of its last"
    );
}

async fn a_list_has_what_its_filter_lets_through<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = message(1, API, ME, None);
    let second = message(2, API, MAIN, None);
    let third = message(3, ME, API, None);
    keep(store, &[&first, &second, &third]).await;

    let ids = |messages: &[&Message]| -> Vec<SafehouseId> {
        messages.iter().map(|it| it.safehouse.clone()).collect()
    };
    let among = |messages: &[&Message], of: &str| ListFilter {
        among: Among::Only(ids(messages).into_iter().collect::<BTreeSet<_>>()),
        ..all_of(of)
    };
    assert_eq!(
        listed(store, &all_of(API)).await,
        ids(&[&third, &second, &first]),
        "both what an address sent and what it received"
    );
    assert_eq!(listed(store, &all_of(ME)).await, ids(&[&third, &first]));
    assert_eq!(listed(store, &all_of("claude@kp/other")).await, []);
    assert_eq!(
        listed(store, &among(&[&first, &second], ME)).await,
        ids(&[&first]),
        "those that are named and that the address is in"
    );
    assert_eq!(listed(store, &among(&[], ME)).await, []);
    let newest_but_the_third = ListFilter {
        among: Among::Without(ids(&[&third]).into_iter().collect()),
        most: 1,
        ..all_of(API)
    };
    assert_eq!(
        listed(store, &newest_but_the_third).await,
        ids(&[&second]),
        "what is left out does not count"
    );
    let two = ListFilter {
        most: 2,
        ..all_of(API)
    };
    assert_eq!(listed(store, &two).await, ids(&[&third, &second]));
}

async fn a_list_of_a_scope_has_each_safehouse_with_a_message_in_it<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let between_agents = message(1, API, MAIN, None);
    let to_me = message(2, API, ME, None);
    let reply = message(3, ME, MAIN, Some(&to_me));
    let elsewhere = message(4, "claude@other/kp/0.19/main", ME, None);
    keep(store, &[&between_agents, &to_me, &reply, &elsewhere]).await;

    let within = |scope: Scope| ListFilter {
        of: ListOf::Scope(scope),
        ..all_of(ME)
    };
    let workspace = |at: &str| Scope::In(at.parse().expect("a workspace"));
    let ids = |messages: &[&Message]| -> Vec<SafehouseId> {
        messages.iter().map(|it| it.safehouse.clone()).collect()
    };
    for (scope, expected) in [
        (workspace("kp/0.19/main"), ids(&[&to_me, &between_agents])),
        (workspace("kp/0.19/none"), vec![]),
        (Scope::Of(Writer::Me), ids(&[&elsewhere, &to_me])),
        (
            Scope::Called(address(MAIN)),
            ids(&[&to_me, &between_agents]),
        ),
        (Scope::Safehouse(to_me.safehouse.clone()), ids(&[&to_me])),
        (
            Scope::Everything,
            ids(&[&elsewhere, &to_me, &between_agents]),
        ),
    ] {
        assert_eq!(
            listed(store, &within(scope.clone())).await,
            expected,
            "{scope:?}"
        );
    }
}

async fn a_list_says_how_the_last_message_begins_when_it_is_asked<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = message(1, API, ME, None);
    let last = Message {
        body: Body::new("ééééé éé, komrade").expect("a body"),
        ..message(2, ME, API, Some(&first))
    };
    keep(store, &[&first, &last]).await;
    let asked = ListFilter {
        last: LastOf::Beginning { characters: 8 },
        ..all_of(ME)
    };
    let the_only = async |filter: &ListFilter| {
        let mut listed = store.list(filter).await.expect("the store lists");
        assert_eq!(listed.len(), 1);
        listed.remove(0)
    };

    let InList::Safehouse(readable) = the_only(&asked).await else {
        panic!("it can be read")
    };
    let read = LastMessage::Read {
        summary: Box::new(MessageSummary::from(&last)),
        beginning: Body::new("ééééé éé").expect("a body"),
    };
    assert_eq!(readable.last, Some(read));

    under_test.damage_message(&last.id).await;
    let InList::Safehouse(damaged) = the_only(&asked).await else {
        panic!("the safehouse is there with a damaged last message")
    };
    assert_eq!(
        *damaged,
        KeptSafehouse {
            last_at: first.sent_at,
            last: Some(LastMessage::Unreadable),
            ..*readable
        }
    );
    let left_out = the_only(&all_of(ME)).await;
    let id = first.safehouse.clone();
    assert_eq!(left_out, InList::Unreadable { id }, "it is said there too");
}

async fn a_last_message_without_its_body_is_a_damaged_one<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = message(1, API, ME, None);
    let last = message(2, ME, API, Some(&first));
    keep(store, &[&first, &last]).await;
    under_test.damage_body(&last.id).await;

    let asked = ListFilter {
        last: LastOf::Beginning { characters: 8 },
        ..all_of(ME)
    };
    let listed = store.list(&asked).await.expect("the store lists");

    let [InList::Safehouse(safehouse)] = listed.as_slice() else {
        panic!("the safehouse is there with a damaged last message")
    };
    assert_eq!(safehouse.last, Some(LastMessage::Unreadable));
    assert_eq!(
        safehouse.last_at, first.sent_at,
        "of the newest that can be read"
    );
}

async fn mail_is_its_holders_whatever_they_are_called<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    // The session of `API` is called `NOW` later, and another one gets the name it had.
    const NOW: &str = "worker@kp/0.19/api";
    let other = || Writer::Session { id: "other".into() };
    let received = message(1, MAIN, API, None);
    let sent = Message {
        by: writer(API),
        ..message(2, NOW, MAIN, None)
    };
    let to_the_other = Message {
        holder: Holder::from(&other()),
        ..message(3, MAIN, API, None)
    };
    let from_the_other = Message {
        by: other(),
        ..message(4, API, ME, None)
    };
    keep(store, &[&received, &sent, &to_the_other, &from_the_other]).await;

    let ids = |messages: &[&Message]| -> Vec<SafehouseId> {
        messages.iter().map(|it| it.safehouse.clone()).collect()
    };
    let of = |of: MailOf| ListFilter {
        of: ListOf::Mail(of),
        ..all_of(ME)
    };
    let at = |called: &str, now: Option<Holder>| {
        of(MailOf::Address {
            address: address(called),
            now,
        })
    };
    assert_eq!(listed(store, &all_of(API)).await, ids(&[&sent, &received]));
    assert_eq!(
        listed(store, &of(MailOf::Holders(vec![Holder::from(&other())]))).await,
        ids(&[&from_the_other, &to_the_other]),
        "and nothing of the one that had its address before"
    );
    assert_eq!(
        listed(store, &at(API, None)).await,
        ids(&[&from_the_other, &to_the_other, &received]),
        "an address has the mail of everybody who had it"
    );
    assert_eq!(
        listed(store, &at(NOW, Some(holder(API)))).await,
        ids(&[&sent, &received]),
        "and all of whoever has it now"
    );

    let holders = async |called: &str| {
        let holders = store.holders_at(&address(called)).await;
        holders.expect("the store looks")
    };
    let both = BTreeSet::from([holder(API), Holder::from(&other())]);
    assert_eq!(holders(API).await, both);
    assert_eq!(holders(NOW).await, BTreeSet::from([holder(API)]));
    assert_eq!(holders("nobody@kp/0.19/api").await, BTreeSet::new());
}

async fn a_workspace_holds_mail_apart_from_the_one_that_had_its_address<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    const WORKSPACE: &str = "kp/0.19/main";
    let placed = |placed_at: Option<DateTime<Utc>>| Holder::Workspace {
        address: WORKSPACE.parse().expect("a workspace"),
        placed_at,
    };
    let (before, now) = (placed(None), placed(Some(sent_at(1))));
    let to = |of: u64, holder: &Holder| Message {
        holder: holder.clone(),
        ..message(of, API, WORKSPACE, None)
    };
    let (first, second) = (to(1, &before), to(2, &now));
    let own = message(3, API, MAIN, None);
    keep(store, &[&first, &second, &own]).await;
    for (holder, message) in [(&before, &first), (&now, &second)] {
        let entries = vec![entry(message)];
        let mailbox = Mailbox::from_parts(holder.clone(), entries, Vec::new()).expect("a mailbox");
        let changes = MailChanges {
            sent: None,
            mailboxes: vec![mailbox.clone()],
        };
        store.save(&changes).await.expect("the mailbox is kept");
        assert_eq!(store.mailbox(holder).await, Ok(mailbox));
        assert_eq!(
            store.message(&message.id).await,
            Ok(Some(message.clone())),
            "it is kept whose it is"
        );
        let filter = ListFilter {
            of: ListOf::Mail(MailOf::Holders(vec![holder.clone()])),
            ..all_of(ME)
        };
        let ids = [message.safehouse.clone()];
        assert_eq!(listed(store, &filter).await, ids);
    }

    assert_eq!(
        store.holders_at(&address(WORKSPACE)).await,
        Ok(BTreeSet::from([before, now.clone()]))
    );
    let both = ListFilter {
        of: ListOf::Mail(MailOf::Holders(vec![holder(MAIN), now])),
        ..all_of(ME)
    };
    assert_eq!(
        listed(store, &both).await,
        [own.safehouse, second.safehouse],
        "the mail of several is listed as one"
    );
}

async fn a_message_is_kept_with_every_mailbox_or_not_at_all<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = message(1, API, MAIN, None);
    let unread =
        Mailbox::from_parts(holder(MAIN), vec![entry(&first)], Vec::new()).expect("a mailbox");
    let sent = MailChanges {
        mailboxes: vec![unread.clone()],
        ..sending(&first)
    };
    store.save(&sent).await.expect("it is kept");
    let replying = |reply: &Message| {
        let entries = vec![entry(reply)];
        let to = Mailbox::from_parts(holder(API), entries, Vec::new()).expect("a mailbox");
        MailChanges {
            mailboxes: vec![to, Mailbox::empty(holder(MAIN))],
            ..sending(reply)
        }
    };

    let used = replying(&message(1, MAIN, API, None));
    assert!(store.save(&used).await.is_err(), "its number was used");
    assert_eq!(store.mailbox(&holder(MAIN)).await, Ok(unread));
    let of_the_other = store.mailbox(&holder(API)).await;
    assert_eq!(of_the_other, Ok(Mailbox::empty(holder(API))));

    let reply = replying(&message(2, MAIN, API, Some(&first)));
    store.save(&reply).await.expect("the reply is kept");
    for mailbox in &reply.mailboxes {
        let kept = store.mailbox(mailbox.holder()).await;
        assert_eq!(kept.as_ref(), Ok(mailbox), "each is kept with the message");
    }
}

async fn what_is_damaged_is_an_error_and_holds_up_nothing_else<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let first = message(1, API, ME, None);
    let second = message(2, API, ME, None);
    let entries = vec![entry(&first)];
    let mine = Mailbox::from_parts(Holder::Me, entries, Vec::new()).expect("a mailbox");
    let with_mailbox = MailChanges {
        mailboxes: vec![mine],
        ..sending(&first)
    };
    store.save(&with_mailbox).await.expect("it is kept");
    keep(store, &[&second]).await;

    under_test.damage_message(&first.id).await;
    under_test.damage_mailbox(&Holder::Me).await;

    fn is_unreadable<A>(read: Result<A, MailStoreError>) -> bool {
        matches!(read, Err(MailStoreError::Unreadable { .. }))
    }
    assert!(is_unreadable(store.message(&first.id).await));
    let again = store.sent_with(&writer(API), &first.request).await;
    assert!(is_unreadable(again), "it is not said that nothing was sent");
    let mailbox = store.mailbox(&Holder::Me).await;
    assert!(is_unreadable(mailbox), "it is no empty mailbox");
    for (reader, sees) in [
        (Reader::Everything, true),
        (Reader::These(vec![holder(API)]), true),
        (Reader::These(vec![holder(MAIN)]), false),
    ] {
        let place = store.safehouse_of(&first.id, &reader).await;
        assert_eq!(place, Ok(sees.then(|| first.safehouse.clone())));
        let safehouse = store.safehouse(&first.safehouse, &reader).await;
        if sees {
            assert!(is_unreadable(safehouse), "{reader:?}");
        } else {
            assert_eq!(safehouse, Ok(None), "nobody else learns that it is there");
        }
    }

    assert_eq!(store.message(&second.id).await, Ok(Some(second.clone())));
    let listed = store.list(&all_of(ME)).await.expect("the store lists");
    let [InList::Safehouse(readable), InList::Unreadable { id }] = listed.as_slice() else {
        panic!("the one that cannot be read is named: {listed:?}")
    };
    assert_eq!((&readable.id, id), (&second.safehouse, &first.safehouse));
}

/// The positions in `page`, of those that can be read and of those that cannot.
fn positions(page: &ScopePage) -> Vec<(u64, bool)> {
    let messages = page.messages.iter();
    messages
        .map(|it| (it.position, it.message.is_some()))
        .collect()
}

async fn the_messages_of_a_scope_follow_one_another<T: StoreUnderTest>() {
    let under_test = T::new().await;
    let store = under_test.store();
    let nothing = store.page(&Scope::Everything, Since::Last(3), 10).await;
    let nothing = nothing.expect("an empty store has a page");
    assert_eq!((nothing.after, nothing.newest, nothing.left), (0, None, 0));
    assert_eq!(positions(&nothing), []);

    let first = message(1, API, MAIN, None);
    let to_me = message(2, API, ME, None);
    let reply = message(3, MAIN, API, Some(&first));
    let to_workspace = Message {
        to: address("kp/0.19/main"),
        holder: Holder::Workspace {
            address: "kp/0.19/main".parse().expect("a workspace"),
            placed_at: None,
        },
        ..message(5, ME, MAIN, None)
    };
    // The session at `MAIN` was renamed, and a workspace has a name that ends as another one does.
    let renamed = Message {
        by: writer(MAIN),
        ..message(6, "worker@kp/0.19/main", ME, None)
    };
    let elsewhere = message(9, "claude@other/kp/0.19/main", ME, None);
    let all = [&first, &to_me, &reply, &to_workspace, &renamed, &elsewhere];
    keep(store, &all).await;
    under_test.damage_message(&reply.id).await;

    let session = |at: &str| Scope::Of(writer(at));
    let workspace = |at: &str| Scope::In(at.parse().expect("a workspace"));
    for (scope, expected) in [
        (Scope::Everything, vec![1, 2, 3, 5, 6, 9]),
        (session(ME), vec![2, 5, 6, 9]),
        (session(MAIN), vec![1, 3, 6]),
        (session(API), vec![1, 2, 3]),
        (workspace("kp/0.19/main"), vec![1, 3, 5, 6]),
        (workspace("kp/0.19/api"), vec![1, 2, 3]),
        (workspace("kp/main"), vec![]),
        (Scope::Called(address(MAIN)), vec![1, 3]),
        (Scope::Safehouse(first.safehouse.clone()), vec![1, 3]),
        (Scope::Safehouse(safehouse_id(77)), vec![]),
    ] {
        let page = store.page(&scope, Since::After(0), 10).await;
        let page = page.expect("the store has a page");
        let expected: Vec<_> = expected.into_iter().map(|it| (it, it != 3)).collect();
        assert_eq!(positions(&page), expected, "{scope:?}");
        assert_eq!(page.newest, expected.last().map(|it| it.0), "{scope:?}");
        assert_eq!(page.left, 0, "{scope:?}");
    }

    let everything = Scope::Everything;
    for (since, most, after, expected, left) in [
        (Since::After(1), 2, 1, vec![2, 3], 3),
        (Since::After(4), 10, 4, vec![5, 6, 9], 0),
        (Since::After(9), 10, 9, vec![], 0),
        (Since::After(40), 10, 40, vec![], 0),
        (Since::After(1), 0, 1, vec![], 5),
        (Since::Last(2), 10, 5, vec![6, 9], 0),
        (Since::Last(4), 2, 2, vec![3, 5], 2),
        (Since::Last(6), 1, 0, vec![1], 5),
        (Since::Last(100), 1, 0, vec![1], 5),
        (Since::Last(0), 10, 9, vec![], 0),
    ] {
        let page = store.page(&everything, since, most).await;
        let page = page.expect("the store has a page");
        let found: Vec<_> = page.messages.iter().map(|it| it.position).collect();
        assert_eq!(
            (page.after, found, page.left, page.newest),
            (after, expected, left, Some(9)),
            "{since:?}, {most} at most"
        );
    }
    let page = store.page(&everything, Since::Last(1), 1).await;
    let page = page.expect("the store has a page");
    assert_eq!(page.messages[0].message.as_ref(), Some(&elsewhere));
}

#[cfg(test)]
mod tests {
    use komrade_walkie_talkie::MemoryMailStore;

    use super::*;

    struct InMemory(MemoryMailStore);

    impl StoreUnderTest for InMemory {
        type Store = MemoryMailStore;

        async fn new() -> Self {
            Self(MemoryMailStore::new())
        }

        fn store(&self) -> &MemoryMailStore {
            &self.0
        }

        async fn damage_message(&self, id: &MessageId) {
            self.0.make_unreadable(id.clone());
        }

        async fn damage_body(&self, id: &MessageId) {
            self.0.make_body_unreadable(id.clone());
        }

        async fn damage_sender(&self, id: &MessageId) {
            self.0.make_sender_unreadable(id.clone());
        }

        async fn damage_writer(&self, id: &MessageId) {
            self.0.make_writer_unreadable(id.clone());
        }

        async fn damage_mailbox(&self, holder: &Holder) {
            self.0.make_mailbox_unreadable(holder.clone());
        }
    }

    #[tokio::test]
    async fn the_store_in_memory_passes() {
        check::<InMemory>().await;
    }
}
