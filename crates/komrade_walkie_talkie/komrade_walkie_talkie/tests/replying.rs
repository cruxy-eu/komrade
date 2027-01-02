//! Replies: to whom they go, and who may write one.

mod common;

use common::{
    API, MAIN, Mail, REVIEWER, agent, checking, message_id, not_read, note, numbers, project,
    replying, request_id, safehouse_id, workspace,
};
use komrade_walkie_talkie::{
    Actor, Arrived, Body, Ended, FindAddressError, Kind, KnownWorkspaces, MailConfig, MailStore,
    MessageReference, Reaches, ReadError, Reference, RepliedTo, ReplyToMessage, SendError,
    SendMessage, Sought, Stands, WalkieTalkieEvent,
};

fn workspaces(mail: &mut Mail) -> &mut Vec<komrade_walkie_talkie::KnownWorkspace> {
    match &mut mail.addresses.as_mut().unwrap().projects[0].workspaces {
        KnownWorkspaces::Read(workspaces) => workspaces,
        KnownWorkspaces::NotRead { .. } => panic!("they are read"),
    }
}

#[tokio::test]
async fn a_reply_goes_to_whoever_wrote_that_and_names_it() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();

    let by_its_reader = mail.reply(agent(MAIN), replying("1", 1, "On main."));
    let by_its_reader = by_its_reader.await.unwrap();
    let to_my_own = mail.reply(agent(API), replying("3", 1, "Or on release?"));
    let to_my_own = to_my_own.await.unwrap();
    let mine = mail.reply(Actor::Me, replying("1", 1, "On main.")).await;

    assert_eq!(by_its_reader.to.to_string(), API);
    let reaches = Reaches::Session(API.parse().unwrap());
    assert_eq!(by_its_reader.reaches, reaches);
    assert_eq!(by_its_reader.safehouse, safehouse_id(1));
    assert_eq!(to_my_own.to.to_string(), MAIN, "to whom it was sent");
    assert_eq!(mine.unwrap().to.to_string(), API, "I read all mail");
    let kept = mail.store.message(&by_its_reader.id).await;
    let kept = kept.unwrap().unwrap();
    assert_eq!((kept.kind, &kept.subject), (Kind::Note, &None));
    let replied_to = RepliedTo {
        message: message_id(1),
        from: API.parse().unwrap(),
    };
    assert_eq!(kept.replied_to(), Some(&replied_to));
    let checked = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [2, 4]);
}

#[tokio::test]
async fn the_event_of_a_reply_names_what_it_replies_to_and_another_message_there_replies_to_none() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    mail.reply(agent(MAIN), replying("1", 1, "On main."))
        .await
        .unwrap();
    let into_the_safehouse = SendMessage {
        within: Some(safehouse_id(1)),
        ..note("2", API, "And then on release.")
    };
    mail.send(agent(MAIN), into_the_safehouse).await.unwrap();

    let sent = mail.events.iter().filter_map(|event| match event {
        WalkieTalkieEvent::MessageSent(moved) => Some(moved),
        WalkieTalkieEvent::MessageArrived(_)
        | WalkieTalkieEvent::MessageHandedOver { .. }
        | WalkieTalkieEvent::AgentWentOn { .. } => None,
    });
    let sent: Vec<_> = sent
        .map(|it| (it.safehouse.clone(), it.replies_to.clone()))
        .collect();
    let there = safehouse_id(1);
    let expected = [
        (there.clone(), None),
        (there.clone(), Some(message_id(1))),
        (there, None),
    ];
    assert_eq!(sent, expected);
}

#[tokio::test]
async fn nobody_replies_to_mail_that_they_do_not_have() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();

    for (actor, number) in [(agent(REVIEWER), 1), (agent(MAIN), 2), (Actor::Me, 7)] {
        let refused = mail.reply(actor, replying("1", number, "On main.")).await;
        let message = MessageReference::Id(message_id(number));
        assert_eq!(refused, Err(SendError::NoSuchMessage { message }));
    }
}

