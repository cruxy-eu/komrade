//! Questions to show without a daemon, one of each kind, with names that are nobody's. Their sessions are those of the
//! fixtures of the inbox.

use chrono::TimeDelta;
use komrade_hq_shell::Timestamp;
use komrade_kernel::{MessageId, SafehouseId, SessionId};
use komrade_walkie_talkie_api::{
    Advice, Asks, Choice, Kind, MailText, Undoing, Waiting, WentOnWithoutMe,
};

const OPERATIONS: (&str, &str) = ("claude@gadgets/operations", "a1b2c3d4");
const SPIKE: (&str, &str) = ("claude@platform/0.19/spike", "f7a8b9c0");
const BACKUP: (&str, &str) = ("claude@platform/backup-resume", "0099aabb");

/// What waits for my answer, by ID.
pub fn waiting_at(now: Timestamp) -> Vec<Waiting> {
    vec![
        Waiting {
            asks: asks(Asks {
                options: vec![
                    choice("100", "Little memory. A slow client gets everything anew."),
                    choice("1,000", "A client may be some minutes behind."),
                    choice("10,000", "An hour behind, for 40 MB each."),
                    choice("All of them", "Memory grows until the daemon stops."),
                ],
                advice: Some(Advice::Recommends {
                    answer: 2,
                    why: MailText::new("no client was ever more than two minutes behind"),
                }),
                undoing: Some(Undoing::CanBeUndone),
                ..Asks::default()
            }),
            ..question(
                830,
                OPERATIONS,
                "How many changes does the stream keep for a slow client?",
                "A client that is further behind gets everything anew.",
                now - TimeDelta::minutes(9),
            )
        },
        Waiting {
            asks: asks(Asks {
                options: vec![
                    choice(
                        "Yes, marked as deleted",
                        "Whoever reads it sees what was there.",
                    ),
                    choice("No", "Nobody hears of a deleted row."),
                ],
                advice: Some(Advice::NoPreference {
                    why: MailText::new("I cannot tell who reads the export"),
                }),
                holds_up: Some(MailText::new("The branch of the export cannot be merged")),
                ..Asks::default()
            }),
            ..question(
                831,
                SPIKE,
                "Does the export hold deleted rows too?",
                "The table keeps them for thirty days.",
                now - TimeDelta::minutes(7),
            )
        },
        Waiting {
            asks: asks(Asks {
                options: vec![
                    choice("Release it", "It is public within ten minutes."),
                    choice("Wait", "The next one is in two weeks."),
                ],
                advice: Some(Advice::Recommends {
                    answer: 1,
                    why: MailText::new("all 412 tests pass"),
                }),
                undoing: Some(Undoing::Final),
                ..Asks::default()
            }),
            ..question(
                832,
                BACKUP,
                "Release gadgets 0.8.2?",
                "The three changes are merged.",
                now - TimeDelta::minutes(6),
            )
        },
        question(
            833,
            OPERATIONS,
            "What does the search do with parts of words?",
            "I read the code of the index, and I am not sure what it is meant to find.",
            now - TimeDelta::minutes(5),
        ),
        Waiting {
            kind: Kind::Escalation,
            ..question(
                834,
                BACKUP,
                "The disk of the test machine is full",
                "I cannot free it: what is on it is not mine.",
                now - TimeDelta::minutes(4),
            )
        },
    ]
}

/// The questions whose agent went on without me, by the ID of what says so.
pub fn went_on_at(now: Timestamp) -> Vec<WentOnWithoutMe> {
    vec![WentOnWithoutMe {
        message: message(836),
        with: MailText::new("The start says which port is taken, and ends."),
        took: Some(1),
        sent_at: now - TimeDelta::minutes(2),
        question: Waiting {
            asks: asks(Asks {
                options: vec![
                    choice("End the start", "I see at once that something is wrong."),
                    choice(
                        "Take the next port",
                        "It starts, at an address nobody expects.",
                    ),
                ],
                undoing: Some(Undoing::CanBeUndone),
                ..Asks::default()
            }),
            ..question(
                829,
                SPIKE,
                "What does the start do when its port is taken?",
                "",
                now - TimeDelta::minutes(40),
            )
        },
    }]
}

fn question(
    number: u64,
    (from, session): (&str, &str),
    subject: &str,
    body: &str,
    sent_at: Timestamp,
) -> Waiting {
    Waiting {
        message: message(number),
        safehouse: safehouse(number),
        kind: Kind::Question,
        from: from.parse().expect("the fixture is an address"),
        session: Some(SessionId::from(session)),
        subject: Some(MailText::new(subject)),
        body: MailText::new(body),
        asks: None,
        instead_of: None,
        sent_at,
        cut: None,
    }
}

fn asks(asks: Asks) -> Option<Box<Asks>> {
    Some(Box::new(asks))
}

fn choice(answer: &str, leads_to: &str) -> Choice {
    Choice {
        answer: MailText::new(answer),
        leads_to: Some(MailText::new(leads_to)),
    }
}

fn message(number: u64) -> MessageId {
    let id = format!("msg-7f3a9c-{number}");
    id.parse().expect("the fixture is an ID")
}

fn safehouse(number: u64) -> SafehouseId {
    let id = format!("sh-7f3a9c-{number}");
    id.parse().expect("the fixture is an ID")
}
