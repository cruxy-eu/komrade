//! A journal to show without a daemon. Every name in it is made up. Its workspaces, their sessions and its change are
//! those of the fixtures of the inbox.

use std::cmp::Reverse;
use std::num::NonZeroU64;

use chrono::TimeDelta;
use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_shell::Timestamp;
use komrade_journal_api::{
    Actor, AgentStatus, AskOutcome, AskedBecause, Budget, Class, Entry, ForgeQuestion, Head,
    Keeping, Kind, MessageKind, Points, PullRequestBecame, RepliesTo, Subject, Tail, Verdict,
    WaitsFor,
};
use komrade_kernel::{BranchName, CommitId, ItemNumber, MessageId};

use crate::state::JournalMessage;

const FAIL_FETCH: &str = "platform/0.19/fail-fetch";
const SPIKE: &str = "platform/0.19/spike";
const BACKUP: &str = "platform/backup-resume";
const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;

/// The number of the first entry, which is not the first of its journal.
const FIRST: u64 = 4761;

/// The live state of the journal at `now`, with komrade's own traffic between the facts.
pub fn journal_at(now: Timestamp) -> JournalMessage {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(1),
        revision: Revision::INITIAL,
        state: tail_at(now),
    })
}

pub fn tail_at(now: Timestamp) -> Tail {
    let mut entries = entries_at(now);
    entries.reverse();
    Tail {
        journal: "7f3a9c".parse().expect("the ID of a journal"),
        started: NonZeroU64::MIN,
        keeping: Keeping::Kept,
        most: 2000,
        entries: entries.into(),
        budgets: vec![Budget {
            host: "github.com".parse().expect("a host"),
            said_at: now - TimeDelta::minutes(2),
            remaining: 4944,
            limit: 5000,
            resets_at: now + TimeDelta::minutes(HOUR - 2),
        }],
        refusals: vec![],
    }
}

/// What happened until `now`, the newest first.
pub fn entries_at(now: Timestamp) -> Vec<Entry> {
    let of = |class: Class| move |it: Happened| (class, it);
    let facts = facts(now).into_iter().map(of(Class::Fact));
    let traffic = traffic(now).into_iter().map(of(Class::Traffic));
    let mut happened: Vec<(Class, Happened)> = facts.chain(traffic).collect();
    // In one minute the fact is first: a message is sent before it is handed over.
    happened.sort_by_key(|(_, (minutes_ago, ..))| Reverse(*minutes_ago));
    let mut entries: Vec<Entry> = happened
        .into_iter()
        .zip(FIRST..)
        .map(
            |((class, (minutes_ago, actor, subject, kind)), number)| Entry {
                number: NonZeroU64::new(number).expect("a number"),
                at: now - TimeDelta::minutes(minutes_ago),
                actor,
                subject,
                class,
                kind,
            },
        )
        .collect();
    entries.reverse();
    entries
}

type Happened = (i64, Option<Actor>, Option<Subject>, Kind);

