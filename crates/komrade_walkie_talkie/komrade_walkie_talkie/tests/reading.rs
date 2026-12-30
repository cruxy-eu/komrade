//! Who is handed which mail, and what stays unread.

mod common;

use common::{
    API, MAIN, Mail, REVIEWER, agent, checking, message_id, note, numbers, request_id, safehouse_id,
};
use komrade_walkie_talkie::{
    Actor, AddressesError, Answer, Body, CheckError, CheckMail, Entry, FindAddressError, Holder,
    ListError, MailChanges, MailConfig, MailStore, Mailbox, Only, ReadError, Reference, Request,
    SendMessage, Then, Wakes, Writer,
};

/// A message from the session at `API` to me, whose body has so many characters.
fn long(request: &str, characters: usize) -> SendMessage {
    SendMessage {
        body: Body::new(&"a".repeat(characters)).unwrap(),
        ..note(request, "tom", "Long")
    }
}

#[tokio::test]
async fn mail_is_handed_over_once_and_in_order() {
    let mut mail = Mail::new();
    mail.send(agent(MAIN), note("1", API, "One")).await.unwrap();
    mail.send(Actor::Me, note("1", API, "Two")).await.unwrap();
    mail.send(agent(MAIN), note("2", REVIEWER, "Not for it"))
        .await
        .unwrap();

    let first = mail.check(agent(API), checking("a")).await.unwrap();
    let second = mail.check(agent(API), checking("b")).await.unwrap();

    assert_eq!(first.address.to_string(), API);
    assert_eq!((numbers(&first), first.left), (vec![1, 2], 0));
    assert_eq!((numbers(&second), second.left), (vec![], 0));
}

#[tokio::test]
async fn of_two_checks_at_once_the_second_finds_nothing() {
    let mut mail = Mail::new();
    mail.send(agent(MAIN), note("1", API, "One")).await.unwrap();

    let (one, mut outputs) = mail.asked(agent(API), Request::Check(checking("a")));
    let (two, waiting) = mail.asked(agent(API), Request::Check(checking("b")));
    assert_eq!(waiting, [], "the second waits for the first");
    outputs.extend(waiting);
    let answers = mail.carry_out(outputs).await;

    let handed: Vec<_> = answers
        .iter()
        .map(|(ticket, answer)| match answer {
            Answer::Checked(Ok(checked)) => (*ticket, numbers(checked)),
            other => panic!("another answer: {other:?}"),
        })
        .collect();
    assert_eq!(handed, [(one, vec![1]), (two, vec![])]);
}

#[tokio::test]
async fn a_check_that_comes_again_is_handed_the_same_mail() {
    let mut mail = Mail::new();
    mail.send(agent(MAIN), note("1", API, "One")).await.unwrap();
    let first = mail.check(agent(API), checking("a")).await.unwrap();
    mail.send(agent(MAIN), note("2", API, "Two")).await.unwrap();

    let again = mail.check(agent(API), checking("a")).await.unwrap();

    assert_eq!(again.messages, first.messages);
    assert_eq!(again.left, 1);
    let next = mail.check(agent(API), checking("b")).await.unwrap();
    assert_eq!(numbers(&next), [2]);
}

#[tokio::test]
async fn looking_leaves_the_mail_unread() {
    let mut mail = Mail::new();
    mail.send(agent(MAIN), note("1", API, "One")).await.unwrap();
    let look = CheckMail {
        then: Then::LeaveUnread,
        ..checking("a")
    };

    for _ in 0..2 {
        let looked = mail.check(agent(API), look.clone()).await.unwrap();
        assert_eq!(numbers(&looked), [1]);
    }

    let checked = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [1]);
}

#[tokio::test]
async fn mail_that_could_not_be_marked_read_comes_again() {
    let mut mail = Mail::new();
    mail.send(agent(MAIN), note("1", API, "One")).await.unwrap();
    mail.events.clear();
    mail.store.fail_saves();

    let checked = mail.check(agent(API), checking("a")).await.unwrap();

    assert_eq!(numbers(&checked), [1]);
    assert!(checked.not_marked.is_some());
    assert_eq!(mail.events, [], "nobody hears that it was handed over");
    mail.store.keep_saves();
    let again = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!((numbers(&again), again.not_marked), (vec![1], None));
}

