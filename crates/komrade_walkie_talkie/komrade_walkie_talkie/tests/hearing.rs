//! Listening to the mail of others, which is mine alone to do and changes nothing.

mod common;

use common::{
    API, MAIN, Mail, REVIEWER, agent, checking, message_id, not_read, note, numbers, replying,
    safehouse_id,
};
use komrade_walkie_talkie::{
    Actor, FindAddressError, HearError, HearMail, HeardMail, Holder, KnownWorkspaces, MailConfig,
    Scope, Since, ToHear, Wanted, Writer,
};

fn typed(address: &str) -> HearMail {
    HearMail {
        what: ToHear::Address {
            address: address.to_owned(),
            near: None,
        },
        since: Since::After(0),
        most: 10,
    }
}

fn within(scope: Scope) -> HearMail {
    HearMail {
        what: ToHear::Within(scope),
        ..typed("")
    }
}

fn session(address: &str) -> Scope {
    Scope::Of(Writer::Session { id: address.into() })
}

fn positions(heard: &HeardMail) -> Vec<u64> {
    heard.page.messages.iter().map(|it| it.position).collect()
}

/// 1 from `API` to `MAIN`, 2 its answer, 3 from the reviewer to me, 4 from me to the workspace `kp/0.19/main`.
async fn some_mail(mail: &mut Mail) {
    let sent = [
        mail.send(agent(API), note("1", MAIN, "One")).await,
        mail.reply(agent(MAIN), replying("2", 1, "Two")).await,
        mail.send(agent(REVIEWER), note("3", "tom", "Three")).await,
        mail.send(Actor::Me, note("4", "kp/0.19/main", "Four"))
            .await,
    ];
    for sent in sent {
        sent.expect("it is sent");
    }
}

#[tokio::test]
async fn an_address_means_whoever_has_it_and_what_a_workspace_heard() {
    let mut mail = Mail::new();
    some_mail(&mut mail).await;
    let main = "kp/0.19/main".parse().unwrap();

    for (address, full, scope, expected) in [
        ("claude@main", MAIN, session(MAIN), vec![1, 2]),
        ("tom", "tom", Scope::Of(Writer::Me), vec![3, 4]),
        (
            "platform/0.19/main",
            "kp/0.19/main",
            Scope::In(main),
            vec![1, 2, 3, 4],
        ),
        (
            "gadgets/docs",
            "gadgets/docs",
            Scope::In("gadgets/docs".parse().unwrap()),
            vec![],
        ),
    ] {
        let heard = mail.hear(Actor::Me, typed(address)).await.unwrap();
        assert_eq!(heard.scope, scope, "{address}");
        assert_eq!(heard.address, Some(full.parse().unwrap()), "{address}");
        assert_eq!(positions(&heard), expected, "{address}");
    }
}

#[tokio::test]
async fn each_message_is_filed_once_it_is_kept_and_a_retry_files_nothing() {
    let mut mail = Mail::new();
    some_mail(&mut mail).await;
    mail.send(agent(API), note("1", MAIN, "One")).await.unwrap();
    mail.store.fail_saves();
    let refused = mail.send(agent(API), note("9", MAIN, "Lost")).await;
    assert!(refused.is_err());

    let filed: Vec<_> = mail.filed.iter().map(|(position, _)| *position).collect();
    assert_eq!(filed, [1, 2, 3, 4]);
    for scope in [
        Scope::Everything,
        session(MAIN),
        session(REVIEWER),
        Scope::Of(Writer::Me),
        Scope::In("kp/0.19/main".parse().unwrap()),
        Scope::Called(API.parse().unwrap()),
        Scope::Safehouse(safehouse_id(1)),
    ] {
        let held = mail.filed.iter().filter(|(_, filed)| scope.holds(filed));
        let held: Vec<_> = held.map(|(position, _)| *position).collect();
        let heard = mail.hear(Actor::Me, within(scope.clone())).await.unwrap();
        assert_eq!(
            held,
            positions(&heard),
            "{scope:?}: the store says the same"
        );
    }
}

