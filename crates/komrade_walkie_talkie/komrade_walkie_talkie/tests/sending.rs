//! What a message becomes, and what keeps it from being sent.

mod common;

use common::{API, MAIN, Mail, REVIEWER, agent, checking, message_id, note, numbers, safehouse_id};
use komrade_walkie_talkie::{
    Actor, AddressesError, Body, FindAddressError, Kind, MailConfig, MailStore, MovedKind, Options,
    Reaches, Reference, Says, SendError, SendMessage, Sent, WalkieTalkieEvent, Writer,
};

#[tokio::test]
async fn a_message_opens_a_safehouse_and_waits_for_its_recipient() {
    let mut mail = Mail::new();

    let sent = mail
        .send(agent(MAIN), note("1", "claude@api", "The port is 7001"))
        .await;

    assert_eq!(
        sent,
        Ok(Sent {
            id: message_id(1),
            safehouse: safehouse_id(1),
            to: API.parse().unwrap(),
            reaches: Reaches::Session(API.parse().unwrap()),
        })
    );
    let kept = mail.store.message(&message_id(1)).await.unwrap().unwrap();
    assert_eq!(kept.from.to_string(), MAIN);
    assert_eq!((kept.by, kept.kind), (Writer::Session, Kind::Note));
    let checked = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [1]);
    let kinds: Vec<_> = mail
        .events
        .iter()
        .map(|event| match event {
            WalkieTalkieEvent::MessageSent(moved) => ("sent", Some(moved.kind)),
            WalkieTalkieEvent::MessageArrived(moved) => ("arrived", Some(moved.kind)),
            WalkieTalkieEvent::MessageHandedOver { .. } => ("handed over", None),
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("sent", Some(MovedKind::Note)),
            ("arrived", Some(MovedKind::Note)),
            ("handed over", None)
        ]
    );
}

#[tokio::test]
async fn i_write_as_myself_and_can_be_written_to() {
    let mut mail = Mail::new();
    let mine = SendMessage {
        near: Some("kp/0.19/main".parse().unwrap()),
        ..note("1", "claude@api", "Hello")
    };

    let sent = mail.send(Actor::Me, mine).await.unwrap();
    let to_me = mail
        .send(agent(API), note("1", "tom", "Hello"))
        .await
        .unwrap();

    assert_eq!(
        sent.to.to_string(),
        API,
        "a short form starts from my directory"
    );
    assert_eq!(to_me.reaches, Reaches::Me);
    let kept = mail.store.message(&sent.id).await.unwrap().unwrap();
    assert_eq!(
        (kept.from.to_string(), kept.by),
        ("tom".to_owned(), Writer::Me)
    );
}

#[tokio::test]
async fn the_short_forms_of_a_session_start_from_its_own_workspace() {
    let mut mail = Mail::new();
    let message = SendMessage {
        near: Some("kp/0.20/docs".parse().unwrap()),
        ..note("1", "claude@main", "Hello")
    };

    let sent = mail.send(agent(API), message).await.unwrap();

    assert_eq!(sent.to.to_string(), MAIN);
}

#[tokio::test]
async fn a_request_that_comes_again_sends_nothing_and_gets_the_first_answer() {
    let mut mail = Mail::new();
    let message = SendMessage {
        says: Says::Question {
            options: Some(Options::new(&["yes", "no"]).unwrap()),
        },
        body: Body::new("Now?").unwrap(),
        ..note("1", "claude@api", "Do we stack?")
    };
    let first = mail.send(agent(MAIN), message.clone()).await;

    let again = mail.send(agent(MAIN), message.clone()).await;
    assert_eq!(again, first);

    // The recipient ended since, and the message was sent all the same.
    let book = mail.addresses.as_mut().unwrap();
    book.projects.clear();
    let later = mail.send(agent(MAIN), message.clone()).await;
    assert_eq!(later, first);
    assert_eq!(mail.store.book().await.unwrap().unwrap().last.get(), 1);

    let mut mail_of_others = Mail::new();
    mail_of_others
        .send(agent(MAIN), message.clone())
        .await
        .unwrap();
    let others = [
        SendMessage {
            subject: note("1", "", "Something else").subject,
            ..message.clone()
        },
        SendMessage {
            body: Body::default(),
            ..message.clone()
        },
        SendMessage {
            says: Says::Question { options: None },
            ..message.clone()
        },
        SendMessage {
            to: "tom".to_owned(),
            ..message.clone()
        },
        SendMessage {
            within: Some(safehouse_id(7)),
            ..message.clone()
        },
    ];
    for other in others {
        let refused = mail_of_others.send(agent(MAIN), other).await;
        assert!(
            matches!(refused, Err(SendError::RequestUsed { .. })),
            "{refused:?}"
        );
    }
    // Another sender may choose the same ID.
    assert!(mail_of_others.send(agent(REVIEWER), message).await.is_ok());
}

