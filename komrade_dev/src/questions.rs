//! What the seeded sessions of `komrade-dev` ask me: one with every part of a question, and one that asks in its terminal.
//!
//! No agent runs, so nobody takes an answer: a question that was answered stays on the list as that.

use std::time::Duration;

use chrono::Utc;
use komrade_kernel::QuestionKey;
use komrade_questions::{
    Advice, AgentStart, AnsweredWhere, Ask, Asked, Asker, Choice, Part, Parts, Pick,
    QuestionsConfig,
};

/// Nobody is behind the seeds, so none is ever silent.
pub fn config() -> QuestionsConfig {
    QuestionsConfig {
        silent_for: Duration::MAX,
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
        Some(Advice::Recommends { answer: 1 }),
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
    ]
}

fn ask(
    key: &str,
    (session, address): (&str, Option<&str>),
    parts: Vec<Part>,
    answered: AnsweredWhere,
) -> Ask {
    Ask {
        key: QuestionKey::new(key).expect("a key"),
        asker: Asker {
            session: session.into(),
            start: AgentStart::new("seeded"),
            process: None,
            helper: None,
            prompt: None,
            order: 1,
        },
        address: address.map(|it| it.parse().expect("an address")),
        asked: Asked::Choice(Parts::new(parts).expect("a question")),
        asked_at: Utc::now(),
        answered,
    }
}