#[tokio::test]
async fn a_check_has_as_much_text_as_its_reader_takes_and_says_what_is_left() {
    let mut mail = Mail::new();
    for (request, characters) in [("1", 3_000), ("2", 3_000), ("3", 10)] {
        mail.send(agent(API), long(request, characters))
            .await
            .unwrap();
    }
    let check = |request: &str, characters| CheckMail {
        characters,
        ..checking(request)
    };

    let first = mail.check(Actor::Me, check("a", 5_000)).await.unwrap();
    let second = mail.check(Actor::Me, check("b", 100)).await.unwrap();
    let third = mail.check(Actor::Me, check("c", 0)).await.unwrap();

    assert_eq!((numbers(&first), first.left), (vec![1], 2));
    assert_eq!(
        (numbers(&second), second.left),
        (vec![2], 1),
        "one is always handed over"
    );
    assert_eq!((numbers(&third), third.left), (vec![3], 0));
}

#[tokio::test]
async fn text_is_counted_as_it_is_printed() {
    let mut mail = Mail::new();
    let lines = |request: &str, body: &str| SendMessage {
        body: Body::new(body).unwrap(),
        ..note(request, "tom", "Lines")
    };
    // Each line break is printed with a `> ` after it, so of 8,000 no more than 2,666 fit in a message.
    for request in ["1", "2", "3"] {
        mail.send(agent(API), lines(request, &"\n".repeat(8_000)))
            .await
            .unwrap();
    }

    let checked = mail.check(Actor::Me, checking("a")).await.unwrap();

    assert_eq!((numbers(&checked), checked.left), (vec![1, 2], 1));
    let first = &checked.messages[0];
    assert_eq!(first.message.body.characters(), 2_666);
    assert_eq!(first.cut_of, Some(8_000));
}

#[tokio::test]
async fn what_a_list_cannot_read_is_named() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "tom", "Which base?"))
        .await
        .unwrap();
    mail.send(agent(API), note("2", "tom", "Two"))
        .await
        .unwrap();
    mail.store.make_unreadable(message_id(1));

    let listed = mail.list(Actor::Me, None, &[]).await.unwrap();
    let unread = mail.list(Actor::Me, None, &[Only::Unread]).await.unwrap();
    let mine = mail.mine().await.unwrap();

    for listed in [listed, unread] {
        assert_eq!(listed.safehouses.len(), 1);
        assert_eq!(listed.unreadable, [safehouse_id(1)]);
        assert!(!listed.more);
    }
    assert_eq!((mine.unread, mine.safehouses.len()), (2, 1));
    assert_eq!(
        mine.unreadable.into_iter().collect::<Vec<_>>(),
        [safehouse_id(1)]
    );
}

#[tokio::test]
async fn of_a_long_message_the_beginning_is_there_and_the_rest_can_be_read() {
    let mut mail = Mail::new();
    mail.send(agent(API), long("1", 8_000)).await.unwrap();
    mail.send(agent(API), long("2", 8_001)).await.unwrap();

    let checked = mail.check(Actor::Me, checking("a")).await.unwrap();

    let bodies: Vec<_> = checked
        .messages
        .iter()
        .map(|it| (it.message.body.characters(), it.cut_of))
        .collect();
    assert_eq!(bodies, [(8_000, None), (8_000, Some(8_001))]);
    let read = mail
        .read(Actor::Me, Reference::Message(message_id(2)))
        .await;
    assert_eq!(read.unwrap().messages[0].body.characters(), 8_001);
}

#[tokio::test]
async fn a_message_that_cannot_be_read_is_named_and_stays_unread() {
    let mut mail = Mail::new();
    let entries = vec![Entry {
        message: message_id(1),
        safehouse: safehouse_id(1),
        from: API.parse().unwrap(),
        by: Writer::Session { id: API.into() },
        wakes: Wakes::Nobody,
        position: 1,
    }];
    let changes = MailChanges {
        sent: None,
        mailboxes: vec![Mailbox::from_parts(Holder::Me, entries, Vec::new()).unwrap()],
    };
    mail.store.save(&changes).await.unwrap();

    for request in ["a", "b"] {
        let checked = mail.check(Actor::Me, checking(request)).await.unwrap();
        assert_eq!(checked.unreadable, [message_id(1)]);
        assert_eq!((numbers(&checked), checked.left), (vec![], 0));
    }
}

