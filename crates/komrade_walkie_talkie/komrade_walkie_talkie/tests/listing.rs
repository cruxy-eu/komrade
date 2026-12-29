//! What my own lists say more than those of a session: the last message, and the safehouses of a scope.

mod common;

use common::{
    API, MAIN, Mail, REVIEWER, agent, checking, message_id, note, replying, safehouse_id,
};
use komrade_walkie_talkie::{
    Actor, Body, LastMessage, ListError, Only, Says, Scope, SendMessage, Writer,
};

fn workspace() -> Scope {
    Scope::In("kp/0.19/main".parse().unwrap())
}

#[tokio::test]
async fn my_mail_says_how_the_last_message_begins_and_who_wrote_it() {
    let mut mail = Mail::new();
    let asked = SendMessage {
        body: Body::new(&"a".repeat(500)).unwrap(),
        ..note("1", "tom", "Which base?")
    };
    mail.send(agent(API), asked).await.unwrap();

    let last = mail.mine().await.unwrap().safehouses.remove(0);
    let Some(LastMessage::Read { summary, beginning }) = last.safehouse.last else {
        panic!("it can be read")
    };
    assert_eq!(summary.by, Writer::Session { id: API.into() });
    assert_eq!(beginning.characters(), 200);

    mail.reply(Actor::Me, replying("1", 1, "On main."))
        .await
        .unwrap();
    let last = mail.mine().await.unwrap().safehouses.remove(0);
    let Some(LastMessage::Read { summary, beginning }) = last.safehouse.last else {
        panic!("it can be read")
    };
    assert_eq!((summary.by, beginning.as_str()), (Writer::Me, "On main."));
}

#[tokio::test]
async fn a_session_is_told_nothing_of_the_last_message() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", MAIN, "One")).await.unwrap();
    mail.reply(agent(MAIN), replying("1", 1, "Secret"))
        .await
        .unwrap();

    for only in [&[][..], &[Only::Unread][..]] {
        let own = mail.list(agent(API), None, only).await.unwrap();
        assert_eq!(own.safehouses.len(), 1);
        assert_eq!(own.safehouses[0].safehouse.last, None, "{only:?}");
    }
    let mine = mail.list(Actor::Me, Some(API), &[]).await.unwrap();
    assert!(mine.safehouses[0].safehouse.last.is_some());
}

#[tokio::test]
async fn a_damaged_last_message_hides_no_safehouse_of_mine() {
    let mut mail = Mail::new();
    let one = mail.send(agent(API), note("1", "tom", "One"));
    one.await.unwrap();
    let more = SendMessage {
        within: Some(safehouse_id(1)),
        ..note("2", "tom", "More")
    };
    mail.send(agent(API), more).await.unwrap();
    mail.store.make_unreadable(message_id(2));

    let mine = mail.mine().await.unwrap();

    assert!(mine.unreadable.is_empty());
    let last = &mine.safehouses[0].safehouse;
    assert_eq!(last.last, Some(LastMessage::Unreadable));
    assert_eq!(last.subject.as_str(), "One");
}

/// The tab of a workspace follows the same scope, so each message that it hears of is in a safehouse that it lists.
#[tokio::test]
async fn a_workspace_has_the_safehouses_of_all_its_sessions_with_what_is_left_for_me() {
    let mut mail = Mail::new();
    let ask = SendMessage {
        says: Says::Question {
            asks: Box::default(),
        },
        ..note("1", "tom", "Which base?")
    };
    mail.send(agent(REVIEWER), ask).await.unwrap();
    mail.send(agent(API), note("1", MAIN, "Between agents"))
        .await
        .unwrap();
    mail.send(agent(API), note("2", "tom", "Of another workspace"))
        .await
        .unwrap();

    let listed = mail.list_within(Actor::Me, workspace(), &[]).await.unwrap();

    assert_eq!(listed.of.to_string(), "tom", "what is left is for me");
    let of_each = listed.safehouses.iter();
    let of_each = of_each.map(|it| {
        let id = it.safehouse.id.clone();
        (id, it.unread, it.open_question.clone())
    });
    assert_eq!(
        of_each.collect::<Vec<_>>(),
        [
            (safehouse_id(2), 0, None),
            (safehouse_id(1), 1, Some(message_id(1)))
        ]
    );
    let waiting = mail.list_within(Actor::Me, workspace(), &[Only::Waiting]);
    let waiting = waiting.await.unwrap().safehouses;
    assert_eq!(waiting.len(), 1);
    mail.check(Actor::Me, checking("a")).await.unwrap();
    let unread = mail.list_within(Actor::Me, workspace(), &[Only::Unread]);
    assert_eq!(unread.await.unwrap().safehouses, []);
}

#[tokio::test]
async fn a_workspace_without_mail_has_an_empty_list_and_no_session_lists_a_scope() {
    let mut mail = Mail::new();

    let nothing = mail.list_within(Actor::Me, workspace(), &[]).await;
    let refused = mail.list_within(agent(MAIN), workspace(), &[]).await;

    assert_eq!(nothing.unwrap().safehouses, []);
    assert_eq!(refused, Err(ListError::ScopeNotYours));
}
