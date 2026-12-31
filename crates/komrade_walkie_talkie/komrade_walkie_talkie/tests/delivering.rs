//! What an agent is handed as it works, how often, and when that counts as read.

mod common;

use chrono::TimeDelta;
use common::{API, MAIN, Mail, REVIEWER, agent, at, checking, handed, message_id, note, numbers};
use komrade_walkie_talkie::{
    Actor, Arrived, Body, CheckError, Delivery, DeliveryError, DeliveryLimits, HandedMail, Holder,
    Input, KnownDelivery, MailConfig, MailStoreError, Moment, Request, Rest, SendError,
    SendMessage, Sought, Speaks, TakeDelivery, Takes, Turn, Unread, UnreadMessage,
    WalkieTalkieEvent,
};

const WORKSPACE: &str = "kp/0.19/main";

fn given(delivery: &HandedMail) -> Vec<u64> {
    let messages = delivery.messages.iter();
    messages.map(|it| it.message.id.number().get()).collect()
}

async fn sent(mail: &mut Mail, request: &str) {
    mail.send(agent(API), note(request, MAIN, "Something"))
        .await
        .unwrap();
}

async fn take(mail: &mut Mail, moment: Moment, prompt: &str, order: u64) -> HandedMail {
    let take = at(moment, prompt, order);
    handed(mail.take(agent(MAIN), take).await.unwrap())
}

/// What keeps the turn from ending. `None` when it ends.
async fn held(mail: &mut Mail, prompt: &str, order: u64) -> Option<Unread> {
    let take = at(Moment::TurnEnd, prompt, order);
    match mail.take(agent(MAIN), take).await.unwrap() {
        Delivery::Unread(unread) => Some(unread),
        Delivery::Mail(mail) => {
            assert_eq!(given(&mail), [], "no message is handed over there");
            None
        }
    }
}

/// How many messages keep the turn from ending.
async fn held_for(mail: &mut Mail, prompt: &str, order: u64) -> usize {
    held(mail, prompt, order)
        .await
        .map_or(0, |it| it.messages.len())
}

/// Takes, and says that it was printed.
async fn take_and_print(mail: &mut Mail, moment: Moment, prompt: &str, order: u64) -> HandedMail {
    let delivery = take(mail, moment, prompt, order).await;
    mail.printed(agent(MAIN), order, order + 1).await;
    delivery
}

fn handed_over(mail: &Mail) -> Vec<u64> {
    let ids = mail.events.iter().filter_map(|event| match event {
        WalkieTalkieEvent::MessageHandedOver {
            message, session, ..
        } if session.as_ref() == Some(&MAIN.into()) => Some(message.number().get()),
        _ => None,
    });
    ids.collect()
}

fn what_is_known(mail: &mut Mail) -> KnownDelivery {
    mail.takes_delivery(&agent(MAIN))
}

/// Whether the agent at `MAIN` is told that nothing is there, and nothing is read for that.
fn is_known_to_have_none(mail: &mut Mail) -> bool {
    match what_is_known(mail) {
        KnownDelivery::Known(delivery) => {
            assert_eq!(delivery, Ok(Delivery::nothing(MAIN.parse().unwrap())));
            true
        }
        KnownDelivery::NotKnown { .. } => false,
    }
}

fn long(request: &str, characters: usize) -> SendMessage {
    SendMessage {
        body: Body::new(&"a".repeat(characters)).unwrap(),
        ..note(request, MAIN, "Long")
    }
}

#[tokio::test]
async fn a_message_counts_as_read_once_the_agent_went_on_with_it() {
    for goes_on in [Moment::ToolBoundary, Moment::TurnEnd] {
        let mut mail = Mail::new();
        sent(&mut mail, "1").await;

        let first = take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
        let before = handed_over(&mail);
        let next = take(&mut mail, goes_on, "p", 20).await;

        assert_eq!(given(&first), [1]);
        assert_eq!(before, [], "printed is not read");
        assert_eq!(given(&next), []);
        assert_eq!(handed_over(&mail), [1]);
        let checked = mail.check(agent(MAIN), checking("a")).await.unwrap();
        assert_eq!(numbers(&checked), [], "{goes_on:?}");
    }
}

