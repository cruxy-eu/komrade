//! What I chose and wrote for a message, and that it is sent once.

use chrono::TimeDelta;
use komrade_hq_replies::{
    ASKS_AGAIN_AFTER, Became, Came, ChosenOption, Draft, Holds, LEAVES_AFTER, Leaves, Outcome,
    Questions, Replies, RepliesEvent, RepliesInput, ReplyCommand, RequestNumber, Standing, words,
};
use komrade_hq_shell::Timestamp;
use komrade_kernel::MessageId;
use komrade_walkie_talkie_api::{Kind, MailText, Waiting, WentOnWithoutMe};

fn at(seconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::seconds(seconds)
}

fn message(number: u64) -> MessageId {
    format!("msg-7f3a9c-{number}").parse().unwrap()
}

/// With the question 1, which waits for me.
fn asked() -> Replies {
    let mut replies = Replies::default();
    replies.handle(waits(&[1]), at(0));
    replies
}

fn waiting(number: u64) -> Waiting {
    Waiting {
        message: message(number),
        safehouse: "sh-7f3a9c-1".parse().unwrap(),
        kind: Kind::Question,
        from: "claude@gadgets/api".parse().unwrap(),
        session: None,
        subject: None,
        body: MailText::new(""),
        asks: None,
        instead_of: None,
        sent_at: at(0),
        cut: None,
    }
}

fn waits(numbers: &[u64]) -> RepliesInput {
    let waits: Vec<_> = numbers.iter().map(|it| waiting(*it)).collect();
    RepliesInput::Questions(Questions::new(&waits, &[]))
}

fn option(says: &str) -> ChosenOption {
    let says = MailText::new(says);
    ChosenOption { number: 2, says }
}

fn choose(says: &str) -> RepliesInput {
    RepliesInput::Command(ReplyCommand::Choose {
        message: message(1),
        option: Some(option(says)),
    })
}

fn write(number: u64, words: &str) -> RepliesInput {
    RepliesInput::Command(ReplyCommand::Write {
        message: message(number),
        words: MailText::new(words),
    })
}

