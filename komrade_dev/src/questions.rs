//! What the seeded sessions of `komrade-dev` ask me: one with every part of a question, one that asks in its terminal, one of
//! an agent that works on, and what is in the decision log: a question for each way in which one ends.
//!
//! No agent runs, so nobody takes an answer: a question that was answered stays on the list as that.

use std::time::Duration;

use chrono::{TimeDelta, Utc};
use komrade_kernel::{ItemNumber, QuestionId, TicketKey};
use komrade_questions::{
    Advice, AgentStart, AnsweredWhere, Ask, Asked, Asker, Choice, Facts, Given, How, KeptQuestion,
    OwnWords, Part, PartGiven, Parts, Pick, Question, QuestionRef, QuestionStore,
    QuestionStoreError, QuestionsConfig, Sent, Standing, Undoing,
};

/// Nobody is behind the seeds, so none is ever silent.
pub fn config() -> QuestionsConfig {
    QuestionsConfig {
        silent_for: Duration::MAX,
        mailed_after: Duration::MAX,
        ..QuestionsConfig::default()
    }
}

pub fn seeds() -> Vec<Ask> {
    let login = Part::new(
        "How do people log in?\n\nThe form is there, and what is behind it is not.",
        Some("Login"),
        vec![
            Choice::new(
                "With a passkey",
                Some("No password is kept. Old browsers cannot."),
            ),
            Choice::new(
                "With a password",
                Some("Everybody can, and somebody has to reset them."),
            ),
        ],
        Some(Advice::recommends(1, None)),
        Pick::One,
    );
    let pages = Part::new(
        "Which pages need it?",
        Some("Pages"),
        vec![
            Choice::new("The settings", None),
            Choice::new("The reports", None),
            Choice::new("The start page", None),
        ],
        None,
        Pick::Several,
    );
    let timeout = Part::new(
        "How long may a request take?",
        None,
        vec![
            Choice::new("10 seconds", None),
            Choice::new("30 seconds", None),
        ],
        None,
        Pick::One,
    );
    vec![
        ask(
            "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8",
            ("c3d4e5f6", Some("claude@widgets/auth")),
            vec![login, pages],
            AnsweredWhere::Here,
        ),
        ask(
            "q-8f2k1q9zc4r7t0w3y6a9d2g5j8m1p4s7",
            ("e5f6a7b8", None),
            vec![timeout],
            AnsweredWhere::InItsTerminal,
        ),
        works_on(),
    ]
}

/// As `komrade ask` asks it.
fn works_on() -> Ask {
    let branch = Part::new(
        "Which branch does the fix for the lost lock go on?",
        None,
        vec![
            Choice::new(
                "release/0.19",
                Some("It ships on Friday, and I port it to main after."),
            ),
            Choice::new(
                "main",
                Some("0.19 ships with the bug, and nothing needs a port."),
            ),
        ],
        Some(Advice::recommends(
            1,
            Some("Two customers lost data with it this week."),
        )),
        Pick::One,
    );
    let branch = branch.with_background("The lock is lost when the lease ends during a write.");
    let mut ask = ask(
        "q-2h7n5v0xj4b8e1k6p3s9w2z5c8f1i4l7",
        ("d4e5f6a7", Some("claude@widgets/lock")),
        vec![branch],
        AnsweredWhere::Here,
    );
    ask.asker.standing = Standing::WorksOn;
    ask.ticket = Some(TicketKey::new("SHOP-41").expect("a key"));
    ask.facts = Facts::new(
        Some("the release of 0.19"),
        Some("I put it on main, and go on with the tests."),
        Some(Undoing::CanBeUndone),
    );
    ask
}

fn ask(
    id: &str,
    (session, address): (&str, Option<&str>),
    parts: Vec<Part>,
    answered: AnsweredWhere,
) -> Ask {
    Ask {
        id: QuestionId::new(id).expect("an ID"),
        asker: Asker {
            session: session.into(),
            start: AgentStart::new("seeded"),
            standing: Standing::StandsStill,
            process: None,
            helper: None,
            prompt: None,
            order: 1,
        },
        address: address.map(|it| it.parse().expect("an address")),
        asked: Asked::Choice(Parts::new(parts).expect("a question")),
        facts: Facts::default(),
        code: None,
        asked_at: Utc::now(),
        answered,
        ticket: None,
    }
}

