//! Looking for mail, as whoever waits for it does, and checking for the replies to one message alone.

mod common;

use common::{API, MAIN, Mail, REVIEWER, agent, checking, message_id, note, numbers, replying};
use komrade_walkie_talkie::{
    Actor, AddressesError, Arrived, CheckError, CheckMail, Input, MailStoreError, Output,
    Reference, SendError, SendMessage, Sought, Then, WhoLooks, Writer,
};

fn replies_to(message: u64) -> Sought {
    Sought::RepliesTo(message_id(message))
}

fn for_replies(request: &str, message: u64) -> CheckMail {
    CheckMail {
        sought: replies_to(message),
        ..checking(request)
    }
}

#[tokio::test]
async fn looking_for_mail_takes_none_of_it() {
    let mut mail = Mail::new();
    let before = mail.look_for(agent(MAIN), Sought::Unread).await;
    mail.send(agent(API), note("1", "kp/0.19/main", "One"))
        .await
        .unwrap();
    let events = mail.events.len();

    let after = mail.look_for(agent(MAIN), Sought::Unread).await;
    let again = mail.look_for(agent(MAIN), Sought::Unread).await;
    let of_others = mail.look_for(agent(API), Sought::Unread).await;

    assert_eq!(before, Ok(Arrived::NotYet));
    assert_eq!(after, Ok(Arrived::Yes), "it reads that of its workspace");
    assert_eq!(again, after);
    assert_eq!(of_others, Ok(Arrived::NotYet));
    assert_eq!(mail.events.len(), events);
    let checked = mail.check(agent(MAIN), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [1]);
    let read = mail.look_for(agent(MAIN), Sought::Unread).await;
    assert_eq!(read, Ok(Arrived::NotYet));
}

#[tokio::test]
async fn whoever_waits_for_a_reply_gets_it_alone_and_the_other_mail_stays_unread() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "tom", "Which base?"))
        .await
        .unwrap();
    mail.send(agent(MAIN), note("1", API, "Something else"))
        .await
        .unwrap();
    let asked = mail.look_for(agent(API), replies_to(1)).await;
    let early = mail.check(agent(API), for_replies("a", 1)).await.unwrap();
    mail.reply(Actor::Me, replying("1", 1, "main"))
        .await
        .unwrap();

    let answered = mail.look_for(agent(API), replies_to(1)).await;
    let peek = CheckMail {
        then: Then::LeaveUnread,
        ..for_replies("b", 1)
    };
    let peeked = mail.check(agent(API), peek).await.unwrap();
    let checked = mail.check(agent(API), for_replies("a", 1)).await.unwrap();
    let rest = mail.check(agent(API), checking("c")).await.unwrap();

    assert_eq!(asked, Ok(Arrived::NotYet));
    assert_eq!((numbers(&early), early.left), (vec![], 1));
    assert_eq!(answered, Ok(Arrived::Yes));
    assert_eq!((numbers(&peeked), peeked.left), (vec![3], 1));
    assert_eq!((numbers(&checked), checked.left), (vec![3], 1));
    assert_eq!(numbers(&rest), [2]);
}

/// Another command of the same session may have taken the reply while this one waited.
#[tokio::test]
async fn a_reply_that_was_read_meanwhile_is_still_there_for_whoever_waits_for_it() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "tom", "Which base?"))
        .await
        .unwrap();
    mail.reply(Actor::Me, replying("1", 1, "main"))
        .await
        .unwrap();
    mail.check(agent(API), checking("a")).await.unwrap();
    let events = mail.events.len();

    let looked = mail.look_for(agent(API), replies_to(1)).await;
    let checked = mail.check(agent(API), for_replies("b", 1)).await.unwrap();

    assert_eq!(looked, Ok(Arrived::Yes));
    assert_eq!((numbers(&checked), checked.left), (vec![2], 0));
    assert_eq!(mail.events.len(), events, "it was handed over before");
}

