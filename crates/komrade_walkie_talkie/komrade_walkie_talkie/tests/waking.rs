//! For what an agent that does nothing begins a turn.

mod common;

use chrono::{DateTime, TimeDelta, Utc};
use common::{API, MAIN, Mail, REVIEWER, agent, at, checking, note, process, replying};
use komrade_walkie_talkie::{
    Actor, AgentProcess, Answer, DeliveryError, Holder, Input, Kind, KnownDelivery, KnownWake,
    Moment, NotWoken, Output, Request, Resting, Rests, SendMessage, Silent, Speaks, WaitToWake,
    Wake, WalkieTalkieEvent, Wanted, Writer,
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
async fn whatever_i_write_to_an_agent_wakes_it() {
    for to in [MAIN, WORKSPACE] {
        let mut mail = Mail::new();
        let sent = mail.send(Actor::Me, note("1", to, "Something")).await;
        sent.unwrap();
        assert_eq!(wake(&mut mail, 1).await, now(), "{to}");

        mail.check(agent(MAIN), checking("a")).await.unwrap();
        assert_eq!(wake(&mut mail, 1).await, Wake::NotYet);
        let more = mail.reply(Actor::Me, replying("2", 1, "And this")).await;
        more.unwrap();
        assert_eq!(wake(&mut mail, 1).await, now(), "{to}: more of mine");
    }

    let mut mail = Mail::new();
    let sent = mail.send(agent(MAIN), note("1", "tom", "Done?")).await;
    sent.unwrap();
    let replied = mail.reply(Actor::Me, replying("2", 1, "Yes")).await;
    replied.unwrap();
    assert_eq!(wake(&mut mail, 1).await, now());
}

#[tokio::test]
async fn what_i_write_to_a_workspace_wakes_its_main_session_alone() {
    let mut mail = Mail::new();
    let sent = mail
        .send(Actor::Me, note("1", WORKSPACE, "Something"))
        .await;
    sent.unwrap();
    let other = mail.wait_to_wake(agent(API), waits(1)).await;
    assert_eq!(other, Ok(Wake::NotYet));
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
async fn an_escalation_wakes() {
    for to in [MAIN, WORKSPACE] {
        let mut mail = Mail::new();
        let sent = mail.send(agent(API), escalation("1", to)).await;
        sent.unwrap();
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
async fn a_request_to_wake_counts_for_nothing_once_its_asker_left_and_every_other_is_carried_out() {
    let mut mail = Mail::new();
    let sent = mail.send(agent(API), escalation("0", MAIN)).await;
    sent.unwrap();
    let KnownWake::NotKnown { addresses } = mail.waits_to_wake(&agent(MAIN), &waits(1), Rests::Yes)
    else {
        panic!("nobody else waits, and mail is there");
    };
    let asks = Request::Wake {
        wait: waits(1),
        addresses,
    };
    let (looks, reads) = mail.asked(agent(MAIN), asks.clone());
    let (waits_too, none) = mail.asked(agent(MAIN), asks);
    let (sends, none_either) = mail.asked(
        agent(API),
        Request::Send(Box::new(note("1", MAIN, "Something"))),
    );
    assert_eq!((none, none_either), (vec![], vec![]), "one after the other");

    let mut outputs = Vec::new();
    for ticket in [looks, waits_too, sends] {
        let left = Input::AskerLeft { ticket };
        outputs.extend(mail.walkie_talkie.handle(left, mail.now));
    }
    outputs.extend(reads);
    let answers = mail.carry_out(outputs).await;

    let not_yet = || Answer::Woken(Ok(Wake::NotYet));
    assert!(
        matches!(answers.as_slice(), [first, second, (last, Answer::Sent(Ok(_)))]
            if *first == (looks, not_yet()) && *second == (waits_too, not_yet()) && *last == sends),
        "{answers:?}"
    );
    assert_eq!(wake(&mut mail, 1).await, now());
    assert_eq!(wake(&mut mail, 1).await, now(), "both are left");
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

/// The agent at `MAIN`, which rests since `since` as the sessions say.
fn resting(conversation: &str, since: DateTime<Utc>) -> Resting {
    Resting {
        session: MAIN.into(),
        address: MAIN.parse().unwrap(),
        agent: process(),
        conversation: conversation.to_owned(),
        since,
    }
}

/// Since when `agent` cannot be woken, by a daemon that ran for an hour before, on a machine that never slept.
fn cannot_be_woken(mail: &mut Mail, agent: &Resting) -> Option<DateTime<Utc>> {
    after_a_sleep(mail, agent, TimeDelta::zero())
}

/// The same on a machine that slept for so long by now.
fn after_a_sleep(mail: &mut Mail, agent: &Resting, slept: TimeDelta) -> Option<DateTime<Utc>> {
    let since_the_test_began = mail.now - DateTime::UNIX_EPOCH;
    let up_for = TimeDelta::hours(1) + since_the_test_began - slept;
    after_a_start(mail, agent, up_for)
}

fn after_a_start(mail: &mut Mail, agent: &Resting, up_for: TimeDelta) -> Option<DateTime<Utc>> {
    let resting = vec![agent.clone()];
    let answer = mail.answered_at_once(|ticket| Input::WhoCannotBeWoken {
        ticket,
        resting,
        up_for,
    });
    match answer {
        Answer::CannotBeWoken(all) => all.first().map(|it| it.since),
        other => panic!("another answer: {other:?}"),
    }
}

/// Whether mail that is worth a turn waits for `agent`, which cannot be woken.
async fn is_not_woken(mail: &mut Mail, agent: &Resting) -> bool {
    let (agent, since) = (agent.clone(), agent.since);
    let not_woken = mail.who_is_not_woken(vec![Silent { agent, since }]).await;
    assert!(not_woken.not_known.is_empty(), "{not_woken:?}");
    !not_woken.all.is_empty()
}

fn went_on(outputs: &[Output]) -> bool {
    let went_on = WalkieTalkieEvent::AgentWentOn {
        session: MAIN.into(),
    };
    outputs.contains(&Output::Event(went_on))
}

/// A hook of the agent at `MAIN` is heard, and what that says.
fn hook(mail: &mut Mail, moment: Moment) -> Vec<Output> {
    let KnownDelivery::NotKnown { addresses } = mail.takes_delivery(&agent(MAIN)) else {
        panic!("something is unread");
    };
    let take = Request::Take {
        take: at(moment, "p", 10),
        speaks: Speaks::ForTheAgent,
        addresses,
    };
    mail.asked(agent(MAIN), take).1
}

#[tokio::test]
async fn an_agent_for_which_nobody_asks_any_more_cannot_be_woken_until_it_goes_on() {
    let mut mail = Mail::new();
    let rests = resting("conversation-1", mail.now);
    asked_and_replied(&mut mail).await;
    mail.wait(5);
    let told_at = mail.now;
    assert_eq!(wake(&mut mail, 1).await, now());
    mail.now += TimeDelta::seconds(34);
    assert_eq!(cannot_be_woken(&mut mail, &rests), None, "it may ask again");
    mail.now += TimeDelta::seconds(1);
    assert_eq!(cannot_be_woken(&mut mail, &rests), Some(told_at));

    let looked_at = resting("conversation-1", mail.now);
    assert_eq!(cannot_be_woken(&mut mail, &looked_at), Some(told_at));

    assert!(went_on(&hook(&mut mail, Moment::Prompt)));
    assert_eq!(cannot_be_woken(&mut mail, &rests), None);
}

#[tokio::test]
async fn an_agent_of_which_nothing_was_said_goes_on_without_a_word() {
    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    assert!(!went_on(&hook(&mut mail, Moment::Prompt)));
}

#[tokio::test]
async fn an_agent_whose_turn_failed_cannot_be_woken_and_its_mail_still_waits() {
    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    let woken = at(Moment::Prompt, "woken", 10);
    mail.take(agent(MAIN), woken).await.unwrap();
    mail.printed(agent(MAIN), 10, 11).await;
    mail.wait(5);

    // It was its first turn, so nobody ever waited for it.
    let failed = resting("conversation-1", mail.now);
    assert_eq!(cannot_be_woken(&mut mail, &failed), None, "just now");
    mail.wait(1);
    assert_eq!(cannot_be_woken(&mut mail, &failed), Some(failed.since));
    assert!(is_not_woken(&mut mail, &failed).await);

    // It went on with what it was handed before it failed.
    let went_on = at(Moment::ToolBoundary, "woken", 12);
    mail.take(agent(MAIN), went_on).await.unwrap();
    assert!(!is_not_woken(&mut mail, &failed).await);
}

#[tokio::test]
async fn a_daemon_that_starts_leaves_time_to_ask_and_then_knows_who_cannot_be_woken() {
    let mut mail = Mail::new();
    let rests = resting("conversation-1", mail.now);
    mail.wait(60);
    let early = after_a_start(&mut mail, &rests, TimeDelta::seconds(34));
    assert_eq!(early, None);
    let later = after_a_start(&mut mail, &rests, TimeDelta::seconds(35));
    assert_eq!(later, Some(rests.since));

    asked_and_replied(&mut mail).await;
    wake(&mut mail, 1).await;
    assert_eq!(cannot_be_woken(&mut mail, &rests), None, "one waits");
    // The first turn of another conversation failed, and the one that waits does so for the one before.
    let another = resting("conversation-2", rests.since);
    assert_eq!(cannot_be_woken(&mut mail, &another), Some(rests.since));
}

#[tokio::test]
async fn a_machine_that_slept_leaves_time_to_ask_again() {
    let mut mail = Mail::new();
    let rests = resting("conversation-1", mail.now);
    asked_and_replied(&mut mail).await;
    let asked_at = mail.now;
    wake(&mut mail, 1).await;
    mail.now += TimeDelta::seconds(20);
    assert_eq!(cannot_be_woken(&mut mail, &rests), None);

    let night = TimeDelta::hours(8);
    mail.now += night + TimeDelta::seconds(2);
    assert_eq!(after_a_sleep(&mut mail, &rests, night), None, "it slept");
    mail.now += TimeDelta::seconds(34);
    assert_eq!(after_a_sleep(&mut mail, &rests, night), None);
    // Nobody asks any more.
    mail.now += TimeDelta::seconds(1);
    let silent = after_a_sleep(&mut mail, &rests, night);
    assert_eq!(silent, Some(asked_at));

    // That is no news after another night.
    let nights = night * 2;
    mail.now += night;
    let still = after_a_sleep(&mut mail, &rests, nights);
    assert_eq!(still, Some(asked_at));
    wake(&mut mail, 2).await;
    assert_eq!(after_a_sleep(&mut mail, &rests, nights), None);
}

#[tokio::test]
async fn a_clock_that_was_an_hour_ahead_and_is_set_back_hides_nobody() {
    let mut mail = Mail::new();
    let rests = resting("conversation-1", mail.now);
    asked_and_replied(&mut mail).await;
    let asked_at = mail.now;
    wake(&mut mail, 1).await;
    mail.now += TimeDelta::seconds(20);
    assert_eq!(cannot_be_woken(&mut mail, &rests), None);

    let ahead = TimeDelta::hours(1);
    mail.now += ahead;
    let looks_like_a_sleep = after_a_sleep(&mut mail, &rests, ahead);
    assert_eq!(looks_like_a_sleep, None);

    mail.now -= ahead;
    assert_eq!(cannot_be_woken(&mut mail, &rests), None);
    mail.now += TimeDelta::seconds(15);
    assert_eq!(cannot_be_woken(&mut mail, &rests), Some(asked_at));
}

#[tokio::test]
async fn who_waits_and_who_cannot_be_woken_is_said_while_other_mail_is_read() {
    let mut mail = Mail::new();
    let rests = resting("conversation-1", mail.now);
    let (ticket, reads) = mail.asked(agent(API), Request::Check(checking("a")));
    assert!(matches!(reads.as_slice(), [Output::Load { .. }]));

    let last = mail.waits_to_wake(&agent(MAIN), &waits(2), Rests::Yes);
    assert!(matches!(last, KnownWake::NotKnown { .. }));
    let before = mail.waits_to_wake(&agent(MAIN), &waits(1), Rests::Yes);
    assert_eq!(before, KnownWake::Known(Ok(Wake::LetGo)));
    mail.wait(1);
    assert_eq!(cannot_be_woken(&mut mail, &rests), Some(rests.since));

    let answers = mail.carry_out(reads).await;
    assert!(matches!(answers.as_slice(), [(of, _)] if *of == ticket));
}

#[tokio::test]
async fn a_note_is_not_worth_a_turn() {
    let mut mail = Mail::new();
    wake(&mut mail, 1).await;
    let sent = mail.send(agent(API), note("0", MAIN, "Something")).await;
    sent.unwrap();
    let rests = resting("conversation-1", mail.now);
    mail.wait(1);
    assert!(cannot_be_woken(&mut mail, &rests).is_some());
    assert!(!is_not_woken(&mut mail, &rests).await);
    assert_eq!(wake(&mut mail, 1).await, Wake::NotYet);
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
    let known = |mail: &mut Mail| mail.waits_to_wake(&agent(MAIN), &waits(1), Rests::Yes);
    assert!(matches!(known(&mut mail), KnownWake::NotKnown { .. }));

    wake(&mut mail, 1).await;
    assert_eq!(known(&mut mail), KnownWake::Known(Ok(Wake::NotYet)));

    asked_and_replied(&mut mail).await;
    assert!(matches!(known(&mut mail), KnownWake::NotKnown { .. }));
}

#[tokio::test]
async fn an_agent_that_works_is_not_woken_and_no_mail_is_read_for_it() {
    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;

    let works = mail.waits_to_wake(&agent(MAIN), &waits(2), Rests::No);
    assert_eq!(works, KnownWake::Known(Ok(Wake::NotYet)));

    let before = mail.waits_to_wake(&agent(MAIN), &waits(1), Rests::No);
    assert_eq!(
        before,
        KnownWake::Known(Ok(Wake::LetGo)),
        "it waits all the same"
    );
    assert_eq!(wake(&mut mail, 2).await, now());
}

#[tokio::test]
async fn who_is_not_known_to_be_the_agent_takes_nobodys_place() {
    let mut mail = Mail::new();
    asked_and_replied(&mut mail).await;
    let reason = "the sessions do not run".to_owned();
    let refused = [
        (Rests::ForAnother, DeliveryError::NotItsAgent),
        (
            Rests::NotKnown {
                reason: reason.clone(),
            },
            DeliveryError::AgentNotKnown { reason },
        ),
    ];

    for (rests, error) in refused {
        let known = mail.waits_to_wake(&agent(MAIN), &waits(9), rests);
        assert_eq!(known, KnownWake::Known(Err(error)));
    }

    assert_eq!(wake(&mut mail, 1).await, now());
}

/// The agents at `addresses`, as the mail says a minute later that they are silent.
fn said_to_be_silent(mail: &mut Mail, addresses: &[&str]) -> Vec<Silent> {
    mail.wait(1);
    let resting = addresses.iter().map(|it| silent(it).agent).collect();
    let answer = mail.answered_at_once(|ticket| Input::WhoCannotBeWoken {
        ticket,
        resting,
        up_for: TimeDelta::hours(1),
    });
    match answer {
        Answer::CannotBeWoken(all) => all,
        other => panic!("another answer: {other:?}"),
    }
}

/// The agent at `address`, silent since the beginning.
fn silent(address: &str) -> Silent {
    let rests = resting("conversation-1", DateTime::UNIX_EPOCH);
    Silent {
        since: rests.since,
        agent: Resting {
            session: address.into(),
            address: address.parse().unwrap(),
            ..rests
        },
    }
}

#[tokio::test]
async fn an_agent_without_mail_is_not_looked_at_and_is_still_known_to_be_silent() {
    let mut mail = Mail::new();
    let rests = resting("conversation-1", mail.now);
    let asked_at = mail.now;
    assert_eq!(wake(&mut mail, 1).await, Wake::NotYet);
    mail.wait(1);
    assert_eq!(cannot_be_woken(&mut mail, &rests), None, "nothing waits");

    let looked_at = resting("conversation-1", mail.now);
    let sent = mail.send(agent(API), escalation("1", MAIN)).await;
    sent.unwrap();
    let silent_since = cannot_be_woken(&mut mail, &looked_at);
    assert_eq!(silent_since, Some(asked_at));
    assert!(went_on(&hook(&mut mail, Moment::Prompt)));
}

#[tokio::test]
async fn the_mail_of_all_silent_agents_is_read_at_once_and_a_damaged_mailbox_hides_no_other() {
    let mut mail = Mail::new();
    for (request, to) in [("1", WORKSPACE), ("2", REVIEWER), ("3", API)] {
        let sent = mail.send(Actor::Me, note(request, to, "Something")).await;
        sent.unwrap();
    }
    let api = Writer::Session { id: API.into() };
    mail.store.make_mailbox_unreadable(Holder::from(&api));

    let all = said_to_be_silent(&mut mail, &[MAIN, REVIEWER, API]);
    assert_eq!(all, [MAIN, REVIEWER, API].map(silent));
    let (_, outputs) = mail.asked(Actor::Me, Request::WhoIsNotWoken { silent: all });
    let reads = |it: &Output| {
        matches!(
            it,
            Output::Load {
                wanted: Wanted::Mailboxes { .. },
                ..
            }
        )
    };
    assert!(matches!(outputs.as_slice(), [one] if reads(one)));
    let answers = mail.carry_out(outputs).await;

    let [(_, Answer::NotWoken(not_woken))] = answers.as_slice() else {
        panic!("one answer, and nothing else was read: {answers:?}");
    };
    assert_eq!(not_woken.all, [silent(MAIN), silent(REVIEWER)]);
    assert_eq!(not_woken.not_known, [API.into()].into());
}

#[tokio::test]
async fn an_agent_that_is_heard_before_its_mail_is_looked_at_is_not_listed() {
    let mut mail = Mail::new();
    let sent = mail.send(agent(API), escalation("1", MAIN)).await;
    sent.unwrap();
    let silent = said_to_be_silent(&mut mail, &[MAIN]);
    assert_eq!(silent.len(), 1);
    let before = mail.who_is_not_woken(silent.clone()).await;
    assert_eq!(before.all, silent);

    // What it is handed is unread until it goes on.
    let heard = at(Moment::ToolBoundary, "p", 10);
    mail.take(agent(MAIN), heard).await.unwrap();
    assert_eq!(mail.who_is_not_woken(silent).await, NotWoken::default());
}

#[tokio::test]
async fn nothing_is_read_when_there_is_no_agent_to_look_for() {
    let mut mail = Mail::new();
    mail.unreadable = |_| panic!("nothing is to be read");
    let nobody = mail.who_is_not_woken(Vec::new()).await;
    assert_eq!(nobody, NotWoken::default());
}

#[tokio::test]
async fn nobody_looks_for_who_is_not_woken_once_the_asker_left() {
    let mut mail = Mail::new();
    let asks = || Request::WhoIsNotWoken {
        silent: vec![silent(MAIN)],
    };
    let (looks, reads) = mail.asked(Actor::Me, asks());
    let (waits_too, _) = mail.asked(Actor::Me, asks());

    let mut left = |ticket| {
        let left = Input::AskerLeft { ticket };
        mail.walkie_talkie.handle(left, mail.now)
    };
    let nobody = |ticket| Output::Answer {
        ticket,
        answer: Answer::NotWoken(NotWoken::default()),
    };
    assert_eq!(left(waits_too), [nobody(waits_too)]);
    assert_eq!(left(looks), [nobody(looks)]);
    assert_eq!(mail.carry_out(reads).await, []);
}

#[tokio::test]
async fn i_have_no_agent_that_anybody_wakes_whatever_is_said_of_it() {
    let mut mail = Mail::new();
    for rests in [Rests::Yes, Rests::No, Rests::ForAnother] {
        let known = mail.waits_to_wake(&Actor::Me, &waits(1), rests);
        assert_eq!(known, KnownWake::Known(Err(DeliveryError::NotASession)));
    }
}