/// How a question of the log ended, with the answer to its one part.
enum Decided {
    FromHere(PartGiven),
    InItsTerminal(Option<PartGiven>),
    WentOn,
    NotKnown,
}

/// Keeps in `store` what was decided over the last days.
pub async fn seed_log(store: &impl QuestionStore) -> Result<(), QuestionStoreError> {
    let yes_or_no = |text: &str| {
        let choices = vec![Choice::new("Yes", None), Choice::new("No", None)];
        Part::new(text, None, choices, None, Pick::One)
    };
    let own_words = Part::new(
        "What is the page called?",
        None,
        Vec::new(),
        None,
        Pick::One,
    );
    let words = PartGiven {
        words: Some(OwnWords::new("Settings, and nothing after it.").expect("words")),
        ..PartGiven::default()
    };
    let no = PartGiven {
        answers: [2].into(),
        ..PartGiven::default()
    };
    let auth = ("c3d4e5f6", Some("claude@widgets/auth"));
    let free = ("e5f6a7b8", None);
    let removed = yes_or_no("Shall the old form go?");
    let moved = yes_or_no("May the reports change their address?");
    let waits = yes_or_no("Is it fine to wait for the other change?");
    let started = yes_or_no("Shall the tests run once more?");
    let log = [
        decided(
            "q-1a2b3c4de5f6g7h8i9j0k1l2m3n4o5p6",
            auth,
            own_words,
            1,
            Decided::FromHere(words),
        ),
        decided(
            "q-2b3c4d5ee5f6g7h8i9j0k1l2m3n4o5p6",
            auth,
            removed,
            3,
            Decided::InItsTerminal(Some(no)),
        ),
        decided(
            "q-3c4d5e6fe5f6g7h8i9j0k1l2m3n4o5p6",
            free,
            moved,
            26,
            Decided::InItsTerminal(None),
        ),
        decided(
            "q-4d5e6f7ge5f6g7h8i9j0k1l2m3n4o5p6",
            auth,
            waits,
            50,
            Decided::WentOn,
        ),
        decided(
            "q-5e6f7g8he5f6g7h8i9j0k1l2m3n4o5p6",
            free,
            started,
            51,
            Decided::NotKnown,
        ),
    ];
    for question in &log {
        store.save(question).await?;
    }
    Ok(())
}

fn decided(
    id: &str,
    asker: (&str, Option<&str>),
    part: Part,
    hours_ago: i64,
    decided: Decided,
) -> KeptQuestion {
    let Ask {
        id,
        asker,
        address,
        asked,
        facts,
        code,
        ..
    } = ask(id, asker, vec![part], AnsweredWhere::Here);
    let Asked::Choice(parts) = &asked;
    let to_it = |given| Given::to(parts, vec![given]).expect("an answer to it");
    let at = Utc::now() - TimeDelta::hours(hours_ago);
    let (sent, how) = match decided {
        Decided::FromHere(given) => (Some(to_it(given)), How::Answered),
        Decided::InItsTerminal(given) => {
            let given = given.map(to_it);
            (None, How::InItsTerminal { given })
        }
        Decided::WentOn => (None, How::WentOn),
        Decided::NotKnown => (None, How::NotKnown),
    };
    let pull_request = address.as_ref().map(|_| QuestionRef::PullRequest {
        repository: "github.com/acme/widgets".parse().expect("a repository"),
        number: ItemNumber::new(11).expect("a number"),
    });
    let question = Question {
        id,
        asker,
        address,
        refs: pull_request.into_iter().collect(),
        asked,
        facts,
        code,
        asked_at: at - TimeDelta::minutes(4),
    };
    let sent = sent.map(|given| Sent { given, at });
    KeptQuestion::new(question, sent, Some((how, at))).expect("a question that ended")
}
