//! For what an agent that does nothing begins a turn.

mod common;

use common::{API, MAIN, Mail, agent, at, checking, note, process, replying};
use komrade_walkie_talkie::{
    Actor, AgentProcess, Kind, KnownWake, Moment, SendMessage, WaitToWake, Wake, Wakes,
};

const WORKSPACE: &str = "kp/0.19/main";

fn waits(since: u64) -> WaitToWake {
    WaitToWake {
        agent: process(),
        conversation: "conversation-1".to_owned(),
        since,
    }
}

/// What the one that began at `since` for the agent at `MAIN` is answered.
async fn wake(mail: &mut Mail, since: u64) -> Wake {
    let wake = mail.wait_to_wake(agent(MAIN), waits(since)).await;
    wake.unwrap()
}

fn now() -> Wake {
    Wake::Now {
        address: MAIN.parse().unwrap(),
    }
}

fn escalation(request: &str, to: &str) -> SendMessage {
    SendMessage {
        kind: Kind::Escalation,
        ..note(request, to, "It stands still")
    }
}

/// The agent at `MAIN` asks the one at `API`, which replies.
async fn asked_and_replied(mail: &mut Mail) {
    let asked = mail.send(agent(MAIN), note("1", API, "Which base?")).await;
    asked.unwrap();
    let replied = mail.reply(agent(API), replying("2", 1, "Release")).await;
    replied.unwrap();
}

#[tokio::test]
async fn a_reply_to_what_the_agent_sent_wakes_it_and_a_note_waits() {
    let mut mail = Mail::new();
    let sent = mail.send(agent(API), note("0", MAIN, "Something")).await;
    sent.unwrap();
    assert_eq!(wake(&mut mail, 1).await, Wake::NotYet);

    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    assert_eq!(wake(&mut mail, 1).await, now());
}

#[tokio::test]
async fn my_reply_to_an_agent_wakes_it_too() {
    let mut mail = Mail::new();
    let sent = mail.send(agent(MAIN), note("1", "tom", "Done?")).await;
    sent.unwrap();
    let replied = mail.reply(Actor::Me, replying("2", 1, "Yes")).await;
    replied.unwrap();

    assert_eq!(wake(&mut mail, 1).await, now());
}

#[tokio::test]
async fn what_somebody_adds_to_their_own_message_as_a_reply_wakes_nobody() {
    let mut mail = Mail::new();
    let sent = mail.send(agent(API), note("1", MAIN, "Something")).await;
    sent.unwrap();
    let more = mail.reply(agent(API), replying("2", 1, "And this")).await;
    more.unwrap();

    assert_eq!(wake(&mut mail, 1).await, Wake::NotYet);
}

#[tokio::test]
async fn an_escalation_wakes_and_so_does_a_note_of_which_komrade_says_so() {
    let answer = SendMessage {
        wakes: Wakes::AnIdleAgent,
        ..note("1", MAIN, "What you asked")
    };
    for message in [
        escalation("1", MAIN),
        escalation("1", WORKSPACE),
        answer.clone(),
    ] {
        let mut mail = Mail::new();
        mail.send(agent(API), message).await.unwrap();
        assert_eq!(wake(&mut mail, 1).await, now());
    }
}

#[tokio::test]
async fn a_message_wakes_one_conversation_twice_at_most() {
    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;

    let mut woken = Vec::new();
    for since in 1..=3 {
        woken.push(wake(&mut mail, since).await);
        mail.wait(1);
    }
    assert_eq!(woken, [now(), now(), Wake::NotYet]);

    let another = WaitToWake {
        conversation: "conversation-2".to_owned(),
        ..waits(4)
    };
    let woken = mail.wait_to_wake(agent(MAIN), another).await;
    assert_eq!(woken, Ok(now()), "it knows nothing of it");
}

#[tokio::test]
async fn two_that_ask_around_the_end_of_one_turn_wake_the_agent_once() {
    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    assert_eq!(wake(&mut mail, 1).await, now());
    assert_eq!(wake(&mut mail, 1).await, now(), "its answer was lost");
    assert_eq!(wake(&mut mail, 2).await, Wake::NotYet);

    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    assert_eq!(wake(&mut mail, 1).await, now());
    let ends = at(Moment::TurnEnd, "before", 9);
    mail.take(agent(MAIN), ends).await.unwrap();
    assert_eq!(wake(&mut mail, 2).await, Wake::NotYet);

    // It leaves its mail alone in the turn that begins, and is woken once more.
    let began = at(Moment::Prompt, "woken", 10);
    mail.take(agent(MAIN), began).await.unwrap();
    assert_eq!(wake(&mut mail, 3).await, now());
}