#[tokio::test]
async fn nobody_waits_for_replies_to_a_message_that_they_did_not_send() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    let refused = |message| CheckError::NotSentByYou {
        message: message_id(message),
    };

    for (who, message) in [(MAIN, 1), (API, 7)] {
        let looked = mail.look_for(agent(who), replies_to(message)).await;
        let checked = mail.check(agent(who), for_replies("a", message)).await;
        assert_eq!(looked, Err(refused(message)), "{who} {message}");
        assert_eq!(checked, Err(refused(message)), "{who} {message}");
    }
}

/// Neither is what they wait for: what they add themselves, and what somebody replies to that.
#[tokio::test]
async fn only_what_somebody_else_replies_to_that_message_ends_the_wait_for_a_reply() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    mail.reply(agent(API), replying("2", 1, "Or release?"))
        .await
        .unwrap();
    let before = mail.look_for(agent(API), replies_to(1)).await;
    mail.reply(agent(MAIN), replying("3", 2, "Release."))
        .await
        .unwrap();
    let to_the_second = mail.look_for(agent(API), replies_to(1)).await;
    mail.reply(agent(MAIN), replying("4", 1, "On main."))
        .await
        .unwrap();
    let after = mail.look_for(agent(API), replies_to(1)).await;

    assert_eq!(before, Ok(Arrived::NotYet));
    assert_eq!(to_the_second, Ok(Arrived::NotYet));
    assert_eq!(after, Ok(Arrived::Yes));
}

/// It comes right after the message whose sender waits, in the same safehouse, whomever it is to.
#[tokio::test]
async fn a_message_of_its_own_in_the_safehouse_ends_no_wait_for_a_reply() {
    // Whoever waits sees one to themselves alone.
    for (to, seen) in [(REVIEWER, 1), (API, 2)] {
        let mut mail = Mail::new();
        let first = mail.send(agent(API), note("1", MAIN, "Which base?")).await;
        let safehouse = first.unwrap().safehouse;
        let aside = SendMessage {
            within: Some(safehouse.clone()),
            ..note("2", to, "Whose is the port in the config?")
        };
        mail.send(agent(MAIN), aside).await.unwrap();

        let before = mail.look_for(agent(API), replies_to(1)).await;
        let shown = mail.read(agent(API), Reference::Safehouse(safehouse)).await;
        mail.reply(agent(MAIN), replying("3", 1, "On main."))
            .await
            .unwrap();
        let after = mail.look_for(agent(API), replies_to(1)).await;
        let checked = mail.check(agent(API), for_replies("a", 1)).await.unwrap();

        assert_eq!(before, Ok(Arrived::NotYet), "{to}");
        assert_eq!(shown.unwrap().messages.len(), seen, "{to}");
        assert_eq!(after, Ok(Arrived::Yes), "{to}");
        assert_eq!(numbers(&checked), [3], "{to}");
    }
}

#[tokio::test]
async fn mail_that_cannot_be_looked_at_is_never_said_to_be_missing() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "tom", "Which base?"))
        .await
        .unwrap();
    mail.unreadable = |_| true;

    for sought in [Sought::Unread, replies_to(1)] {
        let looked = mail.look_for(agent(API), sought).await;
        assert!(
            matches!(looked, Err(CheckError::NotReadNow { .. })),
            "{looked:?}"
        );
    }
    mail.addresses = Err(AddressesError {
        reason: "the fleet does not run".to_owned(),
    });
    let mine = mail.look_for(Actor::Me, Sought::Unread).await;
    assert!(
        matches!(mine, Err(CheckError::AddressesNotKnown { .. })),
        "{mine:?}"
    );
}

#[tokio::test]
async fn a_damaged_message_elsewhere_in_the_safehouse_ends_no_wait_for_a_reply() {
    let mut mail = Mail::new();
    let first = mail.send(agent(API), note("1", MAIN, "Which base?")).await;
    let aside = SendMessage {
        within: Some(first.unwrap().safehouse),
        ..note("2", REVIEWER, "Whose is the port?")
    };
    mail.send(agent(MAIN), aside).await.unwrap();
    mail.reply(agent(MAIN), replying("3", 1, "main"))
        .await
        .unwrap();
    mail.reply(agent(API), replying("4", 3, "Thank you"))
        .await
        .unwrap();
    mail.store.make_unreadable(message_id(2));

    let answered = mail.look_for(agent(API), replies_to(1)).await;
    let checked = mail.check(agent(API), for_replies("a", 1)).await.unwrap();
    let not_yet = mail.look_for(agent(API), replies_to(4)).await;

    assert_eq!(answered, Ok(Arrived::Yes));
    assert_eq!(numbers(&checked), [3]);
    assert_eq!(not_yet, Ok(Arrived::NotYet));
}