#[tokio::test]
async fn a_message_goes_on_in_a_safehouse_that_its_sender_is_in() {
    let mut mail = Mail::new();
    mail.send(agent(MAIN), note("1", "claude@api", "The port"))
        .await
        .unwrap();
    let within = |request: &str, to: &str| SendMessage {
        within: Some(safehouse_id(1)),
        ..note(request, to, "Go on")
    };

    let sent = mail.send(agent(API), within("2", MAIN)).await.unwrap();
    // Somebody else joins, and I am in every one.
    mail.send(agent(API), within("3", REVIEWER)).await.unwrap();
    mail.send(Actor::Me, within("4", API)).await.unwrap();
    let again = mail.send(agent(API), within("2", MAIN)).await;

    assert_eq!(sent.safehouse, safehouse_id(1));
    assert_eq!(again, Ok(sent), "what came since changes nothing of it");
    let read = mail
        .read(Actor::Me, Reference::Safehouse(safehouse_id(1)))
        .await;
    let answers: Vec<_> = read
        .unwrap()
        .messages
        .into_iter()
        .map(|it| it.in_reply_to.map(|id| id.number().get()))
        .collect();
    assert_eq!(answers, [None, Some(1), Some(2), Some(3)]);

    let outside = mail
        .send(agent("claude@gadgets/login"), within("5", API))
        .await;
    let none = SendMessage {
        within: Some(safehouse_id(2)),
        ..note("6", API, "Go on")
    };
    let no_such = |number| SendError::NoSuchSafehouse {
        safehouse: safehouse_id(number),
    };
    assert_eq!(outside, Err(no_such(1)));
    assert_eq!(mail.send(Actor::Me, none).await, Err(no_such(2)));
}

#[tokio::test]
async fn who_has_no_address_sends_nothing() {
    let mut mail = Mail::new();
    let free = Actor::Session {
        id: "free".into(),
        address: None,
    };

    let refused = mail.send(free, note("1", "tom", "Hello")).await;

    assert_eq!(refused, Err(SendError::NoAddress));
}

#[tokio::test]
async fn nothing_is_sent_to_oneself_to_nobody_or_to_a_workspace() {
    let mut mail = Mail::new();

    let myself = mail.send(Actor::Me, note("1", "tom", "Hello")).await;
    let itself = mail.send(agent(API), note("1", "claude@.", "Hello")).await;
    let nobody = mail.send(agent(API), note("2", "yuri", "Hello")).await;
    let workspace = mail
        .send(agent(API), note("3", "kp/0.19/main", "Hello"))
        .await;

    let to_yourself = |address: &str| SendError::ToYourself {
        address: address.parse().unwrap(),
    };
    let unknown = |address: &str, nearest: &[&str]| SendError::Address {
        error: FindAddressError::Unknown {
            address: address.to_owned(),
            nearest: nearest.iter().map(|it| it.parse().unwrap()).collect(),
        },
    };
    assert_eq!(myself, Err(to_yourself("tom")));
    assert_eq!(itself, Err(to_yourself(API)));
    assert_eq!(nobody, Err(unknown("yuri", &[])));
    assert_eq!(workspace, Err(unknown("kp/0.19/main", &[MAIN, REVIEWER])));
    assert_eq!(mail.store.book().await, Ok(None), "nothing was kept");
}

#[tokio::test]
async fn nothing_is_sent_while_the_addresses_are_not_known() {
    let mut mail = Mail::new();
    let reason = "the fleet was not read".to_owned();
    mail.addresses = Err(AddressesError {
        reason: reason.clone(),
    });

    for actor in [Actor::Me, agent(API)] {
        let refused = mail.send(actor, note("1", MAIN, "Hello")).await;
        let reason = reason.clone();
        assert_eq!(refused, Err(SendError::AddressesNotKnown { reason }));
    }
}

