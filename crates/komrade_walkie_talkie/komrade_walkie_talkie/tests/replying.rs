//! Questions, and the replies that close them.

mod common;

use common::{
    API, MAIN, Mail, REVIEWER, agent, checking, choosing, message_id, not_read, note, numbers,
    project, replying, request_id, safehouse_id, workspace,
};
use komrade_walkie_talkie::{
    Actor, Advice, AskQuestion, Asked, Asks, Body, Comes, Ended, FindAddressError, Holder, Kind,
    KnownWorkspaces, Lacking, MailConfig, MailStore, MessageReference, Only, Question, Reaches,
    ReadError, Reference, ReplyToMessage, Says, SendError, SendMessage, Stands, Wants, Why,
};

fn question(request: &str, to: &str) -> SendMessage {
    SendMessage {
        says: Says::Question {
            asks: Box::default(),
        },
        ..note(request, to, "Which base?")
    }
}

fn workspaces(mail: &mut Mail) -> &mut Vec<komrade_walkie_talkie::KnownWorkspace> {
    match &mut mail.addresses.as_mut().unwrap().projects[0].workspaces {
        KnownWorkspaces::Read(workspaces) => workspaces,
        KnownWorkspaces::NotRead { .. } => panic!("they are read"),
    }
}

async fn waiting(mail: &mut Mail, actor: Actor) -> usize {
    let waiting = mail.list(actor, None, &[Only::Waiting]).await.unwrap();
    waiting.safehouses.len()
}

#[tokio::test]
async fn the_first_answer_closes_a_question_and_a_later_one_still_arrives() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
    mail.check(agent(MAIN), checking("a")).await.unwrap();
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 1, "it was only read");

    let first = replying("1", 1, "On main.");
    let first = mail.reply(agent(MAIN), first).await.unwrap();
    let later = replying("2", 1, "On release, sorry.");
    let later = mail.reply(agent(MAIN), later).await.unwrap();

    assert_eq!(first.closes, Some(message_id(1)));
    assert_eq!(first.to.to_string(), API);
    assert_eq!(first.reaches, Reaches::Session(API.parse().unwrap()));
    assert_eq!(first.safehouse, safehouse_id(1));
    assert_eq!(later.closes, None);
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 0);
    let checked = mail.check(agent(API), checking("b")).await.unwrap();
    assert_eq!(numbers(&checked), [2, 3]);
    let comes = checked.messages.iter().map(|it| it.message.kind.clone());
    let answer = |comes| Kind::Answer { comes };
    assert!(comes.eq([answer(Comes::First), answer(Comes::Later)]));
    let answer = &checked.messages[0].message;
    assert_eq!(answer.in_reply_to, Some(message_id(1)));
    assert_eq!(answer.subject, None);
    assert_eq!(answer.asked_by(), Some(&API.parse().unwrap()));
}

#[tokio::test]
async fn a_question_that_was_answered_unread_is_still_read_once() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
    mail.reply(agent(MAIN), replying("1", 1, "On main."))
        .await
        .unwrap();

    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 0);
    let checked = mail.check(agent(MAIN), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [1]);
    let nothing = mail.check(agent(MAIN), checking("b")).await.unwrap();
    assert_eq!(numbers(&nothing), []);
}

#[tokio::test]
async fn i_answer_a_question_to_me_and_one_that_an_agent_asked_another() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", "tom")).await.unwrap();
    mail.send(agent(API), question("2", MAIN)).await.unwrap();
    mail.check(agent(MAIN), checking("a")).await.unwrap();
    assert_eq!(mail.mine().await.unwrap().waits.len(), 1);
    let changed = mail.mine_changed;

    let to_me = mail.reply(Actor::Me, replying("1", 1, "On main.")).await;
    let to_another = mail.reply(Actor::Me, replying("2", 2, "On main.")).await;

    assert_eq!(to_me.unwrap().closes, Some(message_id(1)));
    assert_eq!(mail.mine().await.unwrap().waits, []);
    assert_eq!(mail.mine_changed, changed + 2);
    let to_another = to_another.unwrap();
    assert_eq!(to_another.closes, Some(message_id(2)));
    assert_eq!(to_another.to.to_string(), API, "it goes to who asked");
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 0);
    let checked = mail.check(agent(API), checking("b")).await.unwrap();
    assert_eq!(numbers(&checked), [3, 4]);
}

