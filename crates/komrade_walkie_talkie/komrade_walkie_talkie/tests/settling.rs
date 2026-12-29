//! What whoever asked a question does with it before it was answered: takes it back, goes on without the answer, or asks
//! another one in its place.

mod common;

use common::{
    API, MAIN, Mail, REVIEWER, agent, checking, message_id, note, numbers, project, replying,
    request_id, taking_back, went_on, workspace,
};
use komrade_walkie_talkie::{
    Actor, Advice, AskQuestion, Asked, Asks, Body, Choices, Comes, Ended, Kind, KnownWorkspaces,
    MailConfig, MessageReference, NotClosedError, Question, Reaches, Says, SendError, SendMessage,
    SettleQuestion, Settled, Settles, Stands, Undoing, Why,
};

fn asks(undoing: Undoing) -> Box<Asks> {
    let choices = Choices::new(&[("release", Some("on Friday")), ("main", Some("later"))]);
    let why = Why::new("both are fine").unwrap();
    let advice = Some(Advice::NoPreference { why });
    Box::new(Asks::new(choices.ok(), advice, Some(undoing), None, None).unwrap())
}

fn question(request: &str, to: &str) -> SendMessage {
    SendMessage {
        says: Says::Question {
            asks: asks(Undoing::CanBeUndone),
        },
        ..note(request, to, "Which base?")
    }
}

fn instead(request: &str, of: u64, to: Option<&str>) -> AskQuestion {
    AskQuestion {
        request: request_id(request),
        asked: Asked::InsteadOf {
            question: MessageReference::Id(message_id(of)),
            to: to.map(str::to_owned),
        },
        question: Question::new("Which branch does the fix go on?").unwrap(),
        asks: asks(Undoing::CanBeUndone),
    }
}

#[tokio::test]
async fn a_question_that_is_taken_back_waits_no_more_and_i_still_read_why() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", "tom")).await.unwrap();

    let taken = taking_back("2", 1, Some("The test showed it."));
    let sent = mail.settle(agent(API), taken.clone()).await.unwrap();
    let again = mail.settle(agent(API), taken).await.unwrap();

    assert_eq!(sent.closes, Some(message_id(1)));
    assert_eq!(sent.to.to_string(), "tom");
    assert_eq!(again, sent, "one request sends once");
    let mine = mail.mine().await.unwrap();
    assert_eq!((mine.waits.len(), mine.went_on.len()), (0, 0));
    let read = mail.check(Actor::Me, checking("a")).await.unwrap();
    assert_eq!(numbers(&read), [1, 2]);
    let said = &read.messages[1].message;
    let how = Settled::TakenBack;
    assert_eq!(said.kind, Kind::Settled { how });
    assert_eq!(said.body.as_str(), "The test showed it.");
    assert_eq!(said.subject, None);
}

#[tokio::test]
async fn a_question_that_went_on_without_me_is_told_whole_until_i_read_that() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", "tom")).await.unwrap();
    mail.settle(agent(API), went_on("2", 1, "release"))
        .await
        .unwrap();

    let mine = mail.mine().await.unwrap();
    mail.check(Actor::Me, checking("a")).await.unwrap();
    let after = mail.mine().await.unwrap();

    assert_eq!(mine.waits.len(), 0);
    let [went_on] = &mine.went_on[..] else {
        panic!("one went on: {:?}", mine.went_on)
    };
    assert_eq!(went_on.question.message.id, message_id(1));
    assert!(matches!(
        went_on.question.message.kind,
        Kind::Question { .. }
    ));
    assert_eq!(went_on.said.id, message_id(2));
    assert_eq!(went_on.said.body.as_str(), "release");
    assert_eq!(after.went_on.len(), 0);
}

#[tokio::test]
async fn nobody_goes_on_without_the_answer_to_something_final() {
    let mut mail = Mail::new();
    let last = SendMessage {
        says: Says::Question {
            asks: asks(Undoing::Final),
        },
        ..question("1", "tom")
    };
    mail.send(agent(API), last).await.unwrap();

    let refused = mail.settle(agent(API), went_on("2", 1, "release")).await;
    let waits = mail.mine().await.unwrap().waits.len();
    let taken = mail.settle(agent(API), taking_back("3", 1, None)).await;

    let question = message_id(1);
    let error = NotClosedError::IsFinal { question };
    assert_eq!(refused, Err(SendError::NotClosed { error }));
    assert_eq!(waits, 1);
    assert!(taken.is_ok());
}

#[tokio::test]
async fn my_answer_to_what_went_on_without_me_takes_it_out_of_that() {
    // I reply to the question, or to what says that they went on.
    for replied_to in [1, 2] {
        let mut mail = Mail::new();
        mail.send(agent(API), question("1", "tom")).await.unwrap();
        mail.settle(agent(API), went_on("2", 1, "release"))
            .await
            .unwrap();
        assert_eq!(mail.mine().await.unwrap().went_on.len(), 1);

        let sent = mail
            .reply(Actor::Me, replying("3", replied_to, "main"))
            .await;

        assert_eq!(sent.unwrap().closes, None);
        let mine = mail.mine().await.unwrap();
        assert_eq!(mine.went_on, [], "replied to {replied_to}");
        assert_eq!(mine.unread, 2, "I read neither of the two");
    }
}

