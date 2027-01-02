//! Mail to show without a daemon: safehouses in the shape of the mockup `docs/specs/hq-v3.html`, with names that are
//! nobody's. Their sessions are those of the fixtures of the inbox.

use std::collections::BTreeSet;

use chrono::TimeDelta;
use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_shell::Timestamp;
use komrade_kernel::{Address, MessageId, SafehouseId, WorkspaceAddress};
use komrade_walkie_talkie_api::{
    KeptMessage, Kind, LastMessage, ListedMessages, ListedSafehouse, ListedSafehouses, MailText,
    Message, MyMail, Opener, RepliedTo, Scope, Writer,
};

use crate::MailMessage;

const ME: &str = "dev";
const FAIL_FETCH: &str = "claude@platform/0.19/fail-fetch";
const SPIKE: &str = "claude@platform/0.19/spike";
const BACKUP: &str = "claude@platform/backup-resume";

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;

/// What a message is.
#[derive(Clone, Copy)]
enum Says {
    Note,
    /// It replies to the one before it.
    Reply,
    /// It has a subject of its own, so it replies to none.
    About(&'static str),
}

/// Whether the last message to me in a safehouse is unread.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftForMe {
    Nothing,
    Unread,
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
    says: Says,
    minutes_ago: i64,
    body: &'static str,
}

const fn said(
    number: u64,
    from: &'static str,
    to: &'static str,
    says: Says,
    minutes_ago: i64,
    body: &'static str,
) -> Said {
    Said {
        number,
        from,
        to,
        says,
        minutes_ago,
        body,
    }
}

/// The newest first.
const TALKS: &[Talk] = &[
    Talk {
        subject: "Offsets: numbering records across partitions",
        left: LeftForMe::Unread,
        messages: &[
            said(
                813,
                SPIKE,
                FAIL_FETCH,
                Says::Note,
                18,
                "The spec says that records are ordered. Per partition, or across all of them? A counter for each \
                 partition is trivial; one order for all needs the leader to answer every append.",
            ),
            said(
                815,
                FAIL_FETCH,
                SPIKE,
                Says::Reply,
                16,
                "Per partition for now. Write it so that either works. I ask dev which one we build.",
            ),
            said(
                816,
                FAIL_FETCH,
                ME,
                Says::About("How do we number the records?"),
                13,
                "Both branches depend on it. We go on with the parts that do not.",
            ),
            said(
                821,
                SPIKE,
                FAIL_FETCH,
                Says::Note,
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
            Says::Note,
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
                Says::Note,
                12,
                "Two versions are pinned.",
            ),
            said(
                818,
                FAIL_FETCH,
                SPIKE,
                Says::Reply,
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
                Says::Note,
                2 * HOUR + 45,
                "A first slice: a consumer that fails once, and a restart. No retention yet.",
            ),
            said(
                803,
                FAIL_FETCH,
                ME,
                Says::Note,
                2 * HOUR + 31,
                "The broker has a place for this already: a filter that sees each record on its way out.",
            ),
            said(
                804,
                FAIL_FETCH,
                ME,
                Says::Note,
                2 * HOUR + 30,
                "So a fetch can stop after N records, and the protocol stays as it is. A consumer sees what it sees \
                 when a broker goes away in the middle of an answer, and that is the case that we want to test.",
            ),
            said(
                805,
                FAIL_FETCH,
                ME,
                Says::Note,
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
                Says::Note,
                2 * HOUR + 12,
                "The whole fetch is good. Leave it off unless a test asks for it.",
            ),
            said(
                807,
                FAIL_FETCH,
                BACKUP,
                Says::Note,
                HOUR + 30,
                "Your test starts a consumer again. Does it wait until the group is stable, or does it sleep?",
            ),
            said(
                808,
                BACKUP,
                FAIL_FETCH,
                Says::Reply,
                HOUR + 24,
                "It waits, and gives up after ten seconds.",
            ),
            said(
                809,
                FAIL_FETCH,
                ME,
                Says::Note,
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
                Says::Note,
                4 * DAY,
                "It stopped after 3 tries. The disk is full.",
            ),
            said(
                782,
                ME,
                BACKUP,
                Says::Reply,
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
    listed_of(|it| it.has(in_it), now)
}

fn listed_of(is_wanted: impl Fn(&Talk) -> bool, now: Timestamp) -> ListedSafehouses {
    let talks = TALKS.iter().filter(|it| is_wanted(it));
    ListedSafehouses {
        of: address(ME),
        safehouses: talks.map(|it| it.listed(now)).collect(),
        unreadable: Vec::new(),
        more: false,
        workspace_not_known: None,
    }
}

/// What the daemon says when it is asked for `safehouse`.
pub fn found_at(safehouse: &SafehouseId, now: Timestamp) -> ListedSafehouses {
    listed_of(|it| it.id() == *safehouse, now)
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

    fn message(&self, said: &Said, now: Timestamp) -> Message {
        let mut before = self.messages.iter();
        let before = before.rfind(|it| it.number < said.number);
        let (subject, in_reply_to) = match said.says {
            Says::Note if before.is_none() => (Some(self.subject), None),
            Says::Note => (None, None),
            Says::Reply => (None, before),
            Says::About(subject) => (Some(subject), None),
        };
        Message {
            id: message_id(said.number),
            safehouse: self.id(),
            kind: Kind::Note,
            written_by: writer(said.from),
            from: address(said.from),
            to: address(said.to),
            in_reply_to: in_reply_to.map(|it| RepliedTo {
                message: message_id(it.number),
                from: address(it.from),
            }),
            subject: subject.map(MailText::new),
            body: MailText::new(said.body),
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
            last_at: last.sent_at(now),
            last: Some(LastMessage::Read {
                kind: Kind::Note,
                from: address(last.from),
                written_by: writer(last.from),
                text: MailText::new(last.body),
            }),
        }
    }
}