fn facts(now: Timestamp) -> Vec<Happened> {
    let ago = |minutes: i64| now - TimeDelta::minutes(minutes);
    let became = |minutes: i64, workspace: &str, to: AgentStatus| {
        let kind = Kind::SessionStatusChanged {
            from: AgentStatus::Working,
            to,
            became_at: ago(minutes),
        };
        (minutes, claude(workspace), session(workspace), kind)
    };
    let nothing = RepliesTo::Nothing;
    let mailed = |minutes: i64, from: Option<Actor>, to: &str, number: u64, replies_to| {
        let kind = Kind::MessageSent {
            to: to.parse().expect("an address"),
            of: MessageKind::Note,
            replies_to,
        };
        (minutes, from, message(number), kind)
    };
    let of_412 = |became: PullRequestBecame| Kind::PullRequestChanged {
        pull_request: ItemNumber::new(412).expect("a number"),
        became,
    };
    let me = || Some(Actor::Me);
    let blocked = AgentStatus::Blocked {
        on: Some(WaitsFor::Permission),
    };
    let asks = AgentStatus::Blocked {
        on: Some(WaitsFor::Question),
    };
    vec![
        (
            DAY + 5 * HOUR,
            me(),
            workspace(SPIKE),
            Kind::WorkspacePlaced,
        ),
        (DAY + 5 * HOUR, me(), session(SPIKE), Kind::SessionStarted),
        became(DAY + 2 * HOUR, SPIKE, AgentStatus::Failed),
        (
            300,
            Some(Actor::Daemon),
            None,
            Kind::DaemonStarted {
                last_entry_at: Some(ago(DAY + 2 * HOUR)),
            },
        ),
        (290, me(), workspace(FAIL_FETCH), Kind::WorkspacePlaced),
        (290, me(), session(FAIL_FETCH), Kind::SessionStarted),
        (
            240,
            None,
            change("feature/fetch/fail"),
            Kind::ChangeAppeared,
        ),
        (
            200,
            None,
            change("feature/fetch/fail"),
            of_412(PullRequestBecame::Came),
        ),
        became(170, FAIL_FETCH, blocked),
        mailed(
            95,
            claude(FAIL_FETCH),
            "claude@platform/backup-resume",
            817,
            nothing.clone(),
        ),
        mailed(
            88,
            claude(BACKUP),
            "claude@platform/0.19/fail-fetch",
            818,
            RepliesTo::Message {
                id: message_id(817),
            },
        ),
        (
            60,
            None,
            change("feature/fetch/fail"),
            Kind::ChangeMoved {
                head: Head::Pushed,
                from: commit("91bc0de"),
                to: commit("4f2a91c"),
            },
        ),
        (
            41,
            None,
            change("feature/fetch/fail"),
            of_412(PullRequestBecame::ChecksEnded {
                passed: 12,
                failed: 2,
                running: 0,
            }),
        ),
        (
            30,
            me(),
            change("feature/fetch/fail"),
            Kind::VerdictGiven {
                review: 1,
                verdict: Verdict::RequestChanges,
            },
        ),
        mailed(29, me(), "claude@platform/0.19/fail-fetch", 819, nothing),
        became(12, BACKUP, asks),
        became(3, FAIL_FETCH, AgentStatus::Done),
    ]
}

/// What komrade did by itself meanwhile.
fn traffic(now: Timestamp) -> Vec<Happened> {
    let handed = |minutes: i64, to: &str, number: u64| {
        let to = to.parse().expect("an address");
        let kind = Kind::MessageHandedOver { to };
        (minutes, Some(Actor::Daemon), message(number), kind)
    };
    let asked = |minutes: i64, question: ForgeQuestion, remaining: u32| {
        let points = Points {
            cost: 1,
            remaining,
            limit: 5000,
            resets_at: now - TimeDelta::minutes(minutes - HOUR),
        };
        let kind = Kind::ForgeAsked {
            question,
            because: AskedBecause::ToldToAsk,
            took_ms: 412,
            outcome: AskOutcome::Answered {
                points: Some(points),
            },
        };
        let host = "github.com".parse().expect("a host");
        (
            minutes,
            Some(Actor::Daemon),
            Some(Subject::Forge { host }),
            kind,
        )
    };
    vec![
        asked(299, ForgeQuestion::PullRequests, 4998),
        handed(95, "claude@platform/backup-resume", 817),
        handed(88, "claude@platform/0.19/fail-fetch", 818),
        asked(59, ForgeQuestion::Merges { branches: 24 }, 4981),
        asked(2, ForgeQuestion::PullRequests, 4944),
    ]
}

fn claude(workspace: &str) -> Option<Actor> {
    let address = format!("claude@{workspace}");
    let address = address.parse().expect("the address of a session");
    Some(Actor::Session { address })
}

fn session(workspace: &str) -> Option<Subject> {
    let address = format!("claude@{workspace}");
    Some(Subject::Session {
        id: match workspace {
            BACKUP => "0099aabb".into(),
            _ => "e5f6a7b8".into(),
        },
        address: Some(address.parse().expect("the address of a session")),
    })
}

fn workspace(address: &str) -> Option<Subject> {
    let address = address.parse().expect("the address of a workspace");
    Some(Subject::Workspace { address })
}

fn change(branch: &str) -> Option<Subject> {
    Some(Subject::Change {
        repository: "example.com/acme/gizmos".parse().expect("a repository"),
        branch: BranchName::new(branch).expect("a branch"),
    })
}

fn message(number: u64) -> Option<Subject> {
    // Those of the fixtures of the mail: one between two agents alone, and one that I am in.
    let safehouse = match number {
        817 | 818 => "sh-7f3a9c-817",
        _ => "sh-7f3a9c-813",
    };
    let safehouse = safehouse.parse().expect("a safehouse");
    Some(Subject::Message {
        id: message_id(number),
        safehouse: Some(safehouse),
    })
}

fn message_id(number: u64) -> MessageId {
    format!("msg-7f3a9c-{number}").parse().expect("a message")
}

fn commit(beginning: &str) -> CommitId {
    CommitId::new(&format!("{beginning:0<40}")).expect("a commit")
}
