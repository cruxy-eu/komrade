//! Questions to show without a daemon, of each kind, with names that are nobody's.

use chrono::{NaiveTime, TimeDelta};
use komrade_hq_shell::{PullRequestRef, Timestamp};
use komrade_kernel::SessionId;

use crate::question::{
    Advice, AnsweredWhere, Asked, Asker, Choice, DecidedQuestion, Ended, Facts, How, ItemId,
    OpenQuestion, Part, Pick, Question, Reference, Standing, Undoing,
};
use komrade_kernel::QuestionId;
use komrade_questions_api::{PartGiven, QuestionText};

/// The ID of the question that the fixtures and the tests call `name`, in small letters and digits.
pub fn id_of(name: &str) -> QuestionId {
    let id = format!("q-{name:0<32}");
    QuestionId::new(&id).expect("the fixture is a name of small letters and digits")
}

/// The questions that are open, the one that was asked first at the end.
pub fn open_at(now: Timestamp) -> Vec<OpenQuestion> {
    let minutes = |minutes| now - TimeDelta::minutes(minutes);
    vec![
        open(
            question(
                "disk",
                "claude@gadgets/nightly",
                "d0d1d2d3",
                Asked::Alarm {
                    title: text("The disk of the test machine is full"),
                    more: Some(text("I cannot free it: what is on it is not mine.")),
                },
                minutes(3),
            ),
            minutes(3),
        ),
        open(
            question(
                "search",
                "claude@gadgets/search",
                "c0c1c2c3",
                choice(Part {
                    more: Some(text(
                        "I read the code of the index, and I am not sure what it is meant to find.",
                    )),
                    ..part("Should the search find parts of a word?", vec![])
                }),
                minutes(6),
            ),
            minutes(6),
        ),
        open(
            Question {
                id: ItemId::Terminal {
                    session: SessionId::from("f7a8b9c0"),
                    helper: None,
                },
                ..question(
                    "",
                    "claude@gadgets/links",
                    "f7a8b9c0",
                    Asked::Permission {
                        wants: Some(text("curl -sSfI https://docs.example.com/guide")),
                    },
                    minutes(8),
                )
            },
            minutes(8),
        ),
        open(
            question(
                "plan",
                "claude@gadgets/import",
                "b0b1b2b3",
                Asked::Plan {
                    title: text("Read a large file in parts"),
                    plan: text(
                        "1. Read the file in parts of 4 MB, and keep the rest of a line for the next one.\n\
                         2. Count the lines while reading, so that an error names its line.\n\
                         3. Leave the small files as they are.",
                    ),
                },
                minutes(11),
            ),
            minutes(11),
        ),
        open(
            Question {
                facts: Facts {
                    undoing: Some(Undoing::Final),
                    ..Facts::default()
                },
                ..question(
                    "release",
                    "claude@gizmos/yuri",
                    "a0a1a2a3",
                    choice(Part {
                        more: Some(text("The three changes are merged.")),
                        advice: recommends(1, "all 412 tests pass."),
                        ..part(
                            "Release gizmos 0.8.2?",
                            vec![
                                ("Release it", "It is public within ten minutes."),
                                ("Wait", "The next one is in two weeks."),
                            ],
                        )
                    }),
                    minutes(14),
                )
            },
            minutes(14),
        ),
        open(
            question(
                "backup",
                "claude@platform/backup-resume",
                "0099aabb",
                choice(Part {
                    advice: recommends(2, "a start that fails is seen at once."),
                    ..part(
                        "Where does a backup go on after the machine slept?",
                        vec![
                            ("At the last file", "It reads up to 2 GB again."),
                            (
                                "At the last part",
                                "It keeps a list of the parts, for each backup.",
                            ),
                            (
                                "From the beginning",
                                "Nothing is kept, and it takes the longest.",
                            ),
                        ],
                    )
                }),
                minutes(19),
            ),
            minutes(19),
        ),
        open(
            question(
                "login",
                "claude@gadgets/login",
                "a7a8a9b0",
                Asked::Choice {
                    parts: vec![
                        Part {
                            title: Some(text("Login")),
                            advice: recommends(1, "no password is kept then."),
                            ..part(
                                "How do people log in?",
                                vec![
                                    ("With a passkey", "Old browsers cannot."),
                                    ("With a password", "Somebody has to reset them."),
                                ],
                            )
                        },
                        Part {
                            title: Some(text("Pages")),
                            pick: Pick::Several,
                            ..part(
                                "Which pages need it?",
                                vec![
                                    ("The settings", ""),
                                    ("The reports", ""),
                                    ("The start page", ""),
                                ],
                            )
                        },
                        Part {
                            title: Some(text("Time")),
                            ..part(
                                "How long does a login last?",
                                vec![("A day", ""), ("A month", "")],
                            )
                        },
                    ],
                },
                minutes(22),
            ),
            minutes(22),
        ),
        open(
            Question {
                facts: Facts {
                    holds_up: Some(text("The branch of the export cannot be merged")),
                    ..Facts::default()
                },
                ..question(
                    "export",
                    "claude@gadgets/export",
                    "e0e1e2e3",
                    choice(Part {
                        more: Some(text("The table keeps them for thirty days.")),
                        advice: Some(Advice::Nothing {
                            why: text("I cannot tell who reads the export."),
                        }),
                        ..part(
                            "Does the export hold deleted rows too?",
                            vec![
                                (
                                    "Yes, marked as deleted",
                                    "Whoever reads it sees what was there.",
                                ),
                                ("No", "Nobody hears of a deleted row."),
                            ],
                        )
                    }),
                    minutes(26),
                )
            },
            minutes(26),
        ),
        open(
            Question {
                facts: Facts {
                    holds_up: Some(text("#108 cannot be merged")),
                    without_an_answer: Some(text("It goes on waiting.")),
                    undoing: Some(Undoing::CanBeUndone),
                },
                references: vec![pull_request("acme/gadgets", 108), ticket("SHOP-41")],
                ..question(
                    "orders",
                    "claude@gadgets/store",
                    "a1b2c3d4",
                    choice(Part {
                        more: Some(text(
                            "The change is written for one table. Another choice after a release means moving every \
                             order.",
                        )),
                        advice: recommends(
                            1,
                            "the largest shop has 40,000 orders, and one table holds that easily.",
                        ),
                        ..part(
                            "One table for the orders of all shops, or one table for each shop?",
                            vec![
                                (
                                    "One table for all",
                                    "Every query names the shop. One migration at a time.",
                                ),
                                (
                                    "One table for each shop",
                                    "A shop leaves by dropping its table. 240 tables, and 240 migrations each time.",
                                ),
                            ],
                        )
                    }),
                    minutes(38),
                )
            },
            minutes(38),
        ),
    ]
}