/// More of them than a check reads at once.
#[tokio::test]
async fn messages_that_cannot_be_read_hold_up_none_of_those_after_them() {
    let mut mail = Mail::with(MailConfig {
        unreadable_named: 3,
        ..MailConfig::default()
    });
    let few = || CheckMail {
        characters: 1_000,
        ..checking("a")
    };
    let damaged = 40;
    for number in 1..=damaged {
        let message = note(&number.to_string(), "tom", "Damaged");
        mail.send(agent(MAIN), message).await.unwrap();
        mail.store.make_unreadable(message_id(number));
    }
    for number in [41, 42] {
        let message = SendMessage {
            body: Body::new(&"a".repeat(600)).unwrap(),
            ..note(&number.to_string(), "tom", "Whole")
        };
        mail.send(agent(API), message).await.unwrap();
    }

    let checked = mail.check(Actor::Me, few()).await.unwrap();
    let again = mail.check(Actor::Me, few()).await.unwrap();

    assert_eq!(numbers(&checked), [41]);
    assert_eq!(checked.unreadable, [1, 2, 3].map(message_id));
    assert_eq!(checked.more_unreadable, 37);
    assert_eq!(checked.left, 1);
    assert_eq!(numbers(&again), [41], "the same request has the same mail");
    let next = CheckMail {
        request: request_id("b"),
        ..few()
    };
    let next = mail.check(Actor::Me, next).await.unwrap();
    assert_eq!((numbers(&next), next.left), (vec![42], 0));
    assert_eq!(next.more_unreadable, 37, "they stay unread");
}

#[tokio::test]
async fn who_has_no_address_has_no_mail() {
    let mut mail = Mail::new();
    let free = || Actor::Session {
        id: "free".into(),
        address: None,
    };
    let named = || Reference::Safehouse(safehouse_id(1));

    let checked = mail.check(free(), checking("a")).await;
    let listed = mail.list(free(), None, &[]).await;
    let read = mail.read(free(), named()).await;
    assert_eq!(checked, Err(CheckError::NoAddress));
    assert_eq!(listed, Err(ListError::NoAddress));
    assert_eq!(read, Err(ReadError::NoAddress));

    // A session proves its address, and my name is in the fleet directory.
    mail.addresses = Err(AddressesError {
        reason: "not read".to_owned(),
    });
    let checked = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!(checked.workspace_not_known.as_deref(), Some("not read"));
    let mine = mail.check(Actor::Me, checking("a")).await;
    assert!(matches!(mine, Err(CheckError::AddressesNotKnown { .. })));
}

#[tokio::test]
async fn a_list_says_what_is_unread() {
    let mut mail = Mail::new();
    for (request, subject) in [("1", "Which base?"), ("2", "One"), ("3", "Two")] {
        mail.send(agent(API), note(request, "tom", subject))
            .await
            .unwrap();
    }
    let listed = async |mail: &mut Mail, only: &[Only]| {
        let listed = mail.list(Actor::Me, None, only).await.unwrap();
        let safehouses = listed.safehouses.iter();
        let numbers = safehouses.map(|it| (it.safehouse.id.number().get(), it.unread));
        (numbers.collect::<Vec<_>>(), listed.more)
    };

    let newest = (vec![(3, 1), (2, 1)], true);
    assert_eq!(listed(&mut mail, &[]).await, newest);
    assert_eq!(listed(&mut mail, &[Only::Unread]).await, newest);

    mail.check(Actor::Me, checking("a")).await.unwrap();
    assert_eq!(listed(&mut mail, &[Only::Unread]).await, (vec![], false));
}

#[tokio::test]
async fn i_list_the_mail_of_every_address_and_an_agent_its_own() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "One")).await.unwrap();

    let mut mine = mail.list(Actor::Me, Some(MAIN), &[]).await.unwrap();
    let its_own = mail.list(agent(MAIN), Some("claude@."), &[]).await.unwrap();
    let of_another = mail.list(agent(MAIN), Some(API), &[]).await;

    assert_eq!(mine.safehouses.len(), 1);
    assert_eq!(mine.safehouses[0].unread, 1, "nothing was marked read");
    let how_it_begins = mine.safehouses[0].safehouse.last.take();
    assert!(how_it_begins.is_some(), "I am told, and an agent is not");
    assert_eq!(its_own, mine);
    let address = API.parse().unwrap();
    assert_eq!(of_another, Err(ListError::NotYours { address }));
}