#[tokio::test]
async fn listening_marks_nothing_and_is_mine_alone() {
    let mut mail = Mail::new();
    some_mail(&mut mail).await;
    let (events, changed) = (mail.events.len(), mail.mine_changed);

    mail.hear(Actor::Me, within(Scope::Everything))
        .await
        .unwrap();
    let own = mail.hear(agent(API), typed(API)).await;
    let everything = mail.hear(agent(API), within(Scope::Everything)).await;

    assert_eq!(
        (own, everything),
        (Err(HearError::NotYours), Err(HearError::NotYours))
    );
    assert_eq!((mail.events.len(), mail.mine_changed), (events, changed));
    let checked = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [2], "it is unread still");
}

#[tokio::test]
async fn whoever_is_renamed_is_heard_on_and_a_name_that_nobody_has_has_its_mail_still() {
    let mut mail = Mail::new();
    some_mail(&mut mail).await;
    let scope = mail.hear(Actor::Me, typed(MAIN)).await.unwrap().scope;
    let KnownWorkspaces::Read(workspaces) =
        &mut mail.addresses.as_mut().unwrap().projects[0].workspaces
    else {
        panic!("they are read")
    };
    let sessions = &mut workspaces[1].sessions;
    let id = sessions.remove(&"claude".parse().unwrap()).unwrap();
    sessions.insert("worker".parse().unwrap(), id);

    let renamed = mail.hear(Actor::Me, within(scope)).await.unwrap();
    let before = mail.hear(Actor::Me, typed(MAIN)).await.unwrap();
    let never = mail.hear(Actor::Me, typed("nobody@kp/0.19/main")).await;

    let worker = "worker@kp/0.19/main".parse().unwrap();
    assert_eq!(
        (renamed.address.as_ref(), positions(&renamed)),
        (Some(&worker), vec![1, 2])
    );
    assert_eq!(before.scope, Scope::Called(MAIN.parse().unwrap()));
    assert_eq!(positions(&before), [1, 2]);
    assert!(matches!(
        never,
        Err(HearError::Address {
            error: FindAddressError::Unknown { .. }
        })
    ));
}

#[tokio::test]
async fn what_is_not_known_or_not_there_is_no_silence() {
    let mut mail = Mail::new();
    some_mail(&mut mail).await;
    mail.addresses.as_mut().unwrap().projects.push(not_read());

    let not_known = mail.hear(Actor::Me, typed("claude@far/api")).await;
    let none = mail
        .hear(Actor::Me, within(Scope::Safehouse(safehouse_id(77))))
        .await;
    mail.unreadable = |wanted| matches!(wanted, Wanted::Page { .. });
    let torn = mail.hear(Actor::Me, within(Scope::Everything)).await;

    assert!(matches!(
        not_known,
        Err(HearError::Address {
            error: FindAddressError::NotKnownNow { .. }
        })
    ));
    let safehouse = safehouse_id(77);
    assert_eq!(none, Err(HearError::NoSuchSafehouse { safehouse }));
    assert!(matches!(torn, Err(HearError::NotRead { .. })));
}

#[tokio::test]
async fn long_messages_come_a_few_at_a_time_and_one_that_is_damaged_is_there() {
    let mut mail = Mail::with(MailConfig {
        heard_bytes: 3,
        ..MailConfig::default()
    });
    some_mail(&mut mail).await;
    mail.store.make_unreadable(message_id(3));
    let from = |after| HearMail {
        since: Since::After(after),
        ..within(Scope::Everything)
    };

    // The body of the second one is `Two`, and the others have none.
    let first = mail.hear(Actor::Me, from(0)).await.unwrap();
    mail.reply(agent(API), replying("5", 2, "Longer"))
        .await
        .unwrap();
    let rest = mail.hear(Actor::Me, from(2)).await.unwrap();
    let alone = mail.hear(Actor::Me, from(4)).await.unwrap();

    assert_eq!((positions(&first), first.page.left), (vec![1, 2, 3, 4], 0));
    let damaged = first.page.messages[2].message.as_ref();
    assert_eq!(damaged, None);
    assert_eq!((positions(&rest), rest.page.left), (vec![3, 4], 1));
    assert_eq!(
        (positions(&alone), alone.page.left),
        (vec![5], 0),
        "one always comes"
    );
    let to: Vec<_> = first
        .page
        .messages
        .iter()
        .filter_map(|it| it.message.as_ref())
        .collect();
    assert!(matches!(to[2].holder, Holder::Workspace { .. }));
}