fn send(number: u64) -> RepliesInput {
    let message = message(number);
    RepliesInput::Command(ReplyCommand::Send {
        message,
        leaves: Leaves::AtOnce,
    })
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

fn sent(closes: Option<MessageId>) -> Outcome {
    Outcome::Sent { closes }
}

fn why() -> String {
    "it is away".to_owned()
}

fn answered(request: RequestNumber, outcome: Outcome) -> RepliesInput {
    RepliesInput::Answered { request, outcome }
}

#[test]
fn an_option_and_what_i_wrote_are_one_body_and_go_out_once() {
    let mut replies = asked();
    replies.handle(choose("The second way"), at(0));
    replies.handle(write(1, "\nBut not yet.\n"), at(0));

    let events = replies.handle(send(1), at(0));
    let (request, body) = reply(&events);
    assert_eq!(body, "The second way\n\nBut not yet.");
    assert_eq!(draft(&replies).standing, Standing::Sending);
    assert_eq!(replies.handle(send(1), at(0)), []);
    assert_eq!(
        replies.handle(write(1, "Something else"), at(0)),
        [],
        "it is closed"
    );

    let events = replies.handle(answered(request, sent(Some(message(1)))), at(1));
    assert_eq!(replies.drafts().of(&message(1)), None);
    let came = Came::AsSent;
    let message = message(1);
    assert!(events.contains(&RepliesEvent::Sent { message, came }));
}

#[test]
fn nothing_is_sent_when_i_have_nothing() {
    let mut replies = asked();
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
        let mut replies = asked();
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
    let mut replies = asked();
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
    replies.handle(answered(first.0, sent(Some(message(1)))), at(14));
    assert_eq!(replies.drafts().of(&message(1)), None);
    assert!(!has_a_reply(
        &replies.handle(RepliesInput::DaemonHeard, at(15))
    ));
}

#[test]
fn an_option_goes_with_its_question_and_what_i_wrote_stays() {
    let mut replies = asked();
    replies.handle(choose("The second way"), at(0));
    replies.handle(waits(&[]), at(1));
    assert_eq!(replies.drafts().of(&message(1)), None);

    replies.handle(waits(&[1]), at(2));
    replies.handle(choose("The second way"), at(2));
    replies.handle(write(1, "But not yet."), at(2));
    replies.handle(waits(&[]), at(3));
    assert_eq!(draft(&replies).option, None);
    let went = draft(&replies).went.as_ref();
    assert_eq!(went, Some(&option("The second way")), "the view names it");
    let (_, body) = reply(&replies.handle(send(1), at(4)));
    assert_eq!(body, "But not yet.");
}

/// The mailbox may say it before the answer to the request comes.
#[test]
fn a_question_that_goes_while_mine_is_on_its_way_takes_nothing_from_it() {
    let mut replies = asked();
    replies.handle(choose("The second way"), at(0));
    let (request, _) = reply(&replies.handle(send(1), at(0)));

    assert_eq!(replies.handle(waits(&[]), at(1)), []);

    let events = replies.handle(answered(request, sent(None)), at(2));
    let message = message(1);
    let came = Came::AfterAnAnswer;
    assert!(events.contains(&RepliesEvent::Sent { message, came }));
}

#[test]
fn each_message_has_a_draft_of_its_own_and_none_is_said_in_debug() {
    let mut replies = asked();
    replies.handle(choose("Secret one"), at(0));
    replies.handle(write(2, "Secret two"), at(0));

    let (_, body) = reply(&replies.handle(send(2), at(0)));

    assert_eq!(body, "Secret two");
    assert_eq!(draft(&replies).standing, Standing::Writing);
    assert!(!format!("{replies:?}").contains("Secret"));
}

/// What the daemon says of a question that did not wait for me closes nothing that I was told of.
#[test]
fn a_reply_to_what_did_not_wait_for_me_is_never_second() {
    let mut replies = Replies::default();
    replies.handle(write(1, "Thank you"), at(0));
    let (request, _) = reply(&replies.handle(send(1), at(0)));
    let events = replies.handle(answered(request, sent(None)), at(1));
    let message = message(1);
    let came = Came::AsSent;
    assert!(events.contains(&RepliesEvent::Sent { message, came }));
}

#[test]
fn what_was_sent_and_is_damaged_keeps_its_words_and_never_goes_out_again() {
    let mut replies = asked();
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
    let mut replies = asked();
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
    let late = answered(request, sent(Some(message(1))));
    assert_eq!(replies.handle(late, at(4)), []);
}

/// With a second try of my answer on its way, which has this number.
fn on_its_way_again() -> (Replies, RequestNumber) {
    let mut replies = asked();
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
    for outcome in [sent(None), Outcome::Damaged { reason: why() }] {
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
    replies.handle(answered(request, sent(None)), at(4));
    assert_eq!(draft(&replies).words.as_str(), "No");
}

fn does(replies: &mut Replies, command: ReplyCommand, now: Timestamp) -> Vec<RepliesEvent> {
    replies.handle(RepliesInput::Command(command), now)
}

/// I give this option as the answer to `number`, which leaves after a while.
fn answers(replies: &mut Replies, number: u64, now: Timestamp) {
    let choose = ReplyCommand::Choose {
        message: message(number),
        option: Some(option("The second way")),
    };
    does(replies, choose, now);
    let send = ReplyCommand::Send {
        message: message(number),
        leaves: Leaves::AfterAWhile,
    };
    assert!(!has_a_reply(&does(replies, send, now)));
}

/// With the questions 1 and 2, a mailbox that is live, and an answer to 1 that is held since the second 0.
fn held() -> Replies {
    let mut replies = Replies::default();
    replies.handle(waits(&[1, 2]), at(0));
    replies.handle(RepliesInput::MailboxHeard, at(0));
    answers(&mut replies, 1, at(0));
    replies
}

/// Lets each moment come that the replies want to be woken at, until `until`, and gives all that they say.
fn passes(replies: &mut Replies, until: Timestamp) -> Vec<RepliesEvent> {
    let mut events = Vec::new();
    while let Some(wakes_at) = replies.wakes_at().filter(|it| *it <= until) {
        events.extend(replies.handle(RepliesInput::TimePassed, wakes_at));
    }
    events
}

fn became(became: Became) -> RepliesInput {
    let message = message(1);
    RepliesInput::Became { message, became }
}

fn went_on(took: Option<usize>) -> RepliesInput {
    let went_on = WentOnWithoutMe {
        message: message(9),
        with: MailText::new("The second way"),
        took,
        sent_at: at(1),
        question: waiting(1),
    };
    RepliesInput::Questions(Questions::new(&[waiting(2)], &[went_on]))
}

fn send_all_the_same(number: u64) -> ReplyCommand {
    let message = message(number);
    ReplyCommand::SendAllTheSame { message }
}

fn dropped(events: &[RepliesEvent]) -> Option<&Became> {
    events.iter().find_map(|it| match it {
        RepliesEvent::Dropped { became, .. } => Some(became),
        _ => None,
    })
}

fn is_held(replies: &Replies, number: u64) -> bool {
    let draft = replies.drafts().of(&message(number));
    draft.is_some_and(|it| matches!(it.standing, Standing::Held(_)))
}

#[test]
fn an_answer_that_is_held_counts_the_seconds_and_leaves_once() {
    let mut replies = held();
    let says = |replies: &Replies, now| words::standing(&draft(replies).standing, now).unwrap();
    assert_eq!(says(&replies, at(0)), "Leaves in 8 s");
    assert_eq!(replies.wakes_at(), Some(at(1)));
    assert_eq!(replies.handle(write(1, "Something else"), at(1)), []);

    let half = at(1) + TimeDelta::milliseconds(500);
    replies.handle(RepliesInput::TimePassed, half);
    assert_eq!(says(&replies, half), "Leaves in 7 s");
    assert_eq!(replies.wakes_at(), Some(at(2)));

    assert!(!has_a_reply(&passes(&mut replies, at(7))));
    let events = passes(&mut replies, at(0) + LEAVES_AFTER);
    assert_eq!(reply(&events).1, "The second way");
    assert_eq!(draft(&replies).standing, Standing::Sending);
    assert_eq!(replies.wakes_at(), None);
}

#[test]
fn what_i_take_back_is_as_it_was_and_does_not_leave() {
    let mut replies = held();
    let message = message(1);
    let events = does(
        &mut replies,
        ReplyCommand::TakeBack {
            message: message.clone(),
        },
        at(7),
    );
    assert!(events.contains(&RepliesEvent::TookBack { message }));
    assert_eq!(draft(&replies).standing, Standing::Writing);
    assert_eq!(draft(&replies).option, Some(option("The second way")));
    assert_eq!(replies.wakes_at(), None);
    assert!(!has_a_reply(
        &replies.handle(RepliesInput::TimePassed, at(60))
    ));
}

#[test]
fn the_last_two_answers_are_taken_back_one_after_the_other() {
    let mut replies = held();
    answers(&mut replies, 2, at(1));
    for number in [2, 1] {
        let events = does(&mut replies, ReplyCommand::TakeBackTheLast, at(2));
        let message = message(number);
        assert!(events.contains(&RepliesEvent::TookBack { message }));
    }
    let events = does(&mut replies, ReplyCommand::TakeBackTheLast, at(2));
    assert_eq!(events, [], "I sent nothing");
}

#[test]
fn nothing_older_is_taken_back_once_the_last_answer_left() {
    let mut replies = held();
    answers(&mut replies, 2, at(1));
    let now = send_all_the_same(2);
    assert!(has_a_reply(&does(&mut replies, now, at(2))));

    for _ in 0..2 {
        let events = does(&mut replies, ReplyCommand::TakeBackTheLast, at(3));
        let message = message(2);
        assert_eq!(events, [RepliesEvent::TooLate { message }]);
    }
    assert!(is_held(&replies, 1));
}

#[test]
fn a_reply_that_i_sent_at_once_is_the_last_one_too() {
    let mut replies = held();
    replies.handle(write(2, "Yes"), at(1));
    replies.handle(send(2), at(1));
    let events = does(&mut replies, ReplyCommand::TakeBackTheLast, at(2));
    let message = message(2);
    assert_eq!(events, [RepliesEvent::TooLate { message }]);
    assert!(is_held(&replies, 1));
}

#[test]
fn an_answer_stays_while_my_mailbox_is_away_and_leaves_once_it_is_back() {
    let mut replies = held();
    replies.handle(RepliesInput::MailboxAway, at(3));
    assert!(!has_a_reply(&passes(&mut replies, at(60))));
    assert_eq!(draft(&replies).standing, Standing::Held(Holds::MailIsAway));
    assert_eq!(replies.wakes_at(), None);

    replies.handle(waits(&[1, 2]), at(70));
    let events = replies.handle(RepliesInput::MailboxHeard, at(70));
    assert!(has_a_reply(&events));
}

#[test]
fn an_answer_does_not_leave_for_a_question_that_was_answered_while_my_mailbox_was_away() {
    let mut replies = held();
    replies.handle(RepliesInput::MailboxAway, at(3));
    passes(&mut replies, at(8));
    replies.handle(waits(&[2]), at(70));
    assert!(!has_a_reply(
        &replies.handle(RepliesInput::MailboxHeard, at(70))
    ));
    assert_eq!(draft(&replies).standing, Standing::Held(Holds::NotKnown));

    let events = replies.handle(became(Became::AnsweredByMe), at(71));
    assert_eq!(dropped(&events), Some(&Became::AnsweredByMe));
}

/// The machine slept, and nobody noticed yet that the stream is dead.
#[test]
fn an_answer_whose_moment_is_long_over_waits_for_a_word_of_the_daemon() {
    let mut replies = held();
    assert!(!has_a_reply(
        &replies.handle(RepliesInput::TimePassed, at(3600))
    ));
    assert_eq!(draft(&replies).standing, Standing::Held(Holds::NotKnown));

    let mut told = replies.clone();
    assert!(has_a_reply(
        &told.handle(became(Became::StillWaits), at(3601))
    ));
    assert!(has_a_reply(
        &replies.handle(RepliesInput::MailboxHeard, at(3601))
    ));
}

#[test]
fn what_became_of_the_question_decides_what_becomes_of_its_answer() {
    for ends in [
        Became::AnsweredByMe,
        Became::TakenBack,
        Became::SessionEnded,
        Became::WentOn { took: Some(2) },
    ] {
        let mut replies = held();
        replies.handle(waits(&[2]), at(1));
        assert_eq!(draft(&replies).standing, Standing::Held(Holds::NotKnown));
        let events = replies.handle(became(ends.clone()), at(2));
        assert_eq!(dropped(&events), Some(&ends));
        assert_eq!(replies.drafts().of(&message(1)), None);
        assert!(!has_a_reply(&passes(&mut replies, at(60))));
    }
    for goes_on in [
        Became::AnsweredByAnother,
        Became::WentOn { took: Some(1) },
        Became::WentOn { took: None },
    ] {
        let mut replies = held();
        replies.handle(waits(&[2]), at(1));
        replies.handle(became(goes_on), at(2));
        assert!(is_held(&replies, 1), "I can still take it back");
        assert!(has_a_reply(&passes(&mut replies, at(8))));
    }
}

#[test]
fn an_answer_is_dropped_when_its_agent_took_the_same_one_and_i_wrote_nothing_with_it() {
    let mut replies = held();
    let events = replies.handle(went_on(Some(2)), at(1));
    let same = Became::WentOn { took: Some(2) };
    assert_eq!(dropped(&events), Some(&same));

    let mut replies = Replies::default();
    replies.handle(waits(&[1, 2]), at(0));
    replies.handle(RepliesInput::MailboxHeard, at(0));
    replies.handle(write(1, "But only for 0.18"), at(0));
    answers(&mut replies, 1, at(0));
    replies.handle(went_on(Some(2)), at(1));
    assert!(has_a_reply(&passes(&mut replies, at(8))));
}

#[test]
fn what_its_agent_took_is_known_also_after_i_read_it() {
    let mut replies = Replies::default();
    replies.handle(went_on(Some(1)), at(0));
    replies.handle(RepliesInput::MailboxHeard, at(0));
    answers(&mut replies, 1, at(0));
    assert!(is_held(&replies, 1), "it turns round what the agent did");

    replies.handle(waits(&[2]), at(1));
    assert_eq!(draft(&replies).standing, Standing::Held(Holds::NotKnown));
    replies.handle(became(Became::WentOn { took: None }), at(2));
    assert!(has_a_reply(&passes(&mut replies, at(8))));
}

#[test]
fn an_answer_to_a_question_that_was_asked_anew_is_a_hint_at_the_new_one() {
    let mut replies = held();
    let anew = Waiting {
        instead_of: Some(message(1)),
        ..waiting(3)
    };
    let asked = |waits: &[Waiting]| RepliesInput::Questions(Questions::new(waits, &[]));
    // Both are there for a moment.
    let events = replies.handle(asked(&[waiting(1), anew.clone()]), at(1));
    let by = message(3);
    assert_eq!(dropped(&events), Some(&Became::Replaced { by }));

    let hint = replies.drafts().of(&message(3)).expect("a hint").clone();
    assert_eq!(hint.before, Some(MailText::new("The second way")));
    assert!(hint.is_empty(), "nothing of it is sent");
    let send = ReplyCommand::Send {
        message: message(3),
        leaves: Leaves::AfterAWhile,
    };
    assert_eq!(does(&mut replies, send, at(2)), []);

    replies.handle(asked(&[]), at(3));
    assert_eq!(replies.drafts().of(&message(3)), None);
}

#[test]
fn what_is_held_because_nobody_knows_can_be_sent_all_the_same() {
    let mut replies = held();
    replies.handle(waits(&[2]), at(1));
    assert!(!has_a_reply(&passes(&mut replies, at(60))));
    let events = does(&mut replies, send_all_the_same(1), at(61));
    assert_eq!(reply(&events).1, "The second way");
}

#[test]
fn an_answer_that_left_by_itself_and_was_refused_is_said_with_why_and_is_there_again() {
    for outcome in [
        Outcome::Refused { reason: why() },
        Outcome::NotAsked { reason: why() },
    ] {
        let mut replies = held();
        let (request, _) = reply(&passes(&mut replies, at(8)));
        let events = replies.handle(answered(request, outcome), at(9));
        let (message, reason) = (message(1), why());
        assert!(events.contains(&RepliesEvent::NotSent { message, reason }));
        assert_eq!(draft(&replies).option, Some(option("The second way")));
        assert!(!draft(&replies).is_closed());
    }
}

#[test]
fn an_older_answer_that_leaves_does_not_hide_a_newer_one() {
    let mut replies = held();
    replies.handle(waits(&[1, 2, 3]), at(0));
    replies.handle(write(2, "Yes"), at(1));
    replies.handle(send(2), at(1));
    answers(&mut replies, 3, at(5));
    assert!(has_a_reply(&passes(&mut replies, at(8))));

    let events = does(&mut replies, ReplyCommand::TakeBackTheLast, at(9));
    let message = message(3);
    assert!(events.contains(&RepliesEvent::TookBack { message }));
}

/// The machine slept, and how the question ended is told before my mailbox says that it left.
#[test]
fn how_a_question_ended_counts_also_when_my_mailbox_says_later_that_it_left() {
    let mut replies = held();
    replies.handle(RepliesInput::TimePassed, at(3600));
    let events = replies.handle(became(Became::AnsweredByMe), at(3601));
    assert!(!has_a_reply(&events), "my mailbox says that it waits");
    let events = replies.handle(RepliesInput::MailboxHeard, at(3602));
    assert!(!has_a_reply(&events), "it said something else");
    assert_eq!(draft(&replies).standing, Standing::Held(Holds::NotKnown));

    let events = replies.handle(waits(&[2]), at(3603));
    assert_eq!(dropped(&events), Some(&Became::AnsweredByMe));
}

#[test]
fn a_clock_that_is_set_back_holds_an_answer_no_longer_than_from_now() {
    let mut replies = held();
    let back = at(-3600);
    replies.handle(RepliesInput::TimePassed, back);
    let says = words::standing(&draft(&replies).standing, back);
    assert_eq!(says.as_deref(), Some("Leaves in 8 s"));
    assert!(has_a_reply(&passes(&mut replies, back + LEAVES_AFTER)));
}

/// What was heard before the clock was set back is no word of the daemon after the sleep.
#[test]
fn an_answer_waits_for_a_word_of_the_daemon_also_when_the_clock_was_set_back_before_the_sleep() {
    let mut replies = held();
    replies.handle(RepliesInput::TimePassed, at(-3600));
    let events = replies.handle(RepliesInput::TimePassed, at(-1800));
    assert!(!has_a_reply(&events));
    assert_eq!(draft(&replies).standing, Standing::Held(Holds::NotKnown));
}
