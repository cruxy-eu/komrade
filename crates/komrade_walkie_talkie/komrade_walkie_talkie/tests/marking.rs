//! What I mark as read, as HQ does with what it showed me.

mod common;

use common::{API, MAIN, Mail, agent, message_id, note, replying, safehouse_id};
use komrade_walkie_talkie::{
    Actor, Holder, MailStoreError, MarkError, MarkRead, Says, SendError, SendMessage, Sought, Then,
    WalkieTalkieEvent,
};

fn up_to(safehouse: u64, position: u64) -> MarkRead {
    MarkRead::Safehouse {
        safehouse: safehouse_id(safehouse),
        up_to: position,
    }
}

/// The numbers of what is unread in my mailbox.
async fn unread(mail: &mut Mail) -> Vec<u64> {
    let look = komrade_walkie_talkie::CheckMail {
        then: Then::LeaveUnread,
        sought: Sought::Unread,
        ..common::checking("look")
    };
    common::numbers(&mail.check(Actor::Me, look).await.unwrap())
}

#[tokio::test]
async fn what_i_was_shown_of_a_safehouse_is_read_and_nothing_else() {
    let mut mail = Mail::new();
    let within = |request| SendMessage {
        within: Some(safehouse_id(1)),
        ..note(request, "tom", "More")
    };
    mail.send(agent(API), note("1", "tom", "One"))
        .await
        .unwrap();
    mail.send(agent(API), note("2", "tom", "Another safehouse"))
        .await
        .unwrap();
    mail.send(agent(API), within("3")).await.unwrap();
    mail.send(agent(API), within("4")).await.unwrap();
    mail.events.clear();
    mail.mine_changed = 0;

    mail.mark(Actor::Me, up_to(1, 3)).await.unwrap();

    assert_eq!(unread(&mut mail).await, [2, 4]);
    let read = mail.events.iter().map(|event| match event {
        WalkieTalkieEvent::MessageHandedOver {
            message,
            to,
            session: None,
            ..
        } if to.to_string() == "tom" => message.clone(),
        other => panic!("another event: {other:?}"),
    });
    assert_eq!(read.collect::<Vec<_>>(), [message_id(1), message_id(3)]);
    assert_eq!(mail.mine_changed, 1);
}

#[tokio::test]
async fn one_message_is_marked_and_nothing_else_in_its_safehouse() {
    let mut mail = Mail::new();
    let within = SendMessage {
        within: Some(safehouse_id(1)),
        ..note("2", "tom", "More")
    };
    mail.send(agent(API), note("1", "tom", "One"))
        .await
        .unwrap();
    mail.send(agent(API), within).await.unwrap();
    let these = MarkRead::Messages {
        messages: vec![message_id(2), message_id(99)],
    };

    mail.mark(Actor::Me, these).await.unwrap();

    assert_eq!(unread(&mut mail).await, [1]);
}

#[tokio::test]
async fn marking_twice_is_the_same_as_once() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "tom", "One"))
        .await
        .unwrap();
    mail.mark(Actor::Me, up_to(1, 1)).await.unwrap();
    mail.events.clear();
    mail.mine_changed = 0;

    mail.mark(Actor::Me, up_to(1, 1)).await.unwrap();

    assert_eq!((mail.events.len(), mail.mine_changed), (0, 0));
}

#[tokio::test]
async fn a_question_that_i_read_waits_for_my_answer_and_an_escalation_does_not() {
    let mut mail = Mail::new();
    for (request, says) in [
        (
            "1",
            Says::Question {
                asks: Box::default(),
            },
        ),
        ("2", Says::Escalation),
    ] {
        let message = SendMessage {
            says,
            ..note(request, "tom", "Which base?")
        };
        mail.send(agent(API), message).await.unwrap();
    }

    mail.mark(Actor::Me, up_to(1, 1)).await.unwrap();
    mail.mark(Actor::Me, up_to(2, 2)).await.unwrap();

    let mine = mail.mine().await.unwrap();
    let waits: Vec<_> = mine.waits.iter().map(|it| it.message.id.clone()).collect();
    assert_eq!((mine.unread, waits), (0, vec![message_id(1)]));
    mail.reply(Actor::Me, replying("a", 1, "Main."))
        .await
        .unwrap();
    assert_eq!(mail.mine().await.unwrap().waits, []);
}

#[tokio::test]
async fn a_damaged_message_that_i_was_shown_is_read_too() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "tom", "One"))
        .await
        .unwrap();
    mail.store.make_unreadable(message_id(1));

    mail.mark(Actor::Me, up_to(1, 1)).await.unwrap();

    assert_eq!(mail.mine().await.unwrap().unread, 0);
}