#[tokio::test]
async fn whoever_did_not_read_a_question_before_it_was_closed_is_told_that_it_is() {
    let mut mail = Mail::new();
    // To the session, and to the workspace whose main session it is.
    for (request, to) in [("1", MAIN), ("2", "kp/0.19/main"), ("3", MAIN)] {
        mail.send(agent(API), question(request, to)).await.unwrap();
    }
    for (request, answered) in [("1", 1), ("2", 2)] {
        mail.reply(Actor::Me, replying(request, answered, "On main."))
            .await
            .unwrap();
    }

    let checked = mail.check(agent(MAIN), checking("a")).await.unwrap();
    let again = mail.check(agent(MAIN), checking("a")).await.unwrap();

    assert_eq!(numbers(&checked), [1, 2, 3]);
    assert_eq!(checked.closed, [message_id(1), message_id(2)]);
    assert_eq!(again.closed, checked.closed, "the same request again");
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 1);
}

#[tokio::test]
async fn a_reply_to_what_is_no_question_of_somebody_else_is_a_note() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
    mail.send(agent(API), note("2", MAIN, "The port"))
        .await
        .unwrap();

    let to_my_own = replying("3", 1, "Or on release?");
    let to_my_own = mail.reply(agent(API), to_my_own).await.unwrap();
    let to_a_note = replying("1", 2, "Thanks.");
    let to_a_note = mail.reply(agent(MAIN), to_a_note).await.unwrap();

    assert_eq!(to_my_own.to.to_string(), MAIN, "to whom it was sent");
    assert_eq!(to_a_note.to.to_string(), API);
    for sent in [to_my_own, to_a_note] {
        assert_eq!(sent.closes, None);
        let kept = mail.store.message(&sent.id).await.unwrap().unwrap();
        assert_eq!(kept.kind, Kind::Note);
    }
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 1, "it stays open");
}

#[tokio::test]
async fn the_reply_to_an_escalation_is_its_answer_and_closes_it() {
    let escalation = |request, to| SendMessage {
        says: Says::Escalation,
        ..note(request, to, "The disk is full")
    };
    let mut mail = Mail::with(MailConfig {
        messages_in_a_safehouse: 1,
        ..MailConfig::default()
    });
    mail.send(agent(API), escalation("1", "tom")).await.unwrap();
    mail.send(agent(API), escalation("2", MAIN)).await.unwrap();

    let mine = mail.reply(Actor::Me, replying("1", 1, "Go on.")).await;
    let of_an_agent = mail.reply(agent(MAIN), replying("1", 2, "Go on.")).await;
    let later = mail.reply(agent(MAIN), replying("2", 2, "Really.")).await;

    assert_eq!(mine.unwrap().closes, Some(message_id(1)));
    assert_eq!(mail.mine().await.unwrap().waits, [], "nobody read it");
    assert_eq!(of_an_agent.unwrap().closes, Some(message_id(2)));
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 0);
    assert_eq!(later, Err(SendError::SafehouseFull { most: 1 }));
    let checked = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [3, 4]);
    for answer in &checked.messages {
        let comes = Comes::First;
        assert_eq!(answer.message.kind, Kind::Answer { comes });
    }
}

#[tokio::test]
async fn nobody_replies_to_mail_that_they_do_not_have() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();

    for (actor, number) in [(agent(REVIEWER), 1), (agent(MAIN), 2), (Actor::Me, 7)] {
        let refused = mail.reply(actor, replying("1", number, "On main.")).await;
        let message = MessageReference::Id(message_id(number));
        assert_eq!(refused, Err(SendError::NoSuchMessage { message }));
    }
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 1);
}