/// What cannot be read is said to whoever it belongs to alone. To others it is not there, as a message that can be read
/// is not.
#[tokio::test]
async fn nobody_learns_of_damaged_mail_of_others() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    mail.store.make_unreadable(message_id(1));

    for named in [
        Reference::Message(message_id(1)),
        Reference::Number(1.try_into().unwrap()),
        Reference::Safehouse(safehouse_id(1)),
    ] {
        let of_another = mail.read(agent(REVIEWER), named.clone()).await;
        assert!(
            matches!(of_another, Err(ReadError::NotFound { .. })),
            "{of_another:?}"
        );
        for reader in [agent(API), agent(MAIN), Actor::Me] {
            let its_own = mail.read(reader, named.clone()).await;
            assert!(
                matches!(its_own, Err(ReadError::NotRead { .. })),
                "{its_own:?}"
            );
        }
    }
    let reply = mail
        .reply(agent(REVIEWER), replying("1", 1, "On main."))
        .await;
    let message = MessageReference::Id(message_id(1));
    assert_eq!(reply, Err(SendError::NoSuchMessage { message }));
    let within = SendMessage {
        within: Some(safehouse_id(1)),
        ..note("2", MAIN, "On main")
    };
    let within = mail.send(agent(REVIEWER), within).await;
    let safehouse = safehouse_id(1);
    assert_eq!(within, Err(SendError::NoSuchSafehouse { safehouse }));
}

#[tokio::test]
async fn a_damaged_message_keeps_nobody_from_replying_in_its_safehouse() {
    for damaged in [1, 2] {
        let mut mail = Mail::new();
        let first = mail.send(agent(API), note("1", MAIN, "Which base?")).await;
        let mut aside = note("2", REVIEWER, "And the port?");
        aside.within = Some(first.unwrap().safehouse);
        mail.send(agent(API), aside).await.unwrap();
        mail.store.make_unreadable(message_id(damaged));

        let sent = mail.reply(agent(MAIN), replying("3", 1, "main")).await;

        assert_eq!(sent.map(|it| it.id), Ok(message_id(3)), "{damaged}");
        let replies = Sought::RepliesTo(message_id(1));
        let looked = mail.look_for(agent(API), replies).await;
        assert_eq!(looked, Ok(Arrived::Yes), "{damaged}");
    }
}

#[tokio::test]
async fn a_reply_that_comes_again_sends_nothing_and_has_the_first_answer() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    let reply = replying("1", 1, "On main.");
    let first = mail.reply(agent(MAIN), reply.clone()).await;
    mail.reply(agent(MAIN), replying("2", 1, "Really."))
        .await
        .unwrap();

    let by_number = ReplyToMessage {
        message: MessageReference::Number(1.try_into().unwrap()),
        ..reply.clone()
    };
    for again in [reply.clone(), by_number] {
        assert_eq!(mail.reply(agent(MAIN), again).await, first);
    }
    let book = mail.store.book().await.unwrap().unwrap();
    assert_eq!(book.last.get(), 3);

    let used = Err(SendError::RequestUsed {
        request: request_id("1"),
    });
    let other_words = replying("1", 1, "On release.");
    assert_eq!(mail.reply(agent(MAIN), other_words).await, used);
    let other_message = replying("1", 3, "On main.");
    assert_eq!(mail.reply(agent(MAIN), other_message).await, used);
    // A message with the same words to the same address is no reply.
    let sent = SendMessage {
        body: Body::new("On main.").unwrap(),
        ..note("1", API, "Which base?")
    };
    assert_eq!(mail.send(agent(MAIN), sent).await, used);
    let of_a_send = replying("1", 1, "On main.");
    assert_eq!(mail.reply(agent(API), of_a_send).await, used);
}

#[tokio::test]
async fn a_reply_that_is_not_kept_can_be_sent_again() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    mail.store.fail_saves();
    let reply = replying("1", 1, "On main.");

    let refused = mail.reply(agent(MAIN), reply.clone()).await;
    assert!(matches!(refused, Err(SendError::NotKept { .. })));

    mail.store.keep_saves();
    let sent = mail.reply(agent(MAIN), reply).await;
    assert_eq!(sent.unwrap().id, message_id(2));
}

#[tokio::test]
async fn a_reply_finds_a_session_that_was_renamed_and_not_the_next_one_of_its_name() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    let api = &mut workspaces(&mut mail)[0].sessions;
    let id = api.remove(&"claude".parse().unwrap()).unwrap();
    api.insert("worker".parse().unwrap(), id);
    api.insert("claude".parse().unwrap(), "the next".into());

    let sent = mail.reply(agent(MAIN), replying("1", 1, "On main.")).await;

    assert_eq!(sent.unwrap().to.to_string(), "worker@kp/0.19/api");
    let next = Actor::Session {
        id: "the next".into(),
        address: Some(API.parse().unwrap()),
    };
    let checked = mail.check(next, checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), []);
    let checked = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [2]);
}

