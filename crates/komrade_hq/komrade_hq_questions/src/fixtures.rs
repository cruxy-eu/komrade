//! Questions to show without a daemon, of each kind, with names that are nobody's.

use chrono::{NaiveTime, TimeDelta};
use komrade_hq_shell::{Connection, PullRequestRef, Timestamp};
use komrade_kernel::SessionId;

use crate::answers::Stands;
use crate::code::CodeSaid;
use crate::log::LogSaid;
use crate::question::{
    Advice, AnsweredWhere, Asked, Asker, Choice, Facts, How, ItemId, OpenQuestion, Part, Pick,
    Question, Reference, Sent, Standing, Undoing,
};
use crate::said::QuestionsMessage;
use crate::state::QuestionsInput;
use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_kernel::QuestionId;
use komrade_questions_api as api;
use komrade_questions_api::{
    CodeFrom, CodeLines, CodePiece, CodePlace, CodeShown, Keeping, LogPage, OpenQuestions, Over,
    PartGiven, QuestionText, ReadLog, UnreadableQuestion,
};

/// The ID of the question that the fixtures and the tests call `name`, in small letters and digits.
pub fn id_of(name: &str) -> QuestionId {
    let id = format!("q-{name:0<32}");
    QuestionId::new(&id).expect("the fixture is a name of small letters and digits")
}

/// The stream of the questions is open, and said something at `now`.
pub fn live_at(now: Timestamp) -> QuestionsInput {
    QuestionsInput::Stands(Stands {
        connection: Connection::Live,
        live_at: Some(now),
    })
}

/// The questions that are open, the one that was asked first at the end.
pub fn open_at(now: Timestamp) -> Vec<OpenQuestion> {
    let minutes = |minutes| now - TimeDelta::minutes(minutes);
    let mut can_wait = open(
        question(
            "metrics",
            "claude@gadgets/metrics",
            "f0f1f2f3",
            choice(Part {
                advice: recommends(2, "nothing else uses it."),
                ..part(
                    "Which port do the metrics use?",
                    vec![
                        (
                            "9100",
                            "The usual one. Taken on the build machine, so it is read there:\n\n\
                             ```rust\n\
                             let port = env::var(\"METRICS_PORT\").ok()\
                             .and_then(|it| it.parse().ok()).unwrap_or(9100);\n\
                             metrics::serve((Ipv4Addr::LOCALHOST, port))?;\n\
                             ```",
                        ),
                        (
                            "9464",
                            "[Free](https://example.com/ports) on **every** machine:\n\n\
                             ```rust\n\
                             metrics::serve((Ipv4Addr::LOCALHOST, 9464))?;\n\
                             ```",
                        ),
                    ],
                )
            }),
            minutes(52),
        ),
        minutes(52),
    );
    can_wait.standing = Standing::WorksOn;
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
                        wants: Some(text(
                            "[outside the sandbox] cd site\n\
                             for page in guide install release-notes; do\n  \
                               curl -sSfI \"https://docs.example.com/$page\" | head -n 1\n\
                             done\n\
                             rm -rf target/links",
                        )),
                    },
                    minutes(8),
                )
            },
            minutes(8),
        ),
        OpenQuestion::from(&not_woken(minutes(9))),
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
            Question {
                code: code(),
                ..question(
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
                )
            },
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
        can_wait,
    ]
}

/// An agent that could not be woken for its mail, as the daemon says it.
fn not_woken(since: Timestamp) -> api::InTerminal {
    api::InTerminal {
        asker: api::Asker {
            session: SessionId::from("b7b8b9c0"),
            address: "claude@gadgets/reports".parse().ok(),
            helper: None,
        },
        on: api::StandsStillOn::Mail,
        wants: None,
        since,
    }
}

/// What came of reading the decision log: what ended in each way, in two parts.
pub fn log_at(now: Timestamp, read: &ReadLog) -> LogSaid {
    let mut first = decided_at(now);
    let rest = first.split_off(first.len() - 2);
    let older = first.last().map(|it| it.question.id.clone());
    match &read.before {
        None => LogSaid::Page(LogPage {
            questions: first,
            older,
            ..LogPage::default()
        }),
        before if *before == older => LogSaid::Page(LogPage {
            questions: rest,
            ..LogPage::default()
        }),
        Some(_) => LogSaid::NotInIt,
    }
}

/// The same of a log that has one it cannot read, and of which the older part cannot be read at all.
pub fn damaged_log_at(now: Timestamp, read: &ReadLog) -> LogSaid {
    match log_at(now, read) {
        LogSaid::Page(page) if read.before.is_none() => LogSaid::Page(LogPage {
            unreadable: vec![UnreadableQuestion {
                id: id_of("damaged"),
                reason: "it is damaged".to_owned(),
            }],
            ..page
        }),
        LogSaid::Page(_) => LogSaid::NotRead {
            reason: "the disk does not answer".to_owned(),
        },
        said => said,
    }
}