/// What cannot be read is said to whoever it belongs to alone. To others it is not there, as a message that can be read
/// is not.
#[tokio::test]
async fn nobody_learns_of_damaged_mail_of_others() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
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
async fn a_reply_that_comes_again_sends_nothing_and_has_the_first_answer() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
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
async fn a_reply_that_is_not_kept_closes_nothing() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
    mail.store.fail_saves();
    let reply = replying("1", 1, "On main.");

    let refused = mail.reply(agent(MAIN), reply.clone()).await;
    assert!(matches!(refused, Err(SendError::NotKept { .. })));
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 1);

    mail.store.keep_saves();
    let sent = mail.reply(agent(MAIN), reply).await.unwrap();
    assert_eq!(sent.closes, Some(message_id(1)));
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 0);
}

#[tokio::test]
async fn an_answer_finds_a_session_that_was_renamed_and_not_the_next_one_of_its_name() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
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
async fn an_answer_to_a_session_that_ended_closes_the_question_and_says_who_reads_it() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
    // The next session has the address, and none of this is for it.
    let api = &mut workspaces(&mut mail)[0].sessions;
    api.insert("claude".parse().unwrap(), "the next".into());
    let reply = replying("1", 1, "On main.");

    let sent = mail.reply(agent(MAIN), reply.clone()).await.unwrap();
    let again = mail.reply(agent(MAIN), reply).await.unwrap();

    assert_eq!(sent.reaches, Reaches::SessionEnded(API.parse().unwrap()));
    assert_eq!(sent.closes, Some(message_id(1)));
    assert_eq!(again, sent);
    let asked = Holder::Session { id: MAIN.into() };
    let asked = mail.store.mailbox(&asked).await.unwrap();
    assert_eq!(asked.entries()[0].wants, Wants::Nothing);
    let next = Actor::Session {
        id: "the next".into(),
        address: Some(API.parse().unwrap()),
    };
    let checked = mail.check(next, checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), []);
}

#[tokio::test]
async fn a_session_without_an_address_is_not_said_to_have_ended_and_finds_its_answer() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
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
    assert_eq!(sent.closes, Some(message_id(1)));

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
async fn a_session_whose_project_was_removed_finds_my_answer_once_it_is_declared_again() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", "tom")).await.unwrap();
    let book = mail.addresses.as_mut().unwrap();
    let kp = book.projects.remove(0);
    book.without_address.insert(API.into());

    let sent = mail.reply(Actor::Me, replying("1", 1, "On main.")).await;

    let sent = sent.unwrap();
    assert_eq!(
        sent.reaches,
        Reaches::SessionWithoutAddress(API.parse().unwrap())
    );
    assert_eq!(sent.closes, Some(message_id(1)));
    assert!(mail.mine().await.unwrap().waits.is_empty());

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
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
    mail.send(agent(far), question("1", MAIN)).await.unwrap();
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
    let left = waiting(&mut mail, agent(MAIN)).await;
    assert_eq!(left, 1, "nobody waits in the one that ended");
}

#[tokio::test]
async fn a_safehouse_that_is_full_takes_the_first_answer_and_no_other_reply_of_an_agent() {
    let mut mail = Mail::with(MailConfig {
        messages_in_a_safehouse: 1,
        ..MailConfig::default()
    });
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
    let full = || Err(SendError::SafehouseFull { most: 1 });

    let to_my_own = mail
        .reply(agent(API), replying("2", 1, "Or release?"))
        .await;
    let first = mail.reply(agent(MAIN), replying("1", 1, "On main.")).await;
    let later = mail.reply(agent(MAIN), replying("2", 1, "Sorry.")).await;
    let mine = mail.reply(Actor::Me, replying("1", 1, "On release.")).await;

    assert_eq!(to_my_own, full());
    assert_eq!(first.unwrap().closes, Some(message_id(1)));
    assert_eq!(later, full());
    assert_eq!(mine.unwrap().closes, None);
}