#[tokio::test]
async fn a_reply_that_cannot_be_read_ends_the_wait_and_is_named() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    mail.reply(agent(MAIN), replying("2", 1, "main"))
        .await
        .unwrap();
    mail.store.make_unreadable(message_id(2));

    let looked = mail.look_for(agent(API), replies_to(1)).await;
    let checked = mail.check(agent(API), for_replies("a", 1)).await.unwrap();

    assert_eq!(looked, Ok(Arrived::Yes));
    assert_eq!(checked.unreadable, [message_id(2)]);
}

#[tokio::test]
async fn a_wait_for_a_reply_that_nobody_can_send_ends() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    mail.store.make_sender_unreadable(message_id(1));

    let refused = mail.reply(agent(MAIN), replying("2", 1, "main")).await;
    let looked = mail.look_for(agent(API), replies_to(1)).await;

    assert!(matches!(refused, Err(SendError::NotRead { .. })));
    assert!(matches!(looked, Err(CheckError::NotRead { .. })));
    let message = message_id(1);
    let of_another = mail.look_for(agent(REVIEWER), replies_to(1)).await;
    assert_eq!(of_another, Err(CheckError::NotSentByYou { message }));
}

#[tokio::test]
async fn only_who_is_in_the_safehouse_hears_that_nobody_knows_who_sent_a_message() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    mail.store.make_writer_unreadable(message_id(1));

    let there = mail.look_for(agent(MAIN), replies_to(1)).await;
    let elsewhere = mail.look_for(agent(REVIEWER), replies_to(1)).await;

    let reason = match there {
        Err(CheckError::NotRead { reason }) => reason,
        other => panic!("another answer: {other:?}"),
    };
    assert!(reason.contains("msg-7f3a9c-1"));
    let message = message_id(1);
    assert_eq!(elsewhere, Err(CheckError::NotSentByYou { message }));
}

#[tokio::test]
async fn a_reply_that_came_before_the_damage_is_handed_over_still() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    mail.reply(agent(MAIN), replying("2", 1, "main"))
        .await
        .unwrap();
    mail.store.make_sender_unreadable(message_id(1));

    let looked = mail.look_for(agent(API), replies_to(1)).await;
    let checked = mail.check(agent(API), for_replies("a", 1)).await.unwrap();

    assert_eq!(looked, Ok(Arrived::Yes));
    assert_eq!(numbers(&checked), [2]);
}

#[tokio::test]
async fn nothing_is_read_for_whoever_waits_while_it_is_known_that_nothing_is_unread() {
    let mut mail = Mail::new();
    let end = common::at(komrade_walkie_talkie::Moment::TurnEnd, "one", 1);
    mail.take(agent(MAIN), end).await.unwrap();
    mail.unreadable = |_| true;

    let looked = mail.look_for(agent(MAIN), Sought::Unread).await;
    assert_eq!(looked, Ok(Arrived::NotYet), "it did not ask the store");

    mail.unreadable = |_| false;
    mail.send(Actor::Me, note("1", "kp/0.19/main", "One"))
        .await
        .unwrap();
    let looked = mail.look_for(agent(MAIN), Sought::Unread).await;
    assert_eq!(looked, Ok(Arrived::Yes));
}

fn session(address: &str) -> Writer {
    Writer::Session { id: address.into() }
}

