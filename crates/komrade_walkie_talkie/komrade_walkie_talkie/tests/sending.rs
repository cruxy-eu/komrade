//! What a message becomes, and what keeps it from being sent.

mod common;

use common::{
    API, MAIN, Mail, REVIEWER, agent, checking, choosing, message_id, note, numbers, replying,
    request_id, safehouse_id, workspace,
};
use komrade_walkie_talkie::{
    Actor, AddressesError, BareKind, Body, FindAddressError, Kind, KnownWorkspaces, MailConfig,
    MailStore, Reaches, Reference, Says, SendError, SendMessage, Sent, Stands, WalkieTalkieEvent,
    Wanted, Writer,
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
            closes: None,
        })
    );
    let kept = mail.store.message(&message_id(1)).await.unwrap().unwrap();
    assert_eq!(kept.from.to_string(), MAIN);
    let writer = Writer::Session { id: MAIN.into() };
    assert_eq!((kept.by, kept.kind), (writer, Kind::Note));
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
            ("sent", Some(BareKind::Note)),
            ("arrived", Some(BareKind::Note)),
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
            asks: Box::new(choosing(["yes", "no"])),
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
            says: Says::Question {
                asks: Box::default(),
            },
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

/// Whatever cannot be read now, a message that was sent is never said not to be.
#[tokio::test]
async fn a_request_that_comes_again_has_its_answer_when_nothing_else_can_be_read() {
    let mut mail = Mail::new();
    mail.send(agent(MAIN), note("1", API, "The port"))
        .await
        .unwrap();
    let message = SendMessage {
        within: Some(safehouse_id(1)),
        ..note("2", API, "It is 7001")
    };
    let first = mail.send(agent(MAIN), message.clone()).await;
    assert!(first.is_ok());

    // Neither the mailbox of the recipient nor the safehouse.
    mail.unreadable = |wanted| matches!(wanted, Wanted::ToSend { .. });
    assert_eq!(mail.send(agent(MAIN), message.clone()).await, first);
    let book = std::mem::replace(
        &mut mail.addresses,
        Err(AddressesError {
            reason: "the fleet was not read".to_owned(),
        }),
    );
    assert_eq!(mail.send(agent(MAIN), message.clone()).await, first);

    mail.addresses = book;
    mail.unreadable = |wanted| matches!(wanted, Wanted::SentBefore { .. });
    let not_known = mail.send(agent(MAIN), message).await;
    assert!(
        matches!(not_known, Err(SendError::EarlierNotRead { .. })),
        "{not_known:?}"
    );
}

#[tokio::test]
async fn what_is_damaged_for_good_is_said_to_be_so() {
    let mut mail = Mail::new();
    mail.send(agent(MAIN), note("1", API, "The port"))
        .await
        .unwrap();
    mail.store.make_unreadable(message_id(1));

    let again = mail.send(agent(MAIN), note("1", API, "The port")).await;
    let within = SendMessage {
        within: Some(safehouse_id(1)),
        ..note("2", API, "It is 7001")
    };
    let within = mail.send(agent(MAIN), within).await;
    let reply = mail.reply(agent(API), replying("1", 1, "Thanks.")).await;

    assert!(
        matches!(&again, Err(SendError::EarlierDamaged { request, .. }) if *request == request_id("1")),
        "{again:?}"
    );
    for refused in [within, reply] {
        assert!(
            matches!(refused, Err(SendError::NotRead { .. })),
            "{refused:?}"
        );
    }
    let book = mail.store.book().await.unwrap().unwrap();
    assert_eq!(book.last.get(), 1, "nothing was sent");
}

#[tokio::test]
async fn a_short_form_that_means_somebody_else_since_sends_nothing_twice() {
    let mut mail = Mail::new();
    let docs = |request: &str| note(request, "writer@docs", "The port");
    let first = mail.send(agent(API), docs("1")).await;
    let KnownWorkspaces::Read(workspaces) =
        &mut mail.addresses.as_mut().unwrap().projects[0].workspaces
    else {
        panic!("they are read")
    };
    workspaces.push(workspace("kp/0.19/docs", Stands::Living, &["writer"]));

    let again = mail.send(agent(API), docs("1")).await;
    let in_full = note("1", "writer@kp/0.20/docs", "The port");
    let in_full = mail.send(agent(API), in_full).await;
    let another = mail.send(agent(API), docs("2")).await;

    assert_eq!(again, first);
    assert_eq!(in_full, first);
    let to = |sent: Result<Sent, SendError>| sent.unwrap().to.to_string();
    assert_eq!(to(first), "writer@kp/0.20/docs");
    assert_eq!(to(another), "writer@kp/0.19/docs");
}

