//! What I wrote for a message, and that it is sent once.

use chrono::TimeDelta;
use komrade_hq_mail::replies::{
    ASKS_AGAIN_AFTER, Came, Draft, Outcome, Replies, RepliesEvent, RepliesInput, ReplyCommand,
    RequestNumber, Standing,
};
use komrade_hq_shell::Timestamp;
use komrade_kernel::MessageId;
use komrade_walkie_talkie_api::{MailText, Reaches};

fn at(seconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::seconds(seconds)
}

fn message(number: u64) -> MessageId {
    format!("msg-7f3a9c-{number}").parse().unwrap()
}

fn write(number: u64, words: &str) -> RepliesInput {
    RepliesInput::Command(ReplyCommand::Write {
        message: message(number),
        words: MailText::new(words),
    })
}

fn send(number: u64) -> RepliesInput {
    let message = message(number);
    RepliesInput::Command(ReplyCommand::Send { message })
}

fn let_go(number: u64) -> RepliesInput {
    let message = message(number);
    RepliesInput::Command(ReplyCommand::LetGo { message })
}

fn draft(replies: &Replies) -> &Draft {
    replies.drafts().of(&message(1)).expect("a draft")
}

/// The one reply among `events`.
fn reply(events: &[RepliesEvent]) -> (RequestNumber, String) {
    let mut replies = events.iter().filter_map(|event| match event {
        RepliesEvent::Reply { request, body, .. } => Some((*request, body.as_str().to_owned())),
        _ => None,
    });
    let reply = replies.next().expect("a reply");
    assert_eq!(replies.next(), None);
    reply
}

fn has_a_reply(events: &[RepliesEvent]) -> bool {
    let mut events = events.iter();
    events.any(|it| matches!(it, RepliesEvent::Reply { .. }))
}

fn why() -> String {
    "it is away".to_owned()
}

fn answered(request: RequestNumber, outcome: Outcome) -> RepliesInput {
    RepliesInput::Answered { request, outcome }
}

fn sent() -> Outcome {
    let reaches = Reaches::Me;
    Outcome::Sent { reaches }
}

#[test]
fn what_i_wrote_goes_out_once() {
    let mut replies = Replies::default();
    replies.handle(write(1, "\nNot yet.\n"), at(0));

    let events = replies.handle(send(1), at(0));
    let (request, body) = reply(&events);
    assert_eq!(body, "Not yet.");
    assert_eq!(draft(&replies).standing, Standing::Sending);
    assert_eq!(replies.handle(send(1), at(0)), []);
    assert_eq!(
        replies.handle(write(1, "Something else"), at(0)),
        [],
        "it is closed"
    );

    let events = replies.handle(answered(request, sent()), at(1));
    assert_eq!(replies.drafts().of(&message(1)), None);
    let came = Came::AsSent {
        reaches: Reaches::Me,
    };
    let message = message(1);
    assert!(events.contains(&RepliesEvent::Sent { message, came }));
}

#[test]
fn nothing_is_sent_when_i_have_nothing() {
    let mut replies = Replies::default();
    assert_eq!(replies.handle(send(1), at(0)), []);
    replies.handle(write(1, " \n"), at(0));
    assert_eq!(replies.handle(send(1), at(0)), []);
    replies.handle(write(1, ""), at(0));
    assert_eq!(replies.drafts().of(&message(1)), None);
}

#[test]
fn what_was_not_sent_keeps_its_words_and_says_why_until_i_change_it() {
    for outcome in [
        Outcome::Refused { reason: why() },
        Outcome::NotAsked { reason: why() },
    ] {
        let mut replies = Replies::default();
        replies.handle(write(1, "Yes"), at(0));
        let (first, _) = reply(&replies.handle(send(1), at(0)));

        replies.handle(answered(first, outcome), at(1));

        assert_eq!(draft(&replies).words.as_str(), "Yes");
        assert_eq!(
            draft(&replies).standing,
            Standing::NotSent { reason: why() }
        );
        assert_eq!(replies.wakes_at(), None, "it is not sent by itself");
        assert_eq!(replies.handle(RepliesInput::DaemonHeard, at(2)), []);

        let (second, _) = reply(&replies.handle(send(1), at(3)));
        assert_ne!(first, second);
        replies.handle(answered(second, Outcome::Refused { reason: why() }), at(4));
        replies.handle(write(1, "Yes, please"), at(5));
        assert_eq!(draft(&replies).standing, Standing::Writing);
    }
}

#[test]
fn what_may_be_sent_goes_out_again_as_the_same_request_until_the_daemon_says() {
    let mut replies = Replies::default();
    replies.handle(write(1, "Yes"), at(0));
    let first = reply(&replies.handle(send(1), at(0)));
    let not_known = Outcome::NotKnown { reason: why() };
    replies.handle(answered(first.0, not_known.clone()), at(1));
    let may_be_sent = Standing::MayBeSent { reason: why() };
    assert_eq!(draft(&replies).standing, may_be_sent);
    assert_eq!(replies.handle(write(1, "No"), at(1)), [], "it is closed");

    assert_eq!(replies.wakes_at(), Some(at(1) + ASKS_AGAIN_AFTER));
    assert_eq!(replies.handle(RepliesInput::TimePassed, at(2)), []);
    let again = replies.handle(RepliesInput::TimePassed, at(1) + ASKS_AGAIN_AFTER);
    assert_eq!(reply(&again), first);
    assert_eq!(replies.wakes_at(), None, "an answer may come");

    // That nobody was asked now says nothing of the first try.
    let not_asked = Outcome::NotAsked { reason: why() };
    replies.handle(answered(first.0, not_asked), at(12));
    assert_eq!(draft(&replies).standing, may_be_sent);

    let heard = replies.handle(RepliesInput::DaemonHeard, at(13));
    assert_eq!(reply(&heard), first);
    replies.handle(answered(first.0, sent()), at(14));
    assert_eq!(replies.drafts().of(&message(1)), None);
    assert!(!has_a_reply(
        &replies.handle(RepliesInput::DaemonHeard, at(15))
    ));
}

