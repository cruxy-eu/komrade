//! Mail to show without a daemon: safehouses in the shape of the mockup `docs/specs/hq-v3.html`, with names that are
//! nobody's. Their sessions are those of the fixtures of the inbox.

pub mod asked;

use std::collections::BTreeSet;

use chrono::TimeDelta;
use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_shell::Timestamp;
use komrade_kernel::{Address, MessageId, SafehouseId, WorkspaceAddress};
use komrade_walkie_talkie_api::{
    Advice, Asks, Choice, KeptMessage, Kind, LastMessage, ListedMessages, ListedSafehouse,
    ListedSafehouses, MailText, Message, MyMail, Opener, Scope, Undoing, Waiting, Writer,
};

use crate::MailMessage;

const ME: &str = "dev";
const FAIL_FETCH: &str = "claude@platform/0.19/fail-fetch";
const SPIKE: &str = "claude@platform/0.19/spike";
const BACKUP: &str = "claude@platform/backup-resume";

/// The ID that the fixtures of the inbox give the session at [`FAIL_FETCH`].
const FAIL_FETCH_ID: &str = "e5f6a7b8";

/// The question to me.
const ASKS: &str = "How do we number the records?";

/// What the question to me says next to its words.
fn two_ways() -> Asks {
    let options = [
        (
            "A counter for each partition",
            "The numbers have gaps when a leader changes",
        ),
        (
            "The leader hands out the numbers",
            "No gaps, and one more request for each batch",
        ),
    ];
    let options = options.map(|(answer, leads_to)| Choice {
        answer: MailText::new(answer),
        leads_to: Some(MailText::new(leads_to)),
    });
    Asks {
        options: options.into(),
        advice: Some(Advice::Recommends {
            answer: 1,
            why: MailText::new("Nothing reads the numbers as a count."),
        }),
        undoing: Some(Undoing::CanBeUndone),
        ..Asks::default()
    }
}

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;

/// What is left for me in a safehouse.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftForMe {
    Nothing,
    Unread,
    /// The question that is this many messages from the end, which asks this.
    Answer {
        from_the_end: usize,
        asks: &'static str,
    },
}

struct Talk {
    subject: &'static str,
    left: LeftForMe,
    /// The oldest first, each with its number.
    messages: &'static [Said],
}

struct Said {
    number: u64,
    from: &'static str,
    to: &'static str,
    kind: Kind,
    minutes_ago: i64,
    body: &'static str,
}

const fn said(
    number: u64,
    from: &'static str,
    to: &'static str,
    kind: Kind,
    minutes_ago: i64,
    body: &'static str,
) -> Said {
    Said {
        number,
        from,
        to,
        kind,
        minutes_ago,
        body,
    }
}