/// Who could not be woken, once some time went by without a word of any agent.
fn not_woken(mail: &mut Mail) -> Vec<String> {
    mail.wait(1);
    let all = mail.walkie_talkie.not_woken(mail.now);
    all.into_iter().map(|it| it.address.to_string()).collect()
}

#[tokio::test]
async fn an_agent_that_was_told_and_began_no_turn_could_not_be_woken_until_somebody_waits_again() {
    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    assert_eq!(wake(&mut mail, 1).await, now());
    assert_eq!(mail.walkie_talkie.not_woken(mail.now), [], "it may begin");
    assert_eq!(not_woken(&mut mail), [MAIN]);

    // I wrote something to it, and that turn ended.
    let mine = at(Moment::Prompt, "mine", 10);
    mail.take(agent(MAIN), mine).await.unwrap();
    mail.printed(agent(MAIN), 10, 11).await;
    wake(&mut mail, 2).await;
    assert_eq!(not_woken(&mut mail), Vec::<String>::new());
}

#[tokio::test]
async fn an_agent_whose_woken_turn_failed_could_not_be_woken_and_its_mail_still_waits() {
    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    wake(&mut mail, 1).await;
    let woken = at(Moment::Prompt, "woken", 10);
    mail.take(agent(MAIN), woken).await.unwrap();
    mail.printed(agent(MAIN), 10, 11).await;
    assert_eq!(mail.walkie_talkie.not_woken(mail.now), []);

    // Nobody waits after a turn that failed.
    assert_eq!(not_woken(&mut mail), [MAIN]);
    assert!(mail.is_worth_a_turn(agent(MAIN)).await);

    // It went on with what it was handed before it failed.
    let went_on = at(Moment::ToolBoundary, "woken", 12);
    mail.take(agent(MAIN), went_on).await.unwrap();
    assert!(!mail.is_worth_a_turn(agent(MAIN)).await);
}

#[tokio::test]
async fn a_note_is_not_worth_a_turn_and_one_who_still_waits_can_be_woken() {
    let mut mail = Mail::new();
    wake(&mut mail, 1).await;
    let sent = mail.send(agent(API), note("0", MAIN, "Something")).await;
    sent.unwrap();
    assert!(!mail.is_worth_a_turn(agent(MAIN)).await);
    assert_eq!(wake(&mut mail, 1).await, Wake::NotYet);
    assert_eq!(not_woken(&mut mail), Vec::<String>::new());
}

#[tokio::test]
async fn what_the_agent_has_does_not_wake_it() {
    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    let take = at(Moment::ToolBoundary, "p", 10);
    mail.take(agent(MAIN), take).await.unwrap();
    mail.printed(agent(MAIN), 10, 11).await;
    assert_eq!(wake(&mut mail, 1).await, Wake::NotYet);

    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    mail.check(agent(MAIN), checking("a")).await.unwrap();
    assert_eq!(wake(&mut mail, 1).await, Wake::NotYet);
}

#[tokio::test]
async fn the_mail_that_woke_an_agent_is_handed_over_in_the_turn_that_it_began() {
    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    assert_eq!(wake(&mut mail, 1).await, now());

    let take = at(Moment::Prompt, "woken", 10);
    let handed = common::handed(mail.take(agent(MAIN), take).await.unwrap());

    assert_eq!(handed.messages.len(), 1);
}

#[tokio::test]
async fn the_one_that_began_last_waits_and_those_before_it_are_let_go() {
    let mut mail = Mail::new();
    assert_eq!(wake(&mut mail, 1).await, Wake::NotYet);
    assert_eq!(wake(&mut mail, 2).await, Wake::NotYet);
    asked_and_replied(&mut mail).await;

    assert_eq!(wake(&mut mail, 1).await, Wake::LetGo);
    assert_eq!(wake(&mut mail, 2).await, now());

    let another_start = WaitToWake {
        agent: AgentProcess {
            run: "run-2".to_owned(),
            process: 1,
        },
        ..waits(1)
    };
    let woken = mail.wait_to_wake(agent(MAIN), another_start).await;
    assert_eq!(woken, Ok(now()), "the clock of the machine began anew");
}

#[tokio::test]
async fn without_mail_nothing_is_read_until_some_arrives() {
    let mut mail = Mail::new();
    let known = |mail: &mut Mail| mail.walkie_talkie.waits_to_wake(&MAIN.into(), &waits(1));
    assert!(matches!(known(&mut mail), KnownWake::NotKnown { .. }));

    wake(&mut mail, 1).await;
    assert_eq!(known(&mut mail), KnownWake::Nothing);

    asked_and_replied(&mut mail).await;
    assert!(matches!(known(&mut mail), KnownWake::NotKnown { .. }));
}