#[tokio::test]
async fn the_end_of_a_turn_says_that_mail_waits_and_leaves_it_unread() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    mail.send(agent(REVIEWER), note("2", MAIN, "Two"))
        .await
        .unwrap();
    sent(&mut mail, "3").await;

    let held = held(&mut mail, "p", 10).await;

    let unread = |id, from: &str| UnreadMessage {
        id: message_id(id),
        from: from.parse().unwrap(),
    };
    let unread = Unread {
        address: MAIN.parse().unwrap(),
        messages: vec![unread(1, API), unread(2, REVIEWER), unread(3, API)],
    };
    assert_eq!(held, Some(unread));
    let checked = mail.check(agent(MAIN), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [1, 2, 3]);
}

#[tokio::test]
async fn a_turn_is_held_once() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    let first = held_for(&mut mail, "p", 10).await;
    sent(&mut mail, "2").await;

    let again = held_for(&mut mail, "p", 20).await;
    let next_turn = held_for(&mut mail, "q", 30).await;

    assert_eq!((first, again, next_turn), (1, 0, 2));
}

#[tokio::test]
async fn an_agent_that_leaves_its_mail_alone_is_held_for_a_message_twice_and_then_no_more() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    let mut held = Vec::new();
    for (turn, order) in [("p", 10), ("q", 20), ("r", 30)] {
        held.push(held_for(&mut mail, turn, order).await);
    }
    sent(&mut mail, "2").await;

    let for_the_new_one = held_for(&mut mail, "s", 40).await;
    let at_a_tool = take(&mut mail, Moment::ToolBoundary, "s", 50).await;

    assert_eq!(held, [1, 1, 0]);
    assert_eq!(for_the_new_one, 2);
    assert_eq!(given(&at_a_tool), [1, 2], "it still comes whole there");
}

#[tokio::test]
async fn no_turn_is_held_for_what_the_agent_was_just_given() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;

    let end = held_for(&mut mail, "p", 20).await;

    assert_eq!(end, 0);
    assert_eq!(handed_over(&mail), [1]);
}

#[tokio::test]
async fn a_turn_is_held_for_what_a_hook_gave_up_on_right_before() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;

    take(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let end = held_for(&mut mail, "p", 20).await;

    assert_eq!(end, 1, "nobody said that it was printed");
    assert_eq!(handed_over(&mail), []);
}

#[tokio::test]
async fn a_turn_is_held_for_a_message_that_cannot_be_read_and_the_check_says_so() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    mail.store.make_unreadable(message_id(1));

    let end = held_for(&mut mail, "p", 10).await;
    let checked = mail.check(agent(MAIN), checking("a")).await.unwrap();

    assert_eq!(end, 1);
    assert_eq!(checked.unreadable, [message_id(1)]);
}

#[tokio::test]
async fn an_agent_that_takes_nothing_as_its_turn_ends_only_says_that_it_went_on() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
    sent(&mut mail, "2").await;

    let ends = TakeDelivery {
        takes: Takes::Nothing,
        ..at(Moment::TurnEnd, "p", 20)
    };
    let end = handed(mail.take(agent(MAIN), ends).await.unwrap());
    let next = take(&mut mail, Moment::Prompt, "q", 30).await;

    assert_eq!((given(&end), end.rest), (vec![], Rest::Nothing));
    assert_eq!(handed_over(&mail), [1]);
    assert_eq!(given(&next), [2]);
}

#[tokio::test]
async fn what_i_stopped_after_its_turn_was_held_comes_with_my_next_prompt() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;

    let end = held_for(&mut mail, "p", 10).await;
    let next = take(&mut mail, Moment::Prompt, "q", 20).await;

    assert_eq!((end, given(&next)), (1, vec![1]));
    assert_eq!(handed_over(&mail), []);
}