/// A daemon that does not keep what I decide now, with the questions of [`open_at`] that it takes an answer to.
pub fn not_kept(now: Timestamp) -> QuestionsMessage {
    let questions = open_at(now).into_iter().filter_map(as_the_daemon_says);
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: OpenQuestions {
            questions: questions.collect(),
            terminals: api::Terminals::Known,
            keeping: Keeping::NotKept {
                reason: "the disk is full".to_owned(),
            },
            ..OpenQuestions::default()
        },
    })
}

fn as_the_daemon_says(open: OpenQuestion) -> Option<api::OpenQuestion> {
    let question = open.question;
    let (ItemId::Question(id), Asked::Choice { parts }) = (question.id, question.asked) else {
        return None;
    };
    let parts = parts.into_iter().map(|it| api::Part {
        text: it.text,
        title: it.title,
        background: it.more,
        choices: it.choices,
        advice: it.advice,
        pick: it.pick,
        is_cut: it.is_cut,
    });
    Some(api::OpenQuestion {
        question: api::Question {
            id,
            asker: api::Asker {
                session: question.asker.session,
                address: question.asker.address,
                helper: None,
            },
            refs: Vec::new(),
            standing: match open.standing {
                Standing::StandsStill { .. } => api::Standing::StandsStill,
                Standing::WorksOn => api::Standing::WorksOn,
                Standing::NotKnown => api::Standing::Unknown,
            },
            asked: api::Asked::Choice {
                parts: parts.collect(),
            },
            facts: question.facts,
            code: question.code,
            asked_at: question.asked_at,
        },
        sent: open.sent,
        answered: open.answered,
    })
}

/// What is decided, the newest first.
fn decided_at(now: Timestamp) -> Vec<Over> {
    let at = |days: i64, hour: u32, minute: u32| {
        let day = now.date_naive() - TimeDelta::days(days);
        let time = NaiveTime::from_hms_opt(hour, minute, 0).unwrap_or_default();
        day.and_time(time).and_utc()
    };
    let part = |answers: &[usize], words: Option<&str>| PartGiven {
        answers: answers.iter().copied().collect(),
        words: words.map(text),
    };
    let asked = |id, asker: &str, asks, choices: &[(&str, &str)], how, at: Timestamp| Over {
        changes: Vec::new(),
        question: api::Question {
            id: id_of(id),
            asker: api::Asker {
                session: SessionId::from("a1b2c3d4"),
                address: asker.parse().ok(),
                helper: None,
            },
            refs: Vec::new(),
            standing: api::Standing::StandsStill,
            asked: api::Asked::Choice {
                parts: vec![asked_part(asks, choices)],
            },
            facts: Facts::default(),
            code: vec![],
            asked_at: at - TimeDelta::minutes(12),
        },
        sent: None,
        how,
        at,
    };
    let answered = |given, over: Over| Over {
        sent: Some(Sent { given, at: over.at }),
        ..over
    };
    let mut missed = answered(
        vec![part(&[1], None)],
        asked(
            "missed",
            "claude@gadgets/stream",
            "Does a client that lost its connection get what it missed?",
            &[
                ("Yes, the last 1,000 changes", "It keeps them in memory."),
                (
                    "No, everything anew",
                    "It is slower, and there is less to go wrong.",
                ),
            ],
            How::Answered,
            at(0, 7, 52),
        ),
    );
    missed.question.facts.holds_up = Some(text("#104 cannot be merged"));
    missed.question.code = code();
    for piece in &mut missed.question.code {
        if let CodeLines::Here { text, .. } = &piece.lines {
            let count = text.len();
            piece.lines = CodeLines::LeftOut { count };
        }
    }
    // Its session is in a workspace, so it can be told of another answer.
    missed.question.asker.session = SessionId::from("e5f6a7b8");
    missed.changes = vec![api::Change {
        sent: Sent {
            given: vec![part(&[2], None)],
            at: at(0, 8, 3),
        },
        reached: api::Reached::ItsSession,
    }];
    let mut format = asked(
        "format",
        "claude@gadgets/export",
        "Which format should the export have first?",
        &[
            ("CSV", "Everybody reads it."),
            ("Parquet", "It is a tenth of the size."),
        ],
        How::InItsTerminal {
            given: Some(vec![part(&[1], None), part(&[1, 2], None)]),
        },
        at(0, 6, 15),
    );
    if let api::Asked::Choice { parts } = &mut format.question.asked {
        parts.push(api::Part {
            pick: Pick::Several,
            ..asked_part(
                "Which columns does it have?",
                &[("Number", ""), ("Total", ""), ("Shop", "")],
            )
        });
    }
    let mut branches = answered(
        vec![part(&[1], Some("But leave those of the last week."))],
        asked(
            "branches",
            "claude@gizmos/yuri",
            "Delete the 14 branches that are merged?",
            &[("Delete them", "Each is in main."), ("Leave them", "")],
            How::Answered,
            at(0, 5, 40),
        ),
    );
    branches.question.facts.undoing = Some(Undoing::Final);
    vec![
        missed,
        format,
        branches,
        asked(
            "failures",
            "claude@gadgets/fetch",
            "After how many failures does a fetch give up?",
            &[("5", "It takes a minute."), ("20", "It takes ten minutes.")],
            How::WentOn,
            at(1, 16, 31),
        ),
        answered(
            vec![part(&[], Some("A stray order."))],
            asked(
                "name",
                "claude@gadgets/store",
                "What is an order without a shop called?",
                &[],
                How::Answered,
                at(1, 14, 8),
            ),
        ),
        asked(
            "examples",
            "claude@platform/guide",
            "Do the examples use the new names already?",
            &[("Yes", ""), ("No", "")],
            How::InItsTerminal { given: None },
            at(1, 13, 20),
        ),
        asked(
            "retries",
            "claude@gadgets/fetch",
            "Does a retry count as a call of its own?",
            &[("Yes", ""), ("No", "")],
            How::NotKnown,
            at(1, 11, 5),
        ),
        asked(
            "cache",
            "claude@gadgets/search",
            "Is the index kept between two runs?",
            &[("Yes", "It starts at once."), ("No", "It is never stale.")],
            How::AskerGone,
            at(4, 17, 20),
        ),
        answered(
            vec![part(&[2], None)],
            asked(
                "colours",
                "claude@platform/guide",
                "Are the pictures of the guide light or dark?",
                &[("Light", ""), ("Dark", "")],
                How::AskerGone,
                at(4, 9, 2),
            ),
        ),
    ]
}