/// The newest first.
const TALKS: &[Talk] = &[
    Talk {
        subject: "Offsets: numbering records across partitions",
        left: LeftForMe::Answer {
            from_the_end: 1,
            asks: ASKS,
        },
        messages: &[
            said(
                813,
                SPIKE,
                FAIL_FETCH,
                Kind::Question,
                18,
                "The spec says that records are ordered. Per partition, or across all of them? A counter for each \
                 partition is trivial; one order for all needs the leader to answer every append.",
            ),
            said(
                815,
                FAIL_FETCH,
                SPIKE,
                Kind::Answer,
                16,
                "Per partition for now. Write it so that either works. I ask dev which one we build.",
            ),
            said(
                816,
                FAIL_FETCH,
                ME,
                Kind::Question,
                13,
                "Both branches depend on it. We go on with the parts that do not.",
            ),
            said(
                821,
                SPIKE,
                FAIL_FETCH,
                Kind::Note,
                1,
                "The part that does not depend on it is done: 3 files, with tests.",
            ),
        ],
    },
    Talk {
        subject: "backup-resume: the regression test",
        left: LeftForMe::Unread,
        messages: &[said(
            820,
            BACKUP,
            ME,
            Kind::Note,
            3,
            "The test fails before the fix and passes after it.",
        )],
    },
    Talk {
        subject: "Which broker image do the tests take?",
        left: LeftForMe::Nothing,
        messages: &[
            said(
                817,
                SPIKE,
                FAIL_FETCH,
                Kind::Question,
                12,
                "Two versions are pinned.",
            ),
            said(
                818,
                FAIL_FETCH,
                SPIKE,
                Kind::Answer,
                7,
                "The newer one, which CI pulls already.",
            ),
        ],
    },
    Talk {
        subject: "Brief: let a fetch fail after N records",
        left: LeftForMe::Nothing,
        messages: &[
            said(
                802,
                ME,
                FAIL_FETCH,
                Kind::Note,
                2 * HOUR + 45,
                "A first slice: a consumer that fails once, and a restart. No retention yet.",
            ),
            said(
                803,
                FAIL_FETCH,
                ME,
                Kind::Note,
                2 * HOUR + 31,
                "The broker has a place for this already: a filter that sees each record on its way out.",
            ),
            said(
                804,
                FAIL_FETCH,
                ME,
                Kind::Note,
                2 * HOUR + 30,
                "So a fetch can stop after N records, and the protocol stays as it is. A consumer sees what it sees \
                 when a broker goes away in the middle of an answer, and that is the case that we want to test.",
            ),
            said(
                805,
                FAIL_FETCH,
                ME,
                Kind::Note,
                2 * HOUR + 28,
                "This is all of it:\n\n```rust\nimpl FetchFilter for FailAfter {\n    fn next(&mut self, record: &Record) \
                 -> Result<(), FetchError> {\n        self.seen += 1;\n        (self.seen <= self.records).then_some(()).\
                 ok_or_else(|| FetchError::ConnectionLost { partition: record.partition, offset: record.offset, after: \
                 self.records })\n    }\n}\n```\n\nShall it count for each partition? I take the whole fetch for now.",
            ),
            said(
                806,
                ME,
                FAIL_FETCH,
                Kind::Note,
                2 * HOUR + 12,
                "The whole fetch is good. Leave it off unless a test asks for it.",
            ),
            said(
                807,
                FAIL_FETCH,
                BACKUP,
                Kind::Question,
                HOUR + 30,
                "Your test starts a consumer again. Does it wait until the group is stable, or does it sleep?",
            ),
            said(
                808,
                BACKUP,
                FAIL_FETCH,
                Kind::Answer,
                HOUR + 24,
                "It waits, and gives up after ten seconds.",
            ),
            said(
                809,
                FAIL_FETCH,
                ME,
                Kind::Note,
                45,
                "The first slice works: the consumer fails once, starts again, and reads on from where it was.",
            ),
        ],
    },
    Talk {
        subject: "The check of a backup stopped",
        left: LeftForMe::Nothing,
        messages: &[
            said(
                781,
                BACKUP,
                ME,
                Kind::Escalation,
                4 * DAY,
                "It stopped after 3 tries. The disk is full.",
            ),
            said(
                782,
                ME,
                BACKUP,
                Kind::Note,
                4 * DAY - 20,
                "There is room again.",
            ),
        ],
    },
];

/// The moment the fixtures are as of.
pub fn as_of() -> Timestamp {
    "2026-11-30T14:05:00Z".parse().expect("a moment")
}

/// My mailbox as the first message of a stream, of a run that no daemon has, counted back from `now`.
pub fn mine_at(now: Timestamp) -> MailMessage {
    let mine = TALKS.iter().filter(|it| it.has(is_me));
    let mut safehouses: Vec<_> = mine.map(|it| it.listed(now)).collect();
    safehouses.sort_by(|a, b| a.id.cmp(&b.id));
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: MyMail {
            me: address(ME),
            unread: safehouses.iter().map(|it| it.unread).sum(),
            waits: TALKS.iter().filter_map(|it| it.waiting(now)).collect(),
            went_on: Vec::new(),
            safehouses,
            unreadable: Vec::new(),
        },
    })
}

/// What the daemon lists of `workspace`.
pub fn listed_at(workspace: &WorkspaceAddress, now: Timestamp) -> ListedSafehouses {
    let in_it = |at: &str| match address(at) {
        Address::Name { .. } => false,
        Address::Workspace { workspace: of } | Address::Session { workspace: of, .. } => {
            of == *workspace
        }
    };
    let talks = TALKS.iter().filter(|it| it.has(in_it));
    ListedSafehouses {
        of: address(ME),
        safehouses: talks.map(|it| it.listed(now)).collect(),
        unreadable: Vec::new(),
        more: false,
        workspace_not_known: None,
    }
}