#[tokio::test]
async fn what_i_stopped_the_agent_from_reading_comes_with_my_next_prompt() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;

    take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
    mail.wait(1);
    let next = take_and_print(&mut mail, Moment::Prompt, "q", 20).await;
    let again = take(&mut mail, Moment::Prompt, "q", 30).await;

    assert_eq!(given(&next), [1]);
    assert_eq!(given(&again), [], "a prompt says nothing of what was read");
    assert_eq!(handed_over(&mail), []);
}

#[tokio::test]
async fn a_message_comes_whole_until_two_hooks_said_that_they_printed_it() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;

    for order in [10, 20, 30] {
        let gave_up = take(&mut mail, Moment::ToolBoundary, "p", order).await;
        assert_eq!(
            given(&gave_up),
            [1],
            "the hook at {order} may not have had it"
        );
        mail.wait(3);
    }
    // I stop each turn before the agent goes on.
    for (turn, order) in [("q", 40), ("r", 50)] {
        let printed = take_and_print(&mut mail, Moment::Prompt, turn, order).await;
        assert_eq!(given(&printed), [1], "{turn}");
        mail.wait(1);
    }
    let third = take(&mut mail, Moment::Prompt, "s", 60).await;
    let fourth = take(&mut mail, Moment::ToolBoundary, "s", 70).await;
    let next_turn = take(&mut mail, Moment::Prompt, "t", 80).await;

    assert_eq!(given(&third), [], "twice in one conversation at most");
    assert_eq!(third.given_before, [message_id(1)]);
    assert_eq!(fourth.given_before, [], "it is named once in a turn");
    assert_eq!(next_turn.given_before, [message_id(1)]);
    assert_eq!(handed_over(&mail), []);
}

#[tokio::test]
async fn a_hook_that_did_not_say_that_it_printed_confirms_nothing() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;

    let first = take(&mut mail, Moment::ToolBoundary, "p", 10).await;
    mail.wait(1);
    let second = take(&mut mail, Moment::ToolBoundary, "p", 20).await;
    mail.wait(1);
    let third = take(&mut mail, Moment::ToolBoundary, "p", 30).await;

    assert_eq!((given(&first), given(&second)), (vec![1], vec![1]));
    assert_eq!(given(&third), [1]);
    assert_eq!(handed_over(&mail), []);
}

#[tokio::test]
async fn printed_after_the_next_hook_began_confirms_nothing_by_that_hook() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;

    take(&mut mail, Moment::ToolBoundary, "p", 10).await;
    mail.printed(agent(MAIN), 10, 25).await;
    let next = take(&mut mail, Moment::ToolBoundary, "p", 20).await;

    assert_eq!(given(&next), []);
    assert_eq!(handed_over(&mail), []);
}

#[tokio::test]
async fn another_conversation_reads_what_the_one_before_was_given() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    let in_another = |moment, order| TakeDelivery {
        turn: Turn {
            conversation: "conversation-2".to_owned(),
            prompt: "p".to_owned(),
        },
        ..at(moment, "p", order)
    };

    take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let after_clear = in_another(Moment::ToolBoundary, 20);
    let after_clear = handed(mail.take(agent(MAIN), after_clear).await.unwrap());

    assert_eq!(given(&after_clear), [1]);
    assert_eq!(handed_over(&mail), []);
}

#[tokio::test]
async fn a_hook_that_was_overtaken_gets_nothing() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    take_and_print(&mut mail, Moment::Prompt, "q", 20).await;
    sent(&mut mail, "2").await;

    let late = take(&mut mail, Moment::ToolBoundary, "p", 15).await;
    let next = take(&mut mail, Moment::ToolBoundary, "q", 30).await;

    assert_eq!(given(&late), []);
    assert_eq!(given(&next), [2]);
    assert_eq!(handed_over(&mail), [1]);
}