#[tokio::test]
async fn another_recipient_is_noticed_whatever_is_known_of_the_addresses() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "claude@main", "The port"))
        .await
        .unwrap();
    let other = || note("1", "writer@docs", "The port");

    mail.addresses.as_mut().unwrap().projects.clear();
    let not_there = mail.send(agent(API), other()).await;
    mail.addresses = Err(AddressesError {
        reason: "the fleet was not read".to_owned(),
    });
    let not_known = mail.send(agent(API), other()).await;

    for refused in [not_there, not_known] {
        assert!(
            matches!(refused, Err(SendError::RequestUsed { .. })),
            "{refused:?}"
        );
    }
}

#[tokio::test]
async fn a_session_that_is_renamed_between_two_tries_sends_once() {
    let mut mail = Mail::new();
    let at = |address: &str| Actor::Session {
        id: "a1b2c3d4".into(),
        address: Some(address.parse().unwrap()),
    };
    let first = mail.send(at(MAIN), note("1", API, "One")).await;

    let again = mail.send(at(REVIEWER), note("1", API, "One")).await;
    // Another session has its former address, and chose the same ID.
    let other = mail.send(agent(MAIN), note("1", API, "One")).await;

    assert_eq!(again, first);
    assert_eq!(first.unwrap().id, message_id(1));
    assert_eq!(other.unwrap().id, message_id(2));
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
async fn nothing_is_sent_to_oneself_or_to_nobody() {
    let mut mail = Mail::new();

    let myself = mail.send(Actor::Me, note("1", "tom", "Hello")).await;
    let itself = mail.send(agent(API), note("1", "claude@.", "Hello")).await;
    let nobody = mail.send(agent(API), note("2", "yuri", "Hello")).await;
    let mistyped = mail.send(agent(API), note("3", "kp/0.19/mian", "Hello"));
    let mistyped = mistyped.await;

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
    let nearest = ["kp/0.19/main", "kp/0.20/main"];
    assert_eq!(mistyped, Err(unknown("kp/0.19/mian", &nearest)));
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
async fn a_message_that_is_not_kept_is_sent_with_the_same_request() {
    let mut mail = Mail::new();
    mail.store.fail_saves();

    let refused = mail.send(agent(API), note("1", MAIN, "Hello")).await;

    assert!(
        matches!(&refused, Err(SendError::NotKept { request, .. }) if *request == request_id("1")),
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
async fn a_clock_that_is_set_back_holds_no_session() {
    let mut mail = Mail::with(small());
    for request in ["1", "2"] {
        mail.send(agent(API), note(request, "tom", "Hello"))
            .await
            .unwrap();
    }

    mail.wait(-60);
    let sent = mail.send(agent(API), note("3", "tom", "Hello")).await;

    assert!(sent.is_ok(), "{sent:?}");
}

#[tokio::test]
async fn my_mailbox_is_never_full() {
    let mut mail = Mail::with(small());
    let question = |request: &str| SendMessage {
        says: Says::Question {
            asks: Box::default(),
        },
        ..note(request, "tom", "What now?")
    };

    // They were read, and nothing answers them.
    for request in ["1", "2", "3", "4"] {
        let sent = mail.send(agent(API), question(request)).await;
        assert!(sent.is_ok(), "{sent:?}");
        mail.check(Actor::Me, checking(request)).await.unwrap();
        mail.wait(10);
    }

    assert_eq!(mail.mine().await.unwrap().waits.len(), 4);
}

#[tokio::test]
async fn my_mail_is_another_one_only_when_a_request_changed_something_of_it() {
    let mut mail = Mail::new();
    let mut changed = 0;
    let mut has_changed = |mail: &Mail| {
        let before = std::mem::replace(&mut changed, mail.mine_changed);
        mail.mine_changed > before
    };
    let within = |request: &str, to: &str| SendMessage {
        within: Some(safehouse_id(2)),
        ..note(request, to, "Go on")
    };

    mail.send(agent(API), note("1", MAIN, "One")).await.unwrap();
    assert!(!has_changed(&mail), "between two agents");
    mail.check(agent(MAIN), checking("a")).await.unwrap();
    assert!(!has_changed(&mail), "an agent read its mail");
    mail.send(agent(API), note("2", "tom", "Two"))
        .await
        .unwrap();
    assert!(has_changed(&mail), "to me");
    mail.send(agent(API), within("3", MAIN)).await.unwrap();
    assert!(has_changed(&mail), "in a safehouse that I am in");
    mail.check(Actor::Me, checking("a")).await.unwrap();
    assert!(has_changed(&mail), "I read mine");
    mail.check(Actor::Me, checking("b")).await.unwrap();
    assert!(!has_changed(&mail), "there was nothing to read");
    mail.send(Actor::Me, note("1", API, "Mine")).await.unwrap();
    assert!(has_changed(&mail), "from me");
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
        says: Says::Question {
            asks: Box::default(),
        },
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