#[tokio::test]
async fn a_message_has_those_look_again_whose_mail_it_is() {
    let mut mail = Mail::new();
    for who in [MAIN, API, REVIEWER] {
        let _ = mail.look_for(agent(who), Sought::Unread).await;
    }
    let sends = [
        (agent(API), "tom"),
        (Actor::Me, API),
        (Actor::Me, REVIEWER),
        (Actor::Me, "kp/0.19/main"),
        // Nobody reads its mail yet.
        (Actor::Me, "kp/0.20/docs"),
    ];
    for (number, (from, to)) in sends.into_iter().enumerate() {
        let sent = mail.send(from, note(&number.to_string(), to, "One")).await;
        sent.unwrap();
    }

    let expected = [
        vec![Writer::Me],
        vec![session(API)],
        vec![session(REVIEWER)],
        vec![session(MAIN)],
        vec![],
    ];
    assert_eq!(mail.look_again, expected);
}

/// The agent took its mail as its turn ended and found none, so whoever waits to wake it does not read any.
#[tokio::test]
async fn a_message_to_its_workspace_has_an_agent_look_again_that_was_only_handed_nothing() {
    let mut mail = Mail::new();
    let end = common::at(komrade_walkie_talkie::Moment::TurnEnd, "one", 1);
    mail.take(agent(MAIN), end).await.unwrap();

    let sent = mail.send(Actor::Me, note("1", "kp/0.19/main", "One")).await;
    sent.unwrap();

    assert_eq!(mail.look_again, [[session(MAIN)]]);
}

#[tokio::test]
async fn who_may_read_the_mail_of_a_workspace_looks_again_for_that_of_any() {
    let mut mail = Mail::new();
    let known = mail.addresses.clone();
    mail.addresses = Err(AddressesError {
        reason: "the fleet does not run".to_owned(),
    });
    let _ = mail.look_for(agent(MAIN), Sought::Unread).await;
    mail.addresses = known;
    let to_workspace = |request| note(request, "kp/0.19/api", "One");

    mail.send(Actor::Me, to_workspace("1")).await.unwrap();
    mail.walkie_talkie.handle(Input::AddressesChanged, mail.now);
    let _ = mail.look_for(agent(MAIN), Sought::Unread).await;
    mail.send(Actor::Me, to_workspace("2")).await.unwrap();

    assert_eq!(mail.look_again, [vec![session(MAIN)], vec![]]);
}

#[tokio::test]
async fn a_message_that_was_kept_although_its_save_failed_has_its_reader_look_again() {
    let mut mail = Mail::new();
    let _ = mail.look_for(agent(MAIN), Sought::Unread).await;
    mail.says_of_a_save = |_| {
        Err(MailStoreError::Unavailable {
            reason: "it did not say in time".to_owned(),
        })
    };

    let failed = mail.send(Actor::Me, note("1", "kp/0.19/main", "One")).await;

    assert!(matches!(failed, Err(SendError::NotKept { .. })));
    assert_eq!(mail.look_again, [[session(MAIN)]]);
    let arrived = mail.look_for(agent(MAIN), Sought::Unread).await;
    assert_eq!(arrived, Ok(Arrived::Yes));
}

#[test]
fn what_an_agent_does_has_only_whoever_waits_for_it_look_again() {
    let mut mail = Mail::new();
    let changed = Input::AgentChanged {
        session: MAIN.into(),
    };

    let outputs = mail.walkie_talkie.handle(changed, mail.now);

    let [Output::LookAgain { who }] = outputs.as_slice() else {
        panic!("{outputs:?}");
    };
    assert!(who.holds(&session(MAIN)));
    assert!(!who.holds(&session(API)));
    assert!(!who.holds(&Writer::Me));
}

#[test]
fn everybody_looks_again_when_somebody_else_may_read_the_mail() {
    let ended = Input::SessionEnded {
        session: MAIN.into(),
    };
    for input in [Input::AddressesChanged, ended] {
        let mut mail = Mail::new();
        let outputs = mail.walkie_talkie.handle(input, mail.now);
        let who = WhoLooks::Everybody;
        assert!(who.holds(&session(API)) && who.holds(&Writer::Me));
        assert_eq!(outputs, [Output::LookAgain { who }, Output::MyMailChanged]);
    }
}