#[tokio::test]
async fn only_the_agent_of_the_session_is_handed_its_mail() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    let boundary = || at(Moment::ToolBoundary, "p", 10);

    mail.speaks = Speaks::ForAnother;
    let another = mail.take(agent(MAIN), boundary()).await;
    let reason = "its record is torn".to_owned();
    mail.speaks = Speaks::NotKnown {
        reason: reason.clone(),
    };
    let not_known = mail.take(agent(MAIN), boundary()).await;
    let me = mail.take(Actor::Me, boundary()).await;
    mail.speaks = Speaks::ForTheAgent;
    let agents = handed(mail.take(agent(MAIN), boundary()).await.unwrap());

    assert_eq!(another, Err(DeliveryError::NotItsAgent));
    assert_eq!(not_known, Err(DeliveryError::AgentNotKnown { reason }));
    assert_eq!(me, Err(DeliveryError::NotASession));
    assert_eq!(given(&agents), [1]);
}

#[tokio::test]
async fn what_the_agent_read_never_comes_again_when_that_cannot_be_kept() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;

    mail.store.fail_saves();
    let next = take(&mut mail, Moment::ToolBoundary, "p", 20).await;
    mail.wait(1);
    let next_turn = take(&mut mail, Moment::Prompt, "q", 30).await;
    let before = handed_over(&mail);
    mail.store.keep_saves();
    let kept = take(&mut mail, Moment::ToolBoundary, "q", 40).await;

    assert_eq!((given(&next), given(&next_turn)), (vec![], vec![]));
    assert_eq!(before, []);
    assert_eq!(given(&kept), []);
    assert_eq!(handed_over(&mail), [1], "it is tried again");
}

#[tokio::test]
async fn a_batch_and_a_prompt_at_the_same_time_are_not_both_given_one_message() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;

    let batch = take(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let prompt = take(&mut mail, Moment::Prompt, "q", 11).await;
    mail.now += TimeDelta::seconds(3);
    let later = take(&mut mail, Moment::ToolBoundary, "q", 20).await;

    assert_eq!((given(&batch), given(&prompt)), (vec![1], vec![]));
    assert_eq!(given(&later), [1], "nobody said that it was printed");
}

#[tokio::test]
async fn one_turn_is_given_so_much_and_is_told_once_that_more_waits() {
    let mut mail = Mail::with(MailConfig {
        delivery: DeliveryLimits {
            messages_in_a_turn: 2,
            ..DeliveryLimits::default()
        },
        ..MailConfig::default()
    });
    for request in ["1", "2", "3", "4"] {
        sent(&mut mail, request).await;
    }

    let first = take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let second = take_and_print(&mut mail, Moment::ToolBoundary, "p", 20).await;
    let next_turn = take(&mut mail, Moment::Prompt, "q", 30).await;

    assert_eq!(given(&first), [1, 2]);
    assert_eq!(first.rest, Rest::WaitsForACheck { messages: 2 });
    assert_eq!((given(&second), second.rest), (vec![], Rest::Nothing));
    assert_eq!(given(&next_turn), [3, 4]);
}

#[tokio::test]
async fn a_long_message_is_cut_to_what_the_agent_takes_and_the_next_one_comes_after_it() {
    let mut mail = Mail::with(MailConfig {
        body_characters: 20_000,
        ..MailConfig::default()
    });
    for request in ["1", "2"] {
        mail.send(agent(API), long(request, 12_000)).await.unwrap();
    }

    let first = take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let second = take(&mut mail, Moment::ToolBoundary, "p", 20).await;

    assert_eq!((given(&first), given(&second)), (vec![1], vec![2]));
    let cut = &first.messages[0];
    let body = cut.message.body.characters();
    assert_eq!(cut.cut_of, Some(12_000));
    assert!((8_000..9_000).contains(&body), "{body}");
    assert_eq!(first.rest, Rest::ComesNext { messages: 1 });
}