#[tokio::test]
async fn a_message_that_is_not_kept_was_not_sent() {
    let mut mail = Mail::new();
    mail.store.fail_saves();

    let refused = mail.send(agent(API), note("1", MAIN, "Hello")).await;

    assert!(
        matches!(refused, Err(SendError::NotKept { .. })),
        "{refused:?}"
    );
    assert_eq!(mail.events, []);
    mail.store.keep_saves();
    let sent = mail.send(agent(API), note("1", MAIN, "Hello")).await;
    assert_eq!(sent.unwrap().id, message_id(1));
}

fn small() -> MailConfig {
    MailConfig {
        messages_in_a_safehouse: 2,
        entries_in_a_mailbox: 3,
        sends: 2,
        ..MailConfig::default()
    }
}

#[tokio::test]
async fn a_session_sends_so_many_in_a_time_and_i_send_as_many_as_i_like() {
    let mut mail = Mail::with(small());
    mail.send(agent(API), note("1", "tom", "One"))
        .await
        .unwrap();
    mail.wait(4);
    mail.send(agent(API), note("2", "tom", "Two"))
        .await
        .unwrap();

    let refused = mail.send(agent(API), note("3", "tom", "Three")).await;

    let again_at = mail.now + chrono::TimeDelta::minutes(6);
    assert_eq!(refused, Err(SendError::TooMany { most: 2, again_at }));
    // What was sent before is answered, and others are not held by it.
    assert!(mail.send(agent(API), note("2", "tom", "Two")).await.is_ok());
    assert!(
        mail.send(agent(MAIN), note("1", REVIEWER, "One"))
            .await
            .is_ok()
    );
    for request in ["4", "5", "6", "7"] {
        let mine = mail.send(Actor::Me, note(request, API, "Mine")).await;
        assert!(mine.is_ok(), "{mine:?}");
    }
    mail.wait(6);
    assert!(
        mail.send(agent(API), note("3", REVIEWER, "Three"))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_safehouse_that_is_full_takes_no_more_of_an_agent() {
    let mut mail = Mail::with(small());
    let within = |request: &str, to: &str| SendMessage {
        within: Some(safehouse_id(1)),
        ..note(request, to, "Go on")
    };
    mail.send(agent(API), note("1", MAIN, "One")).await.unwrap();
    mail.send(agent(MAIN), within("1", API)).await.unwrap();

    let refused = mail.send(agent(API), within("2", MAIN)).await;

    assert_eq!(refused, Err(SendError::SafehouseFull { most: 2 }));
    assert!(mail.send(Actor::Me, within("3", MAIN)).await.is_ok());
}

#[tokio::test]
async fn a_full_mailbox_first_lets_go_of_questions_that_nobody_asks_any_more() {
    let mut mail = Mail::with(small());
    let question = |request: &str| SendMessage {
        says: Says::Question { options: None },
        ..note(request, MAIN, "What now?")
    };
    mail.send(agent("writer@kp/0.20/docs"), question("1"))
        .await
        .unwrap();
    mail.send(agent(API), question("1")).await.unwrap();
    mail.check(agent(MAIN), checking("a")).await.unwrap();
    mail.send(Actor::Me, note("1", MAIN, "Three"))
        .await
        .unwrap();
    let full = SendError::MailboxFull {
        address: MAIN.parse().unwrap(),
        most: 3,
    };

    let refused = mail.send(agent(API), note("2", MAIN, "Four")).await;
    assert_eq!(refused, Err(full.clone()));

    let kp = &mut mail.addresses.as_mut().unwrap().projects[0];
    let komrade_walkie_talkie::KnownWorkspaces::Read(workspaces) = &mut kp.workspaces else {
        panic!("it was read");
    };
    let archived = komrade_walkie_talkie::Stands::Ended(komrade_walkie_talkie::Ended::Archived);
    let docs = "kp/0.20/docs".parse().unwrap();
    let docs = workspaces.iter_mut().find(|it| it.address == docs);
    docs.unwrap().stands = archived;
    assert!(mail.send(agent(API), note("2", MAIN, "Four")).await.is_ok());

    let refused = mail.send(agent(REVIEWER), note("1", MAIN, "Five")).await;
    assert_eq!(refused, Err(full));
}