/// What is decided, the newest first.
pub fn decided_at(now: Timestamp) -> Vec<DecidedQuestion> {
    let at = |days: i64, hour: u32, minute: u32| {
        let day = now.date_naive() - TimeDelta::days(days);
        let time = NaiveTime::from_hms_opt(hour, minute, 0).unwrap_or_default();
        day.and_time(time).and_utc()
    };
    let took = |answer: usize| How::AnsweredHere {
        given: vec![PartGiven {
            answers: [answer].into(),
            words: None,
        }],
    };
    let past = |id, title, answers: Vec<(&str, &str)>, how, at| DecidedQuestion {
        question: question(
            id,
            "claude@gadgets/stream",
            "a1b2c3d4",
            choice(part(title, answers)),
            at - TimeDelta::minutes(12),
        ),
        ended: Ended {
            how,
            sent: None,
            at,
        },
    };
    vec![
        past(
            "missed",
            "Does a client that lost its connection get what it missed?",
            vec![
                ("Yes, the last 1,000 changes", "It keeps them in memory."),
                (
                    "No, everything anew",
                    "It is slower, and there is less to go wrong.",
                ),
            ],
            took(1),
            at(0, 7, 52),
        ),
        past(
            "format",
            "Which format should the export have first?",
            vec![
                ("CSV", "Everybody reads it."),
                ("Parquet", "It is a tenth of the size."),
            ],
            How::AnsweredInItsTerminal {
                given: Some(vec![PartGiven {
                    answers: [1].into(),
                    words: None,
                }]),
            },
            at(0, 6, 15),
        ),
        past(
            "branches",
            "Delete the 14 branches that are merged?",
            vec![("Delete them", "Each is in main."), ("Leave them", "")],
            How::AnsweredHere {
                given: vec![PartGiven {
                    answers: [1].into(),
                    words: Some(text("But leave those of the last week.")),
                }],
            },
            at(0, 5, 40),
        ),
        past(
            "failures",
            "After how many failures does a fetch give up?",
            vec![("5", "It takes a minute."), ("20", "It takes ten minutes.")],
            How::WentOn {
                with: Some(text("5, as the other fetches do.")),
            },
            at(1, 16, 31),
        ),
        past(
            "name",
            "What is an order without a shop called?",
            vec![],
            How::AnsweredHere {
                given: vec![PartGiven {
                    answers: [].into(),
                    words: Some(text("A stray order.")),
                }],
            },
            at(1, 14, 8),
        ),
        past(
            "examples",
            "Do the examples use the new names already?",
            vec![("Yes", ""), ("No", "")],
            How::AnsweredInItsTerminal { given: None },
            at(4, 17, 20),
        ),
    ]
}

fn open(question: Question, stands_still: Timestamp) -> OpenQuestion {
    OpenQuestion {
        question,
        standing: Standing::StandsStill {
            since: stands_still,
        },
        answered: AnsweredWhere::Here,
        sent: None,
        waits_for_me: true,
    }
}

fn question(id: &str, asker: &str, session: &str, asked: Asked, asked_at: Timestamp) -> Question {
    Question {
        id: ItemId::Question(id_of(id)),
        asker: Asker {
            session: SessionId::from(session),
            address: asker.parse().ok(),
        },
        asked,
        references: Vec::new(),
        facts: Facts::default(),
        asked_at,
    }
}

fn choice(part: Part) -> Asked {
    Asked::Choice { parts: vec![part] }
}

fn part(asks: &str, choices: Vec<(&str, &str)>) -> Part {
    let choices = choices.into_iter().map(|(answer, leads_to)| Choice {
        answer: text(answer),
        leads_to: (!leads_to.is_empty()).then(|| text(leads_to)),
    });
    Part {
        title: None,
        text: text(asks),
        more: None,
        choices: choices.collect(),
        advice: None,
        pick: Pick::One,
        is_cut: false,
    }
}

fn recommends(answer: usize, why: &str) -> Option<Advice> {
    Some(Advice::Recommends {
        answer,
        why: Some(text(why)),
    })
}

fn ticket(key: &str) -> Reference {
    Reference::Ticket(key.parse().expect("the fixture is a ticket"))
}

fn pull_request(repository: &str, number: u64) -> Reference {
    let link = format!("github.com/{repository}");
    let repository = link.parse().expect("the fixture is a repository");
    Reference::PullRequest(PullRequestRef { repository, number })
}

fn text(says: &str) -> QuestionText {
    QuestionText::new(says)
}