#[tokio::test]
async fn a_message_that_cannot_be_read_is_named_once_and_keeps_none_from_coming() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    sent(&mut mail, "2").await;
    mail.store.make_unreadable(message_id(1));

    let first = take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let second = take(&mut mail, Moment::ToolBoundary, "p", 20).await;

    assert_eq!(first.unreadable, [message_id(1)]);
    assert_eq!(given(&first), [2]);
    assert_eq!(second.unreadable, []);
    assert_eq!(handed_over(&mail), [2], "it stays unread");
}

#[tokio::test]
async fn whoever_waits_for_mail_waits_for_more_than_the_agent_was_just_given() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;

    take(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let not_printed = mail.look_for(agent(MAIN), Sought::Unread).await;
    mail.printed(agent(MAIN), 10, 11).await;
    let printed = mail.look_for(agent(MAIN), Sought::Unread).await;
    sent(&mut mail, "2").await;
    let more = mail.look_for(agent(MAIN), Sought::Unread).await;
    let checked = mail.check(agent(MAIN), checking("a")).await.unwrap();

    assert_eq!(not_printed, Ok(Arrived::Yes));
    assert_eq!(printed, Ok(Arrived::NotYet));
    assert_eq!(more, Ok(Arrived::Yes));
    assert_eq!(numbers(&checked), [1, 2], "a check prints both");
}

#[tokio::test]
async fn what_the_agent_checked_itself_does_not_come_again() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
    mail.check(agent(MAIN), checking("a")).await.unwrap();
    mail.wait(1);

    let next = take(&mut mail, Moment::Prompt, "q", 20).await;

    assert_eq!((given(&next), next.given_before), (vec![], vec![]));
    assert_eq!(handed_over(&mail), [1], "and is handed over once");
}

#[tokio::test]
async fn the_mail_of_a_workspace_comes_to_its_main_session_alone() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", WORKSPACE, "One"))
        .await
        .unwrap();

    let reviewer = at(Moment::ToolBoundary, "p", 10);
    let reviewer = handed(mail.take(agent(REVIEWER), reviewer).await.unwrap());
    let main = take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
    take(&mut mail, Moment::TurnEnd, "p", 20).await;

    assert_eq!((given(&reviewer), given(&main)), (vec![], vec![1]));
    assert_eq!(handed_over(&mail), [1]);
}

/// The agent at `MAIN` has mail to its workspace in front of it when the session at `REVIEWER` becomes the main one.
async fn another_main_session_while_one_reads() -> Mail {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", WORKSPACE, "One"))
        .await
        .unwrap();
    let first = take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
    assert_eq!(given(&first), [1]);
    let mains = &mut mail.addresses.as_mut().unwrap().mains;
    mains.insert(WORKSPACE.parse().unwrap(), REVIEWER.into());
    mail.walkie_talkie.handle(Input::AddressesChanged, mail.now);
    mail
}

/// What the agent at `REVIEWER` is handed.
async fn other_takes(mail: &mut Mail, order: u64) -> Vec<u64> {
    let take = at(Moment::ToolBoundary, "p", order);
    given(&handed(mail.take(agent(REVIEWER), take).await.unwrap()))
}

#[tokio::test]
async fn what_an_agent_went_on_with_does_not_come_to_the_next_main_session() {
    for goes_on in [Moment::ToolBoundary, Moment::TurnEnd] {
        let mut mail = another_main_session_while_one_reads().await;
        mail.send(agent(API), note("2", WORKSPACE, "Two"))
            .await
            .unwrap();

        let next = take(&mut mail, goes_on, "p", 20).await;

        assert_eq!(given(&next), [], "the rest is not its any more");
        assert_eq!(handed_over(&mail), [1]);
        assert_eq!(other_takes(&mut mail, 10).await, [2], "{goes_on:?}");
        assert!(is_known_to_have_none(&mut mail));
    }
}