#[tokio::test]
async fn the_mail_of_an_address_that_is_gone_is_listed_and_one_that_never_was_is_refused() {
    let mut mail = Mail::new();
    mail.send(agent("gone@kp/0.19/main"), note("1", API, "One"))
        .await
        .unwrap();

    let gone = mail
        .list(Actor::Me, Some("gone@platform/0.19/main"), &[])
        .await;
    let nothing_new = mail
        .list(Actor::Me, Some("gone@kp/0.19/main"), &[Only::Unread])
        .await;

    assert_eq!(gone.unwrap().safehouses.len(), 1);
    assert_eq!(nothing_new.unwrap().safehouses, []);
    for only in [&[][..], &[Only::Unread]] {
        let never = mail.list(Actor::Me, Some("never@kp/0.19/main"), only).await;
        assert!(
            matches!(
                never,
                Err(ListError::Address {
                    error: FindAddressError::Unknown { .. }
                })
            ),
            "{never:?}"
        );
    }
}

#[tokio::test]
async fn an_agent_reads_what_it_took_part_in_and_i_read_everything() {
    let mut mail = Mail::new();
    let within = |request: &str, to: &str| SendMessage {
        within: Some(safehouse_id(1)),
        ..note(request, to, "Go on")
    };
    mail.send(agent(API), note("1", MAIN, "One")).await.unwrap();
    mail.send(agent(MAIN), within("1", API)).await.unwrap();
    mail.send(agent(MAIN), within("2", REVIEWER)).await.unwrap();
    let read = async |mail: &mut Mail, actor: Actor, named: Reference| {
        let read = mail.read(actor, named).await?;
        let messages = read.messages.iter();
        Ok(messages.map(|it| it.id.number().get()).collect::<Vec<_>>())
    };
    let house = || Reference::Safehouse(safehouse_id(1));
    let number = |number: u64| Reference::Number(number.try_into().unwrap());
    let not_found = |named: &str| {
        Err(ReadError::NotFound {
            named: named.to_owned(),
        })
    };

    assert_eq!(read(&mut mail, Actor::Me, house()).await, Ok(vec![1, 2, 3]));
    assert_eq!(
        read(&mut mail, Actor::Me, number(2)).await,
        Ok(vec![1, 2, 3])
    );
    assert_eq!(read(&mut mail, agent(API), house()).await, Ok(vec![1, 2]));
    assert_eq!(read(&mut mail, agent(REVIEWER), house()).await, Ok(vec![3]));

    // Whoever is not in it does not learn that it is there.
    let outside = agent("claude@gadgets/login");
    assert_eq!(
        read(&mut mail, outside, house()).await,
        not_found("sh-7f3a9c-1")
    );
    let of_others = Reference::Message(message_id(3));
    assert_eq!(
        read(&mut mail, agent(API), of_others).await,
        not_found("msg-7f3a9c-3")
    );
    assert_eq!(read(&mut mail, Actor::Me, number(9)).await, not_found("9"));

    let unread = mail.check(agent(MAIN), checking("a")).await.unwrap();
    assert_eq!(
        numbers(&unread),
        [1],
        "reading a safehouse marks nothing read"
    );
}

#[tokio::test]
async fn my_mail_is_what_is_unread_and_the_newest_of_the_rest() {
    let mut mail = Mail::with(MailConfig {
        newest_of_mine: 1,
        ..MailConfig::default()
    });
    mail.send(agent(API), note("1", "tom", "Which base?"))
        .await
        .unwrap();
    mail.send(agent(API), note("2", "tom", "Done"))
        .await
        .unwrap();
    mail.send(agent(API), note("3", "tom", "Done too"))
        .await
        .unwrap();
    mail.check(Actor::Me, checking("c")).await.unwrap();
    let more = SendMessage {
        within: Some(safehouse_id(1)),
        ..note("4", "tom", "And?")
    };
    mail.send(agent(API), more).await.unwrap();
    mail.send(agent(API), note("5", MAIN, "Not mine"))
        .await
        .unwrap();

    mail.safehouses_read = 0;

    let mine = mail.mine().await.unwrap();

    assert_eq!(mail.safehouses_read, 2, "none is read twice");
    assert_eq!(mine.me.to_string(), "tom");
    assert_eq!(mine.unread, 1);
    let listed: Vec<_> = (mine.safehouses.iter())
        .map(|it| (it.safehouse.id.clone(), it.unread))
        .collect();
    assert_eq!(listed, [(safehouse_id(1), 1), (safehouse_id(3), 0)]);
}