#[tokio::test]
async fn a_damaged_question_that_i_was_shown_is_read_and_still_waits() {
    let mut mail = Mail::new();
    let question = SendMessage {
        says: Says::Question {
            asks: Box::default(),
        },
        ..note("1", "tom", "Which base?")
    };
    mail.send(agent(API), question).await.unwrap();
    mail.store.make_unreadable(message_id(1));

    mail.mark(Actor::Me, up_to(1, 1)).await.unwrap();

    let mine = mail.mine().await.unwrap();
    assert_eq!((mine.unread, mine.waits), (0, vec![]));
    assert!(mine.unreadable.contains(&safehouse_id(1)), "it is named");
}

#[tokio::test]
async fn a_position_after_the_last_message_marks_that_safehouse_alone_and_none_that_comes() {
    let mut mail = Mail::new();
    for (request, subject) in [("1", "One"), ("2", "Another safehouse")] {
        mail.send(agent(API), note(request, "tom", subject))
            .await
            .unwrap();
    }

    mail.mark(Actor::Me, up_to(1, u64::MAX)).await.unwrap();
    let more = SendMessage {
        within: Some(safehouse_id(1)),
        ..note("3", "tom", "More")
    };
    mail.send(agent(API), more).await.unwrap();

    assert_eq!(unread(&mut mail).await, [2, 3]);
}

/// The store keeps it and says that it failed, and the next try finds nothing to change.
#[tokio::test]
async fn my_mail_is_another_one_also_when_a_save_only_seemed_to_fail() {
    let mut mail = Mail::new();
    let question = SendMessage {
        says: Says::Question {
            asks: Box::default(),
        },
        ..note("1", "tom", "Which base?")
    };
    mail.send(agent(API), question).await.unwrap();
    mail.send(agent(API), note("2", "tom", "Two"))
        .await
        .unwrap();
    mail.says_of_a_save = |_| {
        Err(MailStoreError::Unavailable {
            reason: "the disk is slow".to_owned(),
        })
    };
    let mut changed = mail.mine_changed;
    let mut has_changed = |mail: &Mail| {
        let before = std::mem::replace(&mut changed, mail.mine_changed);
        mail.mine_changed == before + 1
    };

    let marked = mail.mark(Actor::Me, up_to(1, 1)).await;
    assert!(
        matches!(marked, Err(MarkError::NotMarked { .. })),
        "{marked:?}"
    );
    assert!(has_changed(&mail), "marked");
    let again = mail.mark(Actor::Me, up_to(1, 1)).await;
    assert_eq!(again, Ok(()), "it was kept");

    let checked = mail.check(Actor::Me, common::checking("a")).await.unwrap();
    assert!(checked.not_marked.is_some());
    assert!(has_changed(&mail), "checked");

    let answered = mail.reply(Actor::Me, replying("a", 1, "Main.")).await;
    assert!(
        matches!(answered, Err(SendError::NotKept { .. })),
        "{answered:?}"
    );
    assert!(has_changed(&mail), "answered");
    assert_eq!(mail.mine().await.unwrap().waits, []);
}

#[tokio::test]
async fn mail_to_a_workspace_stays_unread_for_its_main_session() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "kp/0.19/main", "One"))
        .await
        .unwrap();

    mail.mark(Actor::Me, up_to(1, 1)).await.unwrap();

    let checked = mail.check(agent(MAIN), common::checking("a")).await;
    assert_eq!(common::numbers(&checked.unwrap()), [1]);
}

#[tokio::test]
async fn no_session_marks() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "tom", "One"))
        .await
        .unwrap();

    let refused = mail.mark(agent(API), up_to(1, 1)).await;

    assert_eq!(refused, Err(MarkError::NotYours));
    assert_eq!(unread(&mut mail).await, [1]);
}

#[tokio::test]
async fn what_could_not_be_kept_is_said_and_can_be_marked_again() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", "tom", "One"))
        .await
        .unwrap();
    mail.events.clear();
    mail.store.fail_saves();

    let failed = mail.mark(Actor::Me, up_to(1, 1)).await;

    assert!(
        matches!(failed, Err(MarkError::NotMarked { .. })),
        "{failed:?}"
    );
    assert_eq!(mail.events, [], "nobody hears that it was read");
    mail.store.keep_saves();
    mail.mark(Actor::Me, up_to(1, 1)).await.unwrap();
    assert_eq!(mail.mine().await.unwrap().unread, 0);
}

#[tokio::test]
async fn a_damaged_mailbox_is_told_from_a_disk_that_is_away() {
    let mut mail = Mail::new();
    mail.unreadable = |_| true;
    let away = mail.mark(Actor::Me, up_to(1, 1)).await;
    mail.unreadable = |_| false;
    mail.store.make_mailbox_unreadable(Holder::Me);
    let damaged = mail.mark(Actor::Me, up_to(1, 1)).await;

    assert!(matches!(away, Err(MarkError::NotMarked { .. })), "{away:?}");
    assert!(
        matches!(damaged, Err(MarkError::NotRead { .. })),
        "{damaged:?}"
    );
}