/// What comes of reading the code of `question`, which the log tells without its lines.
pub fn code_of(question: &QuestionId) -> CodeSaid {
    match *question == id_of("missed") {
        true => CodeSaid::Code(code()),
        false => CodeSaid::NotRead {
            reason: "there is no such question".to_owned(),
        },
    }
}

/// Lines of a commit, more than are shown at first, and lines that no commit has.
fn code() -> Vec<CodePiece> {
    const PARTS: &str = "\
/// Goes on with the backup that `kept` says was begun.
fn go_on(kept: &Kept, files: &[File]) -> Result<Start, StartError> {
    let Some(last) = kept.last_file() else {
        return Ok(Start::FromTheBeginning);
    };
    let place = files.iter().position(|file| file.path == last.path);
    match place {
        // What changed since is read again, from its first byte to the last one, and so is everything that comes after it in the order of the names.
        Some(place) if files[place].changed_at > last.read_at => Ok(Start::At(place)),
        Some(place) => Ok(Start::At(place + 1)),
        None => Err(StartError::IsGone {
            path: last.path.clone(),
        }),
    }
}

/// How much of a file is read at once.
const PART: usize = 4 * 1024 * 1024;

fn parts_of(file: &File) -> usize {
    file.bytes.div_ceil(PART)
}";
    const KEPT: &str = "\
[backup]
keeps = \"files\"";
    let piece = |path: &str, from, first: u32, text: &str, shown| CodePiece {
        place: CodePlace {
            repository: "github.com/acme/platform".parse().ok(),
            path: path.to_owned(),
            from,
            first: first.try_into().expect("the fixture counts from 1"),
        },
        lines: CodeLines::Here {
            text: text.lines().map(QuestionText::new).collect(),
            shown,
        },
    };
    let commit = "4f2c1e9a0b3d5c7e9f1a2b4c6d8e0f1a3b5c7d9e".parse();
    let commit = commit.expect("the fixture is a commit");
    vec![
        piece(
            "crates/backup/src/start.rs",
            CodeFrom::Commit { commit },
            88,
            PARTS,
            CodeShown::AsRead,
        ),
        piece(
            "backup.toml",
            CodeFrom::NotCommitted,
            7,
            KEPT,
            CodeShown::Cleaned,
        ),
    ]
}

fn asked_part(asks: &str, choices: &[(&str, &str)]) -> api::Part {
    let part = part(asks, choices.to_vec());
    api::Part {
        text: part.text,
        title: None,
        background: None,
        choices: part.choices,
        advice: None,
        pick: part.pick,
        is_cut: false,
    }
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
        code: Vec::new(),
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