#[tokio::test]
async fn the_body_of_what_went_on_without_me_counts_after_what_waits() {
    let mut mail = Mail::with(MailConfig {
        all_waiting_characters: 150,
        ..MailConfig::default()
    });
    let long = |request| SendMessage {
        body: Body::new(&"a".repeat(100)).unwrap(),
        ..question(request, "tom")
    };
    mail.send(agent(API), long("1")).await.unwrap();
    mail.settle(agent(API), went_on("2", 1, "release"))
        .await
        .unwrap();
    let alone = mail.mine().await.unwrap();
    mail.send(agent(API), long("3")).await.unwrap();

    let mine = mail.mine().await.unwrap();

    assert_eq!(alone.went_on[0].question.cut_of, None);
    assert_eq!(mine.waits[0].cut_of, None);
    assert_eq!(mine.went_on[0].question.cut_of, Some(100));
    assert_eq!(mine.went_on[0].said.body.as_str(), "release");
}

#[tokio::test]
async fn whoever_goes_on_says_which_answer_they_took_and_it_is_one_of_the_question() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", "tom")).await.unwrap();
    let taking = |request, took| SettleQuestion {
        settles: Settles::WentOn {
            with: Why::new("main, the release is out").unwrap(),
            took: Some(took),
        },
        ..taking_back(request, 1, None)
    };

    for (request, answer) in [("2", 0), ("3", 3)] {
        let refused = mail.settle(agent(API), taking(request, answer)).await;
        let error = NotClosedError::NoSuchAnswer {
            question: message_id(1),
            answer,
            given: 2,
        };
        assert_eq!(refused, Err(SendError::NotClosed { error }));
    }
    mail.settle(agent(API), taking("4", 2)).await.unwrap();

    let mine = mail.mine().await.unwrap();
    let how = Settled::WentOn { took: Some(2) };
    assert_eq!(mine.went_on[0].said.kind, Kind::Settled { how });
}

#[tokio::test]
async fn what_takes_the_place_of_something_final_is_final_too() {
    let mut mail = Mail::new();
    let last = SendMessage {
        says: Says::Question {
            asks: asks(Undoing::Final),
        },
        ..question("1", "tom")
    };
    mail.send(agent(API), last).await.unwrap();
    let still_final = AskQuestion {
        asks: asks(Undoing::Final),
        ..instead("3", 1, None)
    };

    let refused = mail.ask_question(agent(API), instead("2", 1, None)).await;
    let asked = mail.ask_question(agent(API), still_final).await;
    let went_on = mail.settle(agent(API), went_on("4", 2, "release")).await;

    let question = message_id(1);
    let error = NotClosedError::StaysFinal { question };
    assert_eq!(refused, Err(SendError::NotClosed { error }));
    assert_eq!(asked.unwrap().closes, Some(message_id(1)));
    let question = message_id(2);
    let error = NotClosedError::IsFinal { question };
    assert_eq!(went_on, Err(SendError::NotClosed { error }));
}

#[tokio::test]
async fn a_question_to_somebody_who_is_gone_is_settled_all_the_same() {
    let archived = workspace(
        "kp/0.19/main",
        Stands::Ended(Ended::Archived),
        &["claude", "reviewer"],
    );
    let gone = project("kp", "platform", KnownWorkspaces::Read(vec![archived]));
    let reason = "its disk is not there".to_owned();
    let not_known = project("kp", "platform", KnownWorkspaces::NotRead { reason });
    for (now, reaches) in [
        (gone, Reaches::WorkspaceEnded),
        (not_known, Reaches::NotKnown),
    ] {
        let mut mail = Mail::new();
        let asked = question("1", "kp/0.19/main");
        mail.send(agent("claude@gadgets/login"), asked)
            .await
            .unwrap();
        mail.addresses.as_mut().unwrap().projects[0] = now;

        let taken = taking_back("2", 1, None);
        let taken = mail.settle(agent("claude@gadgets/login"), taken).await;

        let taken = taken.unwrap();
        assert_eq!(taken.closes, Some(message_id(1)));
        assert_eq!(taken.to.to_string(), "kp/0.19/main");
        assert_eq!(taken.reaches, reaches);
    }
}