/// The messages of `safehouse`, or none for one that the fixtures do not have.
pub fn messages_at(safehouse: &SafehouseId, now: Timestamp) -> Option<ListedMessages> {
    let talk = TALKS.iter().find(|it| it.id() == *safehouse)?;
    let messages = talk.messages.iter().map(|it| KeptMessage {
        position: it.number,
        message: Some(talk.message(it, now)),
    });
    Some(ListedMessages {
        scope: Scope::Safehouse {
            id: safehouse.clone(),
        },
        address: None,
        after: 0,
        messages: messages.collect(),
        left: 0,
        newest: talk.messages.last().map(|it| it.number),
    })
}

fn is_me(at: &str) -> bool {
    at == ME
}

fn address(at: &str) -> Address {
    at.parse().expect("an address")
}

fn writer(at: &str) -> Writer {
    if is_me(at) {
        Writer::User
    } else {
        Writer::Agent
    }
}

fn message_id(number: u64) -> MessageId {
    format!("msg-7f3a9c-{number}").parse().expect("an ID")
}

impl Said {
    fn sent_at(&self, now: Timestamp) -> Timestamp {
        now - TimeDelta::minutes(self.minutes_ago)
    }
}

impl Talk {
    fn has(&self, is_wanted: impl Fn(&str) -> bool) -> bool {
        let mut messages = self.messages.iter();
        messages.any(|it| is_wanted(it.from) || is_wanted(it.to))
    }

    fn id(&self) -> SafehouseId {
        SafehouseId::opened_by(&message_id(self.messages[0].number))
    }

    /// The question to me, and what it asks.
    fn question(&self) -> Option<(&Said, &'static str)> {
        match self.left {
            LeftForMe::Answer { from_the_end, asks } => {
                let said = self.messages.get(self.messages.len() - 1 - from_the_end)?;
                Some((said, asks))
            }
            LeftForMe::Nothing | LeftForMe::Unread => None,
        }
    }

    fn message(&self, said: &Said, now: Timestamp) -> Message {
        let is_first = said.number == self.messages[0].number;
        let (from, to) = (address(said.from), address(said.to));
        let before = self
            .messages
            .iter()
            .take_while(|it| it.number < said.number);
        let answered = before.last().filter(|_| said.kind == Kind::Answer);
        let asked = self.question().filter(|(it, _)| it.number == said.number);
        let asks = asked.map(|(_, asks)| asks);
        Message {
            id: message_id(said.number),
            safehouse: self.id(),
            kind: said.kind,
            written_by: writer(said.from),
            asked_by: answered.map(|_| to.clone()),
            from,
            to,
            in_reply_to: answered.map(|it| message_id(it.number)),
            instead_of: None,
            subject: asks.or(is_first.then_some(self.subject)).map(MailText::new),
            body: MailText::new(said.body),
            asks: asks.is_some().then(|| Box::new(two_ways())),
            sent_at: said.sent_at(now),
            cut: None,
        }
    }

    fn listed(&self, now: Timestamp) -> ListedSafehouse {
        let (first, last) = (&self.messages[0], &self.messages[self.messages.len() - 1]);
        let with = self.messages.iter().flat_map(|it| [it.from, it.to]);
        let with: BTreeSet<_> = with.map(address).collect();
        ListedSafehouse {
            id: self.id(),
            subject: MailText::new(self.subject),
            opened_by: Opener {
                from: address(first.from),
                written_by: writer(first.from),
            },
            with: with.into_iter().collect(),
            messages: self.messages.len(),
            unread: usize::from(self.left != LeftForMe::Nothing),
            open_question: self.question().map(|(it, _)| message_id(it.number)),
            last_at: last.sent_at(now),
            last: Some(LastMessage::Read {
                kind: last.kind,
                from: address(last.from),
                written_by: writer(last.from),
                text: MailText::new(last.body),
            }),
        }
    }

    fn waiting(&self, now: Timestamp) -> Option<Waiting> {
        let (question, asks) = self.question()?;
        Some(Waiting {
            message: message_id(question.number),
            safehouse: self.id(),
            kind: question.kind,
            from: address(question.from),
            session: Some(FAIL_FETCH_ID.into()),
            subject: Some(MailText::new(asks)),
            body: MailText::new(question.body),
            asks: Some(Box::new(two_ways())),
            instead_of: None,
            sent_at: question.sent_at(now),
            cut: None,
        })
    }
}