#[tokio::test]
async fn a_mailbox_that_is_full_takes_the_first_answer_and_nothing_else() {
    let mut mail = Mail::with(MailConfig {
        entries_in_a_mailbox: 1,
        ..MailConfig::default()
    });
    mail.send(agent(API), question("1", MAIN)).await.unwrap();
    mail.send(agent(REVIEWER), note("1", API, "The port"))
        .await
        .unwrap();
    let full = || {
        let address = API.parse().unwrap();
        Err(SendError::MailboxFull { address, most: 1 })
    };

    let another = mail.send(agent(REVIEWER), note("2", API, "It is up")).await;
    let first = mail.reply(agent(MAIN), replying("1", 1, "On main.")).await;
    let later = mail.reply(agent(MAIN), replying("2", 1, "Sorry.")).await;

    assert_eq!(another, full());
    assert_eq!(first.unwrap().closes, Some(message_id(1)));
    assert_eq!(later, full());
    let checked = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [2, 3]);
}

#[tokio::test]
async fn an_agent_asks_and_i_send_a_question() {
    let mut mail = Mail::new();
    let ask = |to: &str| AskQuestion {
        request: request_id("1"),
        asked: Asked::Somebody {
            to: to.to_owned(),
            within: None,
        },
        question: Question::new("Which base?\nRelease or main?").unwrap(),
        asks: Box::new(choosing(["release", "main"])),
    };

    let sent = mail.ask_question(agent(API), ask("claude@main")).await;
    let again = mail.ask_question(agent(API), ask("claude@main")).await;
    let mine = mail.ask_question(Actor::Me, ask(API)).await;

    assert_eq!(again, sent);
    let sent = sent.unwrap();
    assert_eq!(sent.to.to_string(), MAIN);
    let kept = mail.store.message(&sent.id).await.unwrap().unwrap();
    let asks = Box::new(choosing(["release", "main"]));
    let instead_of = None;
    assert_eq!(kept.kind, Kind::Question { asks, instead_of });
    assert_eq!(kept.subject.unwrap().as_str(), "Which base?");
    assert_eq!(kept.body.as_str(), "Which base?\nRelease or main?");
    assert_eq!(mine, Err(SendError::NotASession));
    assert_eq!(waiting(&mut mail, agent(MAIN)).await, 1);
}

#[tokio::test]
async fn a_question_of_an_agent_that_i_cannot_decide_on_goes_back_and_leaves_nothing_behind() {
    let mut mail = Mail::new();
    let asks = |request: &str, to: &str, asks: Asks| SendMessage {
        says: Says::Question {
            asks: Box::new(asks),
        },
        ..note(request, to, "Do we stack?")
    };
    let why = || Why::new("it is about taste").unwrap();
    let none = || Some(Advice::NoPreference { why: why() });
    let bare = || choosing(["yes", "no"]);
    let as_it_is = |advice| {
        let choices = bare().choices().cloned();
        Asks::new(choices, advice, None, None, Some(why())).unwrap()
    };

    let back = mail.send(agent(API), asks("1", "tom", bare())).await;
    let unadvised = mail
        .send(agent(API), asks("1", "tom", as_it_is(None)))
        .await;
    assert_eq!(waiting(&mut mail, Actor::Me).await, 0);
    let sent = mail
        .send(agent(API), asks("1", "tom", as_it_is(none())))
        .await;
    let open = mail
        .send(agent(API), asks("2", "tom", Asks::default()))
        .await;
    let to_an_agent = mail.send(agent(API), asks("3", MAIN, bare())).await;
    let mine = mail.send(Actor::Me, asks("1", API, bare())).await;

    let answers = vec![1, 2];
    assert_eq!(
        back,
        Err(SendError::GoesBack {
            lacks: vec![Lacking::WhatAnswersLeadTo { answers }, Lacking::Advice]
        })
    );
    assert_eq!(
        unadvised,
        Err(SendError::GoesBack {
            lacks: vec![Lacking::Advice]
        })
    );
    // The request that went back is free still, and so is the first number.
    assert_eq!(sent.unwrap().id, message_id(1));
    for sent in [open, to_an_agent, mine] {
        assert!(sent.is_ok(), "{sent:?}");
    }
}