#[tokio::test]
async fn an_agent_that_is_the_main_one_elsewhere_by_then_is_handed_the_mail_of_there_alone() {
    let elsewhere = "kp/0.20/docs";
    let mut mail = another_main_session_while_one_reads().await;
    let mains = &mut mail.addresses.as_mut().unwrap().mains;
    mains.insert(elsewhere.parse().unwrap(), MAIN.into());
    let changed = Input::AddressesChanged;
    mail.walkie_talkie.handle(changed, mail.now);
    for (request, to) in [("2", WORKSPACE), ("3", elsewhere)] {
        mail.send(agent(API), note(request, to, "More"))
            .await
            .unwrap();
    }

    let next = take_and_print(&mut mail, Moment::ToolBoundary, "p", 20).await;

    assert_eq!(given(&next), [3]);
    assert_eq!(handed_over(&mail), [1]);
    assert_eq!(other_takes(&mut mail, 10).await, [2]);
    assert!(!is_known_to_have_none(&mut mail));
}

#[tokio::test]
async fn what_i_stopped_an_agent_from_reading_comes_to_the_next_main_session() {
    let mut mail = another_main_session_while_one_reads().await;
    mail.wait(1);

    let stopped = take(&mut mail, Moment::Prompt, "q", 20).await;

    assert_eq!(given(&stopped), []);
    assert_eq!(other_takes(&mut mail, 10).await, [1]);
}

#[tokio::test]
async fn a_damaged_mailbox_that_an_agent_reads_no_more_is_not_said_and_forgets_nothing() {
    let mut mail = another_main_session_while_one_reads().await;
    let workspace = mail.filed[0].1.ends[1].clone();
    mail.store.make_mailbox_unreadable(workspace);

    let damaged = take(&mut mail, Moment::ToolBoundary, "p", 20).await;

    assert_eq!(damaged.workspace_not_known, None);
    assert_eq!(handed_over(&mail), []);
    assert!(!is_known_to_have_none(&mut mail));
}