#[test]
fn each_message_has_a_draft_of_its_own_and_none_is_said_in_debug() {
    let mut replies = Replies::default();
    replies.handle(write(1, "Secret one"), at(0));
    replies.handle(write(2, "Secret two"), at(0));

    let (_, body) = reply(&replies.handle(send(2), at(0)));

    assert_eq!(body, "Secret two");
    assert_eq!(draft(&replies).standing, Standing::Writing);
    assert!(!format!("{replies:?}").contains("Secret"));
}

#[test]
fn what_was_sent_and_is_damaged_keeps_its_words_and_never_goes_out_again() {
    let mut replies = Replies::default();
    replies.handle(write(1, "Yes"), at(0));
    let (request, _) = reply(&replies.handle(send(1), at(0)));

    let events = replies.handle(answered(request, Outcome::Damaged { reason: why() }), at(1));

    let (message, reason) = (message(1), why());
    assert!(events.contains(&RepliesEvent::Damaged { message, reason }));
    assert_eq!(draft(&replies).body().as_str(), "Yes");
    assert_eq!(
        draft(&replies).standing,
        Standing::Damaged { reason: why() }
    );
    assert_eq!(replies.wakes_at(), None);
    for input in [
        RepliesInput::DaemonHeard,
        RepliesInput::TimePassed,
        send(1),
        write(1, "No"),
    ] {
        assert_eq!(replies.handle(input, at(100)), []);
    }

    let body = MailText::new("Yes");
    let (message, let_go) = (self::message(1), replies.handle(let_go(1), at(101)));
    assert!(let_go.contains(&RepliesEvent::LetGo { message, body }));
    assert_eq!(replies.drafts().of(&self::message(1)), None);
}

#[test]
fn i_let_go_of_what_may_be_sent_and_of_nothing_else() {
    let mut replies = Replies::default();
    replies.handle(write(1, "Yes"), at(0));
    assert_eq!(replies.handle(let_go(1), at(0)), [], "I still write it");
    let (request, _) = reply(&replies.handle(send(1), at(0)));
    assert_eq!(replies.handle(let_go(1), at(0)), [], "it is on its way");
    replies.handle(
        answered(request, Outcome::NotKnown { reason: why() }),
        at(1),
    );

    replies.handle(let_go(1), at(2));

    assert_eq!(replies.drafts().of(&message(1)), None);
    assert_eq!(replies.wakes_at(), None);
    assert_eq!(replies.handle(RepliesInput::DaemonHeard, at(3)), []);
    let late = answered(request, sent());
    assert_eq!(replies.handle(late, at(4)), []);
}

/// With a second try of my answer on its way, which has this number.
fn on_its_way_again() -> (Replies, RequestNumber) {
    let mut replies = Replies::default();
    replies.handle(write(1, "Yes"), at(0));
    let (request, _) = reply(&replies.handle(send(1), at(0)));
    let not_known = Outcome::NotKnown { reason: why() };
    replies.handle(answered(request, not_known), at(1));
    let again = replies.handle(RepliesInput::DaemonHeard, at(2));
    assert_eq!(reply(&again).0, request);
    (replies, request)
}

#[test]
fn what_i_let_go_of_while_a_try_was_on_its_way_says_when_it_was_sent_after_all() {
    for outcome in [sent(), Outcome::Damaged { reason: why() }] {
        let (mut replies, request) = on_its_way_again();
        replies.handle(let_go(1), at(3));

        let (message, came) = (message(1), Came::AfterILetGo);
        let events = replies.handle(answered(request, outcome), at(4));
        assert_eq!(events, [RepliesEvent::Sent { message, came }]);
    }
}

#[test]
fn what_i_let_go_of_and_was_not_sent_then_says_nothing_more() {
    for outcome in [
        Outcome::NotKnown { reason: why() },
        Outcome::Refused { reason: why() },
    ] {
        let (mut replies, request) = on_its_way_again();
        replies.handle(let_go(1), at(3));
        assert_eq!(replies.handle(answered(request, outcome), at(4)), []);
        assert_eq!(replies.wakes_at(), None);
        assert_eq!(replies.handle(RepliesInput::DaemonHeard, at(5)), []);
    }
}

/// The new one is another message, and not what I let go of.
#[test]
fn what_i_write_after_i_let_go_is_not_touched_by_the_try_of_before() {
    let (mut replies, request) = on_its_way_again();
    replies.handle(let_go(1), at(3));
    replies.handle(write(1, "No"), at(3));
    replies.handle(answered(request, sent()), at(4));
    assert_eq!(draft(&replies).words.as_str(), "No");
}