#[tokio::test]
async fn only_an_open_question_of_ones_own_is_closed_so() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", "tom")).await.unwrap();
    mail.send(agent(API), note("2", "tom", "Done"))
        .await
        .unwrap();
    let not_closed = |error| Err(SendError::NotClosed { error });
    let not_theirs = |message| {
        let message = message_id(message);
        not_closed(NotClosedError::NotTheirQuestion { message })
    };

    let of_another = mail.settle(Actor::Me, taking_back("3", 1, None)).await;
    let no_question = mail.settle(agent(API), taking_back("4", 2, None)).await;
    let not_seen = mail.settle(agent(MAIN), taking_back("5", 1, None)).await;
    mail.reply(Actor::Me, replying("6", 1, "Main."))
        .await
        .unwrap();
    let answered = NotClosedError::Answered {
        question: message_id(1),
        answer: message_id(3),
    };
    let too_late = mail.settle(agent(API), taking_back("7", 1, None)).await;
    let replaced = mail.ask_question(agent(API), instead("8", 1, None)).await;
    mail.send(agent(API), question("9", "tom")).await.unwrap();
    mail.settle(agent(API), taking_back("10", 4, None))
        .await
        .unwrap();
    let twice = mail.settle(agent(API), went_on("11", 4, "main")).await;

    assert_eq!(of_another, not_theirs(1));
    assert_eq!(no_question, not_theirs(2));
    let message = MessageReference::Id(message_id(1));
    assert_eq!(not_seen, Err(SendError::NoSuchMessage { message }));
    assert_eq!(too_late, not_closed(answered.clone()));
    assert_eq!(replaced, not_closed(answered));
    let closed = NotClosedError::Closed {
        question: message_id(4),
        by: message_id(5),
    };
    assert_eq!(twice, not_closed(closed));
}

#[tokio::test]
async fn a_better_question_takes_the_place_of_the_one_that_waits() {
    let mut mail = Mail::new();
    let first = mail.send(agent(API), question("1", "tom")).await.unwrap();

    let second = mail.ask_question(agent(API), instead("2", 1, None)).await;
    let again = mail.ask_question(agent(API), instead("2", 1, None)).await;
    let third = mail
        .ask_question(agent(API), instead("3", 2, Some("tom")))
        .await
        .unwrap();
    let of_another = mail
        .ask_question(agent(API), instead("4", 3, Some("claude@main")))
        .await;

    let second = second.unwrap();
    assert_eq!(again, Ok(second.clone()));
    assert_eq!(second.closes, Some(message_id(1)));
    assert_eq!(second.safehouse, first.safehouse);
    assert_eq!(third.closes, Some(message_id(2)));
    let asked = "tom".parse().unwrap();
    assert_eq!(of_another, Err(SendError::AskedOfAnother { asked }));
    let waits = mail.mine().await.unwrap().waits;
    let [waits] = &waits[..] else {
        panic!("one waits: {waits:?}")
    };
    assert_eq!(waits.message.id, message_id(3));
    let Kind::Question { instead_of, .. } = &waits.message.kind else {
        panic!("it is a question")
    };
    assert_eq!(*instead_of, Some(message_id(2)));
}

#[tokio::test]
async fn an_answer_to_a_question_that_was_closed_is_delivered_as_a_later_one() {
    let mut mail = Mail::new();
    mail.send(agent(API), question("1", "tom")).await.unwrap();
    mail.settle(agent(API), taking_back("2", 1, None))
        .await
        .unwrap();

    let sent = mail.reply(Actor::Me, replying("3", 1, "Main.")).await;

    assert_eq!(sent.unwrap().closes, None);
    let read = mail.check(agent(API), checking("a")).await.unwrap();
    assert_eq!(numbers(&read), [3]);
    let answer = &read.messages[0].message;
    let comes = Comes::Later;
    assert_eq!(answer.kind, Kind::Answer { comes });
    assert_eq!(answer.in_reply_to, Some(message_id(1)));
}

#[tokio::test]
async fn what_closes_a_question_comes_also_where_nothing_else_fits() {
    let mut mail = Mail::with(MailConfig {
        messages_in_a_safehouse: 1,
        ..MailConfig::default()
    });
    mail.send(agent(API), question("1", "tom")).await.unwrap();

    let better = mail.ask_question(agent(API), instead("2", 1, None)).await;
    let taken = mail.settle(agent(API), taking_back("3", 1, None)).await;

    assert!(matches!(better, Err(SendError::SafehouseFull { .. })));
    assert_eq!(taken.unwrap().closes, Some(message_id(1)));
}

#[tokio::test]
async fn a_question_to_a_workspace_is_taken_back_by_whoever_asked_it() {
    let mut mail = Mail::new();
    mail.send(agent(REVIEWER), question("1", "kp/0.19/main"))
        .await
        .unwrap();
    // Whoever asked is the main session of that workspace since.
    let main = "kp/0.19/main".parse().unwrap();
    let mains = &mut mail.addresses.as_mut().unwrap().mains;
    mains.insert(main, REVIEWER.into());

    let taken = mail
        .settle(agent(REVIEWER), taking_back("2", 1, None))
        .await;

    assert_eq!(taken.unwrap().closes, Some(message_id(1)));
}