#[tokio::test]
async fn a_damaged_mailbox_of_the_workspace_is_said_once_in_a_turn() {
    let mut mail = Mail::new();
    mail.send(agent(API), note("1", WORKSPACE, "One"))
        .await
        .unwrap();
    sent(&mut mail, "2").await;
    let workspace = mail.filed[0].1.ends[1].clone();
    assert!(matches!(workspace, Holder::Workspace { .. }));
    mail.store.make_mailbox_unreadable(workspace);

    let first = take_and_print(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let second = take(&mut mail, Moment::ToolBoundary, "p", 20).await;

    assert_eq!(given(&first), [2]);
    assert!(first.workspace_not_known.is_some());
    assert_eq!(second.workspace_not_known, None);
    assert!(!is_known_to_have_none(&mut mail));
}

#[tokio::test]
async fn an_agent_with_no_mail_is_known_to_have_none_until_some_arrives() {
    let mut mail = Mail::new();
    assert!(!is_known_to_have_none(&mut mail));

    take(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let without_mail = is_known_to_have_none(&mut mail);
    mail.send(agent(API), note("1", REVIEWER, "For somebody else"))
        .await
        .unwrap();
    let for_another = is_known_to_have_none(&mut mail);
    mail.send(agent(API), note("2", WORKSPACE, "For its workspace"))
        .await
        .unwrap();
    let with_mail = is_known_to_have_none(&mut mail);
    take_and_print(&mut mail, Moment::ToolBoundary, "p", 20).await;
    let unconfirmed = is_known_to_have_none(&mut mail);
    take(&mut mail, Moment::ToolBoundary, "p", 30).await;

    assert!(without_mail);
    assert!(for_another);
    assert!(!with_mail);
    assert!(!unconfirmed);
    assert!(is_known_to_have_none(&mut mail));
}

#[tokio::test]
async fn an_agent_that_lost_its_address_is_refused_and_not_told_that_it_has_no_mail() {
    let mut mail = Mail::new();
    take(&mut mail, Moment::ToolBoundary, "p", 10).await;
    assert!(is_known_to_have_none(&mut mail));

    let without_address = Actor::Session {
        id: MAIN.into(),
        address: None,
    };
    let known = mail.takes_delivery(&without_address);
    let take = at(Moment::ToolBoundary, "p", 20);
    let refused = mail.take(without_address, take).await;

    match known {
        KnownDelivery::NotKnown { .. } => {}
        KnownDelivery::Known(delivery) => panic!("{delivery:?}"),
    }
    let error = CheckError::NoAddress;
    assert_eq!(refused, Err(DeliveryError::Mail { error }));
}

#[tokio::test]
async fn a_message_that_was_kept_although_its_save_failed_is_handed_over() {
    let mut mail = Mail::new();
    take(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let message = || note("1", MAIN, "Something");

    mail.says_of_a_save = |_| {
        Err(MailStoreError::Unavailable {
            reason: "it did not say in time".to_owned(),
        })
    };
    let failed = mail.send(agent(API), message()).await;
    mail.says_of_a_save = |saved| saved;
    let again = mail.send(agent(API), message()).await;
    let known = is_known_to_have_none(&mut mail);
    let next = take(&mut mail, Moment::ToolBoundary, "p", 20).await;

    assert!(matches!(failed, Err(SendError::NotKept { .. })));
    assert_eq!(again.unwrap().id, message_id(1), "it was kept");
    assert!(!known);
    assert_eq!(given(&next), [1]);
}

#[tokio::test]
async fn nothing_is_remembered_of_a_session_that_ended() {
    let mut mail = Mail::new();
    sent(&mut mail, "1").await;
    for (turn, order) in [("p", 10), ("q", 20)] {
        take_and_print(&mut mail, Moment::Prompt, turn, order).await;
        mail.wait(1);
    }
    let as_often_as_one_is = take(&mut mail, Moment::Prompt, "r", 30).await;

    let ended = Input::SessionEnded {
        session: MAIN.into(),
    };
    mail.walkie_talkie.handle(ended, mail.now);
    let as_new = take(&mut mail, Moment::ToolBoundary, "p", 5).await;

    assert_eq!(given(&as_often_as_one_is), []);
    assert_eq!(given(&as_new), [1], "neither how often, nor how late");
}

#[tokio::test]
async fn when_a_session_ends_another_one_may_read_the_mail_of_its_workspace() {
    let mut mail = Mail::new();
    take(&mut mail, Moment::ToolBoundary, "p", 10).await;
    let before = is_known_to_have_none(&mut mail);

    let ended = Input::SessionEnded {
        session: REVIEWER.into(),
    };
    mail.walkie_talkie.handle(ended, mail.now);

    assert!(before);
    assert!(!is_known_to_have_none(&mut mail));
}

#[tokio::test]
async fn that_there_is_no_mail_is_known_only_for_the_addresses_of_now() {
    let mut mail = Mail::new();
    take(&mut mail, Moment::ToolBoundary, "p", 10).await;

    let now = mail.now;
    let changed = Input::AddressesChanged;
    mail.walkie_talkie.handle(changed, now);
    let KnownDelivery::NotKnown { addresses } = what_is_known(&mut mail) else {
        panic!("it may read the mail of another workspace by now");
    };
    let changed = Input::AddressesChanged;
    mail.walkie_talkie.handle(changed, now);
    let request = Request::Take {
        take: at(Moment::ToolBoundary, "p", 20),
        speaks: Speaks::ForTheAgent,
        addresses,
    };
    let (_, outputs) = mail.asked(agent(MAIN), request);
    mail.carry_out(outputs).await;

    assert!(
        !is_known_to_have_none(&mut mail),
        "it looked with addresses of before"
    );
}

#[tokio::test]
async fn i_am_refused_as_no_session_before_the_addresses_are_asked_for() {
    let mut mail = Mail::new();
    let known = mail.takes_delivery(&Actor::Me);
    let refused = DeliveryError::NotASession;
    assert_eq!(known, KnownDelivery::Known(Err(refused)));
}
