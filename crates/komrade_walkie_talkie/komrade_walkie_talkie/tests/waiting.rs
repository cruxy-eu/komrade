//! Looking for mail, as whoever waits for it does, and checking for an answer alone.

mod common;

use common::{
    API, MAIN, Mail, agent, checking, message_id, note, numbers, replying, taking_back, went_on,
};
use komrade_walkie_talkie::{
    Actor, AddressesError, Arrived, AskQuestion, Asked, CheckError, CheckMail, Question, Sought,
    Then,
};

fn asking(request: &str, to: &str) -> AskQuestion {
    AskQuestion {
        request: common::request_id(request),
        asked: Asked::Somebody {
            to: to.to_owned(),
            within: None,
        },
        question: Question::new("Which base?").unwrap(),
        asks: Box::default(),
    }
}

fn answers_to(question: u64) -> Sought {
    Sought::AnswersTo(message_id(question))
}

fn for_answers(request: &str, question: u64) -> CheckMail {
    CheckMail {
        sought: answers_to(question),
        ..checking(request)
    }
}

#[tokio::test]
async fn looking_for_mail_takes_none_of_it() {
    let mut mail = Mail::new();
    let before = mail.look_for(agent(MAIN), Sought::Unread).await;
    mail.send(agent(API), note("1", "kp/0.19/main", "One"))
        .await
        .unwrap();
    let events = mail.events.len();

    let after = mail.look_for(agent(MAIN), Sought::Unread).await;
    let again = mail.look_for(agent(MAIN), Sought::Unread).await;
    let of_others = mail.look_for(agent(API), Sought::Unread).await;

    assert_eq!(before, Ok(Arrived::NotYet));
    assert_eq!(after, Ok(Arrived::Yes), "it reads that of its workspace");
    assert_eq!(again, after);
    assert_eq!(of_others, Ok(Arrived::NotYet));
    assert_eq!(mail.events.len(), events);
    let checked = mail.check(agent(MAIN), checking("a")).await.unwrap();
    assert_eq!(numbers(&checked), [1]);
    let read = mail.look_for(agent(MAIN), Sought::Unread).await;
    assert_eq!(read, Ok(Arrived::NotYet));
}

#[tokio::test]
async fn whoever_waits_for_an_answer_gets_it_alone_and_the_other_mail_stays_unread() {
    let mut mail = Mail::new();
    mail.ask_question(agent(API), asking("1", "tom"))
        .await
        .unwrap();
    mail.send(agent(MAIN), note("1", API, "Something else"))
        .await
        .unwrap();
    let asked = mail.look_for(agent(API), answers_to(1)).await;
    let early = mail.check(agent(API), for_answers("a", 1)).await.unwrap();
    mail.reply(Actor::Me, replying("1", 1, "main"))
        .await
        .unwrap();

    let answered = mail.look_for(agent(API), answers_to(1)).await;
    let peek = CheckMail {
        then: Then::LeaveUnread,
        ..for_answers("b", 1)
    };
    let peeked = mail.check(agent(API), peek).await.unwrap();
    let checked = mail.check(agent(API), for_answers("a", 1)).await.unwrap();
    let rest = mail.check(agent(API), checking("c")).await.unwrap();

    assert_eq!(asked, Ok(Arrived::NotYet));
    assert_eq!((numbers(&early), early.left), (vec![], 1));
    assert_eq!(answered, Ok(Arrived::Yes));
    assert_eq!((numbers(&peeked), peeked.left), (vec![3], 1));
    assert_eq!((numbers(&checked), checked.left), (vec![3], 1));
    assert_eq!(numbers(&rest), [2]);
}

/// Another command of the same session may have taken the answer while this one waited.
#[tokio::test]
async fn an_answer_that_was_read_meanwhile_is_still_there_for_whoever_waits_for_it() {
    let mut mail = Mail::new();
    mail.ask_question(agent(API), asking("1", "tom"))
        .await
        .unwrap();
    mail.reply(Actor::Me, replying("1", 1, "main"))
        .await
        .unwrap();
    mail.check(agent(API), checking("a")).await.unwrap();
    let events = mail.events.len();

    let looked = mail.look_for(agent(API), answers_to(1)).await;
    let checked = mail.check(agent(API), for_answers("b", 1)).await.unwrap();

    assert_eq!(looked, Ok(Arrived::Yes));
    assert_eq!((numbers(&checked), checked.left), (vec![2], 0));
    assert_eq!(mail.events.len(), events, "it was handed over before");
}

#[tokio::test]
async fn nobody_waits_for_the_answer_to_a_question_that_they_did_not_ask() {
    let mut mail = Mail::new();
    mail.ask_question(agent(API), asking("1", MAIN))
        .await
        .unwrap();
    mail.send(agent(API), note("2", MAIN, "No question"))
        .await
        .unwrap();
    let refused = |question| CheckError::NoSuchQuestion {
        question: message_id(question),
    };

    for (who, question) in [(MAIN, 1), (API, 2), (API, 7)] {
        let looked = mail.look_for(agent(who), answers_to(question)).await;
        let checked = mail.check(agent(who), for_answers("a", question)).await;
        assert_eq!(looked, Err(refused(question)), "{who} {question}");
        assert_eq!(checked, Err(refused(question)), "{who} {question}");
    }
}

#[tokio::test]
async fn mail_that_cannot_be_looked_at_is_never_said_to_be_missing() {
    let mut mail = Mail::new();
    mail.ask_question(agent(API), asking("1", "tom"))
        .await
        .unwrap();
    mail.unreadable = |_| true;

    for sought in [Sought::Unread, answers_to(1)] {
        let looked = mail.look_for(agent(API), sought).await;
        assert!(
            matches!(looked, Err(CheckError::NotReadNow { .. })),
            "{looked:?}"
        );
    }
    mail.addresses = Err(AddressesError {
        reason: "the fleet does not run".to_owned(),
    });
    let mine = mail.look_for(Actor::Me, Sought::Unread).await;
    assert!(
        matches!(mine, Err(CheckError::AddressesNotKnown { .. })),
        "{mine:?}"
    );
}

#[tokio::test]
async fn whoever_waits_for_an_answer_hears_that_none_comes_once_the_question_was_closed() {
    for settles in [taking_back("2", 1, None), went_on("2", 1, "release")] {
        let mut mail = Mail::new();
        let asked = mail.ask_question(agent(API), asking("1", "tom")).await;
        asked.unwrap();
        let before = mail.look_for(agent(API), answers_to(1)).await;
        mail.settle(agent(API), settles).await.unwrap();

        let after = mail.look_for(agent(API), answers_to(1)).await;
        let checked = mail.check(agent(API), for_answers("4", 1)).await;
        mail.reply(Actor::Me, replying("3", 1, "Main."))
            .await
            .unwrap();
        let answered = mail.look_for(agent(API), answers_to(1)).await;

        assert_eq!(before, Ok(Arrived::NotYet));
        let closed = CheckError::NoAnswerComes {
            question: message_id(1),
            by: message_id(2),
        };
        assert_eq!(after, Err(closed.clone()));
        assert_eq!(checked, Err(closed), "nor does a check say that it waits");
        assert_eq!(answered, Ok(Arrived::Yes), "one that comes counts");
    }
}