#[tokio::test]
async fn a_reply_to_a_session_that_ended_is_sent_and_says_who_reads_it() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    // The next session has the address, and none of this is for it.
    let api = &mut workspaces(&mut mail)[0].sessions;
    api.insert("claude".parse().unwrap(), "the next".into());
    let reply = replying("1", 1, "On main.");

    let sent = mail.reply(agent(MAIN), reply.clone()).await.unwrap();
    let again = mail.reply(agent(MAIN), reply).await.unwrap();

    assert_eq!(sent.reaches, Reaches::SessionEnded(API.parse().unwrap()));
    assert_eq!(again, sent);
    let next = Actor::Session {
        id: "the next".into(),
        address: Some(API.parse().unwrap()),
    };
    let checked = mail.check(next, checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), []);
}

#[tokio::test]
async fn a_session_without_an_address_is_not_said_to_have_ended_and_finds_its_reply() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    // Its place is not kept yet, or another session was given its name.
    let api = &mut workspaces(&mut mail)[0].sessions;
    let id = api.remove(&"claude".parse().unwrap()).unwrap();
    let book = mail.addresses.as_mut().unwrap();
    book.without_address.insert(id.clone());
    let reply = replying("1", 1, "On main.");

    let sent = mail.reply(agent(MAIN), reply.clone()).await.unwrap();
    assert_eq!(
        sent.reaches,
        Reaches::SessionWithoutAddress(API.parse().unwrap())
    );

    mail.addresses.as_mut().unwrap().without_address.clear();
    let ended = mail.reply(agent(MAIN), reply).await.unwrap();
    assert_eq!(ended.reaches, Reaches::SessionEnded(API.parse().unwrap()));

    let api = &mut workspaces(&mut mail)[0].sessions;
    api.insert("worker".parse().unwrap(), id.clone());
    let again = Actor::Session {
        id,
        address: Some("worker@kp/0.19/api".parse().unwrap()),
    };
    let checked = mail.check(again, checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [2]);
}

#[tokio::test]
async fn a_session_whose_project_was_removed_finds_my_reply_once_it_is_declared_again() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "tom", "Which base?"))
        .await
        .unwrap();
    let book = mail.addresses.as_mut().unwrap();
    let kp = book.projects.remove(0);
    book.without_address.insert(API.into());

    let sent = mail.reply(Actor::Me, replying("1", 1, "On main.")).await;

    let sent = sent.unwrap();
    assert_eq!(
        sent.reaches,
        Reaches::SessionWithoutAddress(API.parse().unwrap())
    );

    let book = mail.addresses.as_mut().unwrap();
    book.projects.insert(0, kp);
    book.without_address.clear();
    let checked = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [2]);
}

#[tokio::test]
async fn nothing_is_sent_to_a_workspace_that_ended_or_is_not_known_now() {
    let mut mail = Mail::new();
    let far = "claude@far/login";
    let living = workspace("far/login", Stands::Living, &["claude"]);
    let read = project("far", "fr", KnownWorkspaces::Read(vec![living]));
    mail.addresses.as_mut().unwrap().projects.push(read);
    mail.send(agent(API), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    mail.send(agent(far), note("1", MAIN, "Which base?"))
        .await
        .unwrap();
    workspaces(&mut mail)[0].stands = Stands::Ended(Ended::Archived);
    mail.addresses.as_mut().unwrap().projects[2] = not_read();

    let gone = mail.reply(agent(MAIN), replying("1", 1, "On main.")).await;
    let not_known = mail.reply(agent(MAIN), replying("2", 2, "On main.")).await;

    assert!(
        matches!(
            gone,
            Err(SendError::Address {
                error: FindAddressError::WorkspaceGone { .. }
            })
        ),
        "{gone:?}"
    );
    assert!(
        matches!(
            not_known,
            Err(SendError::Address {
                error: FindAddressError::NotKnownNow { .. }
            })
        ),
        "{not_known:?}"
    );
}

#[tokio::test]
async fn where_a_message_of_an_agent_does_not_fit_its_reply_does_not_and_mine_does() {
    let full_safehouse = MailConfig {
        messages_in_a_safehouse: 1,
        ..MailConfig::default()
    };
    let full_mailbox = MailConfig {
        unread_in_a_mailbox: 1,
        ..MailConfig::default()
    };
    let address = API.parse().unwrap();
    for (config, error) in [
        (full_safehouse, SendError::SafehouseFull { most: 1 }),
        (full_mailbox, SendError::MailboxFull { address, most: 1 }),
    ] {
        let mut mail = Mail::with(config);
        mail.send(agent(API), note("1", MAIN, "Which base?"))
            .await
            .unwrap();
        mail.send(agent(REVIEWER), note("1", API, "The port"))
            .await
            .unwrap();

        let refused = mail.reply(agent(MAIN), replying("1", 1, "On main.")).await;
        let mine = mail.reply(Actor::Me, replying("1", 1, "On main.")).await;

        assert_eq!(refused, Err(error));
        assert!(mine.is_ok(), "{mine:?}");
    }
}
