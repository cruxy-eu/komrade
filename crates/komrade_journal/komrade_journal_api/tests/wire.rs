//! The JSON of the journal on the control plane, fixed.

use std::collections::BTreeSet;
use std::num::NonZeroU64;

use komrade_control_api::{Feature, OperationRequest};
use komrade_journal_api::{
    Actor, AgentStatus, AskOutcome, AskedBecause, Budget, Class, EntriesAfter, Entry,
    ForgeQuestion, Head, Journal, JournalChange, JournalOperation, Keeping, Kind, MessageKind,
    Points, PullRequestBecame, ReadAfter, ReadAfterError, Refusal, RepliesTo, Subject, Tail,
    Timestamp, UnreadableEntry, Verdict, WaitsFor,
};
use komrade_kernel::{CommitId, EntryId, ItemNumber, MessageId};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const AT: &str = "2026-12-28T13:58:02.418Z";
const LATER: &str = "2026-12-28T14:51:53Z";

fn at(moment: &str) -> Timestamp {
    moment.parse().expect("a moment")
}

fn commit(digit: &str) -> CommitId {
    CommitId::new(&digit.repeat(40)).expect("a commit")
}

fn item(number: u64) -> ItemNumber {
    ItemNumber::new(number).expect("a number")
}

fn tail(most: usize, entries: impl IntoIterator<Item = Entry>) -> Tail {
    Tail {
        journal: "7f3a9c".parse().expect("an ID"),
        started: NonZeroU64::MIN,
        keeping: Keeping::Kept,
        most,
        entries: entries.into_iter().collect(),
        budgets: vec![],
        refusals: vec![],
    }
}

fn numbered(number: u64, kind: Kind) -> Entry {
    Entry {
        number: NonZeroU64::new(number).expect("a number"),
        at: at(AT),
        actor: None,
        subject: None,
        class: Class::Fact,
        kind,
    }
}

/// Fails unless `value` is written as `json`, and `json` is read as `value`.
#[track_caller]
fn is_written_as<T>(value: &T, json: &Value)
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    assert_eq!(&serde_json::to_value(value).expect("written"), json);
    let read: T = serde_json::from_value(json.clone()).expect("read");
    assert_eq!(&read, value);
}

/// Fails unless an entry of `kind` has the keys of `json` next to its number and its moment.
#[track_caller]
fn kind_is_written_as(kind: Kind, mut json: Value) {
    json["number"] = json!(814);
    json["at"] = json!(AT);
    json["class"] = json!("fact");
    is_written_as(&numbered(814, kind), &json);
}

/// An example of each pattern of a type. It does not compile while a value of the type has none, and it fails when one
/// is of another pattern.
macro_rules! each {
    ($type:ty: $($pattern:pat => $example:expr,)+) => {{
        let _has_an_example = |value: &$type| match value {
            $($pattern => (),)+
        };
        [$({
            let example: $type = $example;
            assert!(matches!(example, $pattern), "{example:?}");
            example
        }),+]
    }};
}

fn points() -> Points {
    Points {
        cost: 1,
        remaining: 4942,
        limit: 5000,
        resets_at: at(LATER),
    }
}

/// A kind with each value that one can hold, and with every key that is left out when it is empty.
fn each_value_in_a_kind() -> Vec<Kind> {
    let repository = || "github.com/acme/widgets".parse().expect("a repository");
    let because = AskedBecause::ToldToAsk;
    let mut kinds = Vec::new();
    kinds.extend(
        each![ForgeQuestion:
            ForgeQuestion::PullRequests => ForgeQuestion::PullRequests,
            ForgeQuestion::Merges { .. } => ForgeQuestion::Merges { branches: 7 },
            ForgeQuestion::Number { .. } => ForgeQuestion::Number { number: item(13), repositories: 2 },
            ForgeQuestion::Titles { .. } => ForgeQuestion::Titles { repositories: 3 },
            ForgeQuestion::Text { .. } => ForgeQuestion::Text { number: item(14), repository: repository() },
            ForgeQuestion::Content { .. } => ForgeQuestion::Content { number: item(15), repository: repository() },
            ForgeQuestion::Unknown => ForgeQuestion::Unknown,
        ]
        .map(|question| asked(question, because, AskOutcome::NotSignedIn)),
    );
    kinds.extend(
        each![AskedBecause:
            AskedBecause::BeganToWork => AskedBecause::BeganToWork,
            AskedBecause::PullRequestLookedAt => AskedBecause::PullRequestLookedAt,
            AskedBecause::ToldToAsk => AskedBecause::ToldToAsk,
            AskedBecause::BranchesJoined => AskedBecause::BranchesJoined,
            AskedBecause::SomebodyWaits => AskedBecause::SomebodyWaits,
            AskedBecause::Unknown => AskedBecause::Unknown,
        ]
        .map(|because| {
            asked(
                ForgeQuestion::PullRequests,
                because,
                AskOutcome::NotSignedIn,
            )
        }),
    );
    kinds.extend(
        each![AskOutcome:
            AskOutcome::Answered { points: Some(_) } => AskOutcome::Answered { points: Some(points()) },
            AskOutcome::Answered { points: None } => AskOutcome::Answered { points: None },
            AskOutcome::NotSignedIn => AskOutcome::NotSignedIn,
            AskOutcome::MustWait { .. } => AskOutcome::MustWait { until: at(LATER) },
            AskOutcome::Unreachable { points: Some(_) } => AskOutcome::Unreachable { points: Some(points()) },
            AskOutcome::Unreachable { points: None } => AskOutcome::Unreachable { points: None },
            AskOutcome::Unknown => AskOutcome::Unknown,
        ]
        .map(|outcome| asked(ForgeQuestion::PullRequests, because, outcome)),
    );
    kinds.extend(
        each![Head:
            Head::Local => Head::Local,
            Head::Pushed => Head::Pushed,
            Head::Unknown => Head::Unknown,
        ]
        .map(|head| Kind::ChangeMoved {
            head,
            from: commit("a"),
            to: commit("b"),
        }),
    );
    kinds.extend(
        each![PullRequestBecame:
            PullRequestBecame::Came => PullRequestBecame::Came,
            PullRequestBecame::Went => PullRequestBecame::Went,
            PullRequestBecame::Merged { .. } => PullRequestBecame::Merged { head: commit("a"), at: at(LATER) },
            PullRequestBecame::ChecksEnded { .. } => PullRequestBecame::ChecksEnded {
                passed: 12,
                failed: 1,
                running: 2,
            },
            PullRequestBecame::Unknown => PullRequestBecame::Unknown,
        ]
        .map(|became| Kind::PullRequestChanged {
            pull_request: item(13),
            became,
        }),
    );
    kinds.extend(
        each![AgentStatus:
            AgentStatus::NoStatus => AgentStatus::NoStatus,
            AgentStatus::Idle => AgentStatus::Idle,
            AgentStatus::Working => AgentStatus::Working,
            AgentStatus::Done => AgentStatus::Done,
            AgentStatus::Failed => AgentStatus::Failed,
            AgentStatus::Blocked { on: None } => AgentStatus::Blocked { on: None },
            AgentStatus::Blocked { on: Some(WaitsFor::Permission) } => {
                AgentStatus::Blocked { on: Some(WaitsFor::Permission) }
            },
            AgentStatus::Blocked { on: Some(WaitsFor::Question) } => {
                AgentStatus::Blocked { on: Some(WaitsFor::Question) }
            },
            AgentStatus::Blocked { on: Some(WaitsFor::Login) } => {
                AgentStatus::Blocked { on: Some(WaitsFor::Login) }
            },
            AgentStatus::Blocked { on: Some(WaitsFor::Unknown) } => {
                AgentStatus::Blocked { on: Some(WaitsFor::Unknown) }
            },
            AgentStatus::Unknown => AgentStatus::Unknown,
        ]
        .map(|status| Kind::SessionStatusChanged {
            from: status,
            to: status,
            became_at: at(LATER),
        }),
    );
    kinds.extend(
        each![MessageKind:
            MessageKind::Note => MessageKind::Note,
            MessageKind::Escalation => MessageKind::Escalation,
            MessageKind::Unknown => MessageKind::Unknown,
        ]
        .map(|of| Kind::MessageSent {
            to: "claude@kp/api".parse().expect("an address"),
            of,
            replies_to: RepliesTo::Unknown,
        }),
    );
    kinds.extend(
        each![RepliesTo:
            RepliesTo::Message { .. } => RepliesTo::Message { id: message_id() },
            RepliesTo::Nothing => RepliesTo::Nothing,
            RepliesTo::Unknown => RepliesTo::Unknown,
        ]
        .map(|replies_to| Kind::MessageSent {
            to: "claude@kp/api".parse().expect("an address"),
            of: MessageKind::Note,
            replies_to,
        }),
    );
    kinds
}

fn message_id() -> MessageId {
    "msg-7f3a9c-812".parse().expect("an ID")
}

fn asked(question: ForgeQuestion, because: AskedBecause, outcome: AskOutcome) -> Kind {
    Kind::ForgeAsked {
        question,
        because,
        took_ms: 230,
        outcome,
    }
}

#[test]
fn the_feature_is_the_journal() {
    assert_eq!(Journal::NAME, "journal");
}

#[test]
fn an_entry_of_each_kind_is_read_as_it_was_written_and_no_kind_has_a_key_of_the_entry() {
    let to = || "tom".parse().expect("an address");
    let entry = |kind| Entry {
        actor: Some(Actor::Me),
        subject: Some(Subject::Forge {
            host: "github.com".parse().expect("a host"),
        }),
        ..numbered(814, kind)
    };
    let keys = |written: Value| -> BTreeSet<String> {
        let written = written.as_object().expect("a map");
        written
            .keys()
            .filter(|key| *key != "kind")
            .cloned()
            .collect()
    };
    // Serde refuses a kind with a key `kind` as it compiles. `unknown` has no key of its own.
    let of_the_entry = keys(serde_json::to_value(entry(Kind::Unknown)).expect("written"));
    assert_eq!(of_the_entry.len(), 5, "{of_the_entry:?}");
    // `komrade journal -o json` puts the ID of the entry next to them.
    let of_the_entry = &of_the_entry | &BTreeSet::from(["id".to_owned()]);

    let kinds = each![Kind:
        Kind::ForgeAsked { .. } => asked(
            ForgeQuestion::PullRequests,
            AskedBecause::ToldToAsk,
            AskOutcome::Answered { points: Some(points()) },
        ),
        Kind::ChangeAppeared => Kind::ChangeAppeared,
        Kind::ChangeMoved { .. } => Kind::ChangeMoved {
            head: Head::Local,
            from: commit("a"),
            to: commit("b"),
        },
        Kind::ChangeLeft => Kind::ChangeLeft,
        Kind::VerdictGiven { .. } => Kind::VerdictGiven {
            review: 1,
            verdict: Verdict::Approve,
        },
        Kind::PullRequestChanged { .. } => Kind::PullRequestChanged {
            pull_request: item(13),
            became: PullRequestBecame::Merged { head: commit("a"), at: at(LATER) },
        },
        Kind::WorkspacePlaced => Kind::WorkspacePlaced,
        Kind::WorkspaceAdopted => Kind::WorkspaceAdopted,
        Kind::WorkspaceArchived => Kind::WorkspaceArchived,
        Kind::WorkspaceRemoved => Kind::WorkspaceRemoved,
        Kind::WorkspaceWithdrawn => Kind::WorkspaceWithdrawn,
        Kind::SessionStarted => Kind::SessionStarted,
        Kind::SessionEnded => Kind::SessionEnded,
        Kind::MainSessionNamed => Kind::MainSessionNamed,
        Kind::SessionStatusChanged { .. } => Kind::SessionStatusChanged {
            from: AgentStatus::Working,
            to: AgentStatus::Done,
            became_at: at(LATER),
        },
        Kind::MessageSent { .. } => Kind::MessageSent {
            to: to(),
            of: MessageKind::Note,
            replies_to: RepliesTo::Nothing,
        },
        Kind::MessageHandedOver { .. } => Kind::MessageHandedOver { to: to() },
        Kind::DaemonStarted { .. } => Kind::DaemonStarted { last_entry_at: Some(at(LATER)) },
        Kind::EventsMissed { .. } => Kind::EventsMissed { events: 3 },
        Kind::Unknown => Kind::Unknown,
    ];
    for kind in kinds.into_iter().chain(each_value_in_a_kind()) {
        let of_the_kind = keys(serde_json::to_value(&kind).expect("written"));
        let of_both: Vec<_> = of_the_kind.intersection(&of_the_entry).collect();
        assert!(of_both.is_empty(), "{kind:?} has {of_both:?}");
        let written = entry(kind);
        let text = serde_json::to_string(&written).expect("written");
        let read: Entry = serde_json::from_str(&text).expect("read");
        assert_eq!(read, written);
    }
}

#[test]
fn an_entry_is_one_map_with_its_kind_on_it() {
    let entry = Entry {
        number: NonZeroU64::new(817).expect("a number"),
        at: at(AT),
        actor: Some(Actor::Session {
            address: "claude@kp/api".parse().expect("an address"),
        }),
        subject: Some(Subject::Message {
            id: "msg-7f3a9c-813".parse().expect("an ID"),
            safehouse: Some("sh-7f3a9c-813".parse().expect("an ID")),
        }),
        class: Class::Fact,
        kind: Kind::MessageSent {
            to: "tom".parse().expect("an address"),
            of: MessageKind::Note,
            replies_to: RepliesTo::Message { id: message_id() },
        },
    };

    is_written_as(
        &entry,
        &json!({
            "number": 817,
            "at": AT,
            "actor": { "who": "session", "address": "claude@kp/api" },
            "subject": { "is": "message", "id": "msg-7f3a9c-813", "safehouse": "sh-7f3a9c-813" },
            "class": "fact",
            "kind": "message-sent",
            "to": "tom",
            "type": "note",
            "replies_to": { "is": "message", "id": "msg-7f3a9c-812" },
        }),
    );
}

#[test]
fn each_actor() {
    is_written_as(&Actor::Me, &json!({ "who": "me" }));
    is_written_as(&Actor::Daemon, &json!({ "who": "daemon" }));
}

#[test]
fn each_subject() {
    for (subject, json) in [
        (
            Subject::Forge {
                host: "github.com".parse().expect("a host"),
            },
            json!({ "is": "forge", "host": "github.com" }),
        ),
        (
            Subject::Change {
                repository: "github.com/acme/widgets".parse().expect("a repository"),
                branch: "feat/sign-in".parse().expect("a branch"),
            },
            json!({ "is": "change", "repository": "github.com/acme/widgets", "branch": "feat/sign-in" }),
        ),
        (
            Subject::Workspace {
                address: "kp/0.19/radio".parse().expect("an address"),
            },
            json!({ "is": "workspace", "address": "kp/0.19/radio" }),
        ),
        (
            Subject::Session {
                id: "c3d4e5f6".into(),
                address: Some("claude@kp/api".parse().expect("an address")),
            },
            json!({ "is": "session", "id": "c3d4e5f6", "address": "claude@kp/api" }),
        ),
        (
            Subject::Session {
                id: "c3d4e5f6".into(),
                address: None,
            },
            json!({ "is": "session", "id": "c3d4e5f6" }),
        ),
        (
            Subject::Message {
                id: "msg-7f3a9c-813".parse().expect("an ID"),
                safehouse: None,
            },
            json!({ "is": "message", "id": "msg-7f3a9c-813" }),
        ),
    ] {
        is_written_as(&subject, &json);
    }
}

#[test]
fn a_question_to_a_forge() {
    let text = ForgeQuestion::Text {
        number: item(1234),
        repository: "github.com/acme/widgets".parse().expect("a repository"),
    };
    let number = ForgeQuestion::Number {
        number: item(1234),
        repositories: 3,
    };
    let content = ForgeQuestion::Content {
        number: item(1235),
        repository: "github.com/acme/widgets".parse().expect("a repository"),
    };
    for (kind, question, because, outcome) in [
        (
            asked(
                content,
                AskedBecause::PullRequestLookedAt,
                AskOutcome::NotSignedIn,
            ),
            json!({ "about": "content", "number": 1235, "repository": "github.com/acme/widgets" }),
            "pull-request-looked-at",
            json!({ "is": "not-signed-in" }),
        ),
        (
            asked(
                ForgeQuestion::PullRequests,
                AskedBecause::BeganToWork,
                AskOutcome::Answered {
                    points: Some(points()),
                },
            ),
            json!({ "about": "pull-requests" }),
            "began-to-work",
            json!({
                "is": "answered",
                "points": { "cost": 1, "remaining": 4942, "limit": 5000, "resets_at": LATER },
            }),
        ),
        (
            asked(
                ForgeQuestion::Merges { branches: 23 },
                AskedBecause::ToldToAsk,
                AskOutcome::Answered { points: None },
            ),
            json!({ "about": "merges", "branches": 23 }),
            "told-to-ask",
            json!({ "is": "answered" }),
        ),
        (
            asked(
                number,
                AskedBecause::SomebodyWaits,
                AskOutcome::MustWait { until: at(LATER) },
            ),
            json!({ "about": "number", "number": 1234, "repositories": 3 }),
            "somebody-waits",
            json!({ "is": "must-wait", "until": LATER }),
        ),
        (
            asked(
                ForgeQuestion::Merges { branches: 1 },
                AskedBecause::BranchesJoined,
                AskOutcome::NotSignedIn,
            ),
            json!({ "about": "merges", "branches": 1 }),
            "branches-joined",
            json!({ "is": "not-signed-in" }),
        ),
        (
            asked(
                ForgeQuestion::Titles { repositories: 3 },
                AskedBecause::PullRequestLookedAt,
                AskOutcome::NotSignedIn,
            ),
            json!({ "about": "titles", "repositories": 3 }),
            "pull-request-looked-at",
            json!({ "is": "not-signed-in" }),
        ),
        (
            asked(
                text,
                AskedBecause::SomebodyWaits,
                AskOutcome::Unreachable { points: None },
            ),
            json!({ "about": "text", "number": 1234, "repository": "github.com/acme/widgets" }),
            "somebody-waits",
            json!({ "is": "unreachable" }),
        ),
        (
            asked(
                ForgeQuestion::Titles { repositories: 1 },
                AskedBecause::SomebodyWaits,
                AskOutcome::Unreachable {
                    points: Some(points()),
                },
            ),
            json!({ "about": "titles", "repositories": 1 }),
            "somebody-waits",
            json!({
                "is": "unreachable",
                "points": { "cost": 1, "remaining": 4942, "limit": 5000, "resets_at": LATER },
            }),
        ),
    ] {
        kind_is_written_as(
            kind,
            json!({
                "kind": "forge-asked",
                "question": question,
                "because": because,
                "took_ms": 230,
                "outcome": outcome,
            }),
        );
    }
}

#[test]
fn each_kind_about_a_change() {
    let (from, to) = (commit("a"), commit("b"));
    for (head, called) in [(Head::Local, "local"), (Head::Pushed, "pushed")] {
        kind_is_written_as(
            Kind::ChangeMoved {
                head,
                from: from.clone(),
                to: to.clone(),
            },
            json!({
                "kind": "change-moved",
                "head": called,
                "from": from.as_str(),
                "to": to.as_str(),
            }),
        );
    }
    for (became, json) in [
        (PullRequestBecame::Came, json!({ "is": "came" })),
        (PullRequestBecame::Went, json!({ "is": "went" })),
        (
            PullRequestBecame::Merged {
                head: to.clone(),
                at: at(LATER),
            },
            json!({ "is": "merged", "head": to.as_str(), "at": LATER }),
        ),
        (
            PullRequestBecame::ChecksEnded {
                passed: 12,
                failed: 2,
                running: 0,
            },
            json!({ "is": "checks-ended", "passed": 12, "failed": 2, "running": 0 }),
        ),
    ] {
        kind_is_written_as(
            Kind::PullRequestChanged {
                pull_request: item(13),
                became,
            },
            json!({ "kind": "pull-request-changed", "pull_request": 13, "became": json }),
        );
    }
}

#[test]
fn a_verdict_is_one_word() {
    for (verdict, json) in [
        (Verdict::Comment, "comment"),
        (Verdict::Approve, "approve"),
        (Verdict::RequestChanges, "request-changes"),
    ] {
        kind_is_written_as(
            Kind::VerdictGiven { review: 2, verdict },
            json!({ "kind": "verdict-given", "review": 2, "verdict": json }),
        );
    }
}

#[test]
fn each_kind_with_nothing_more_to_say() {
    for (kind, called) in [
        (Kind::ChangeAppeared, "change-appeared"),
        (Kind::ChangeLeft, "change-left"),
        (Kind::WorkspacePlaced, "workspace-placed"),
        (Kind::WorkspaceAdopted, "workspace-adopted"),
        (Kind::WorkspaceArchived, "workspace-archived"),
        (Kind::WorkspaceRemoved, "workspace-removed"),
        (Kind::WorkspaceWithdrawn, "workspace-withdrawn"),
        (Kind::SessionStarted, "session-started"),
        (Kind::SessionEnded, "session-ended"),
        (Kind::MainSessionNamed, "main-session-named"),
    ] {
        kind_is_written_as(kind, json!({ "kind": called }));
    }
}

#[test]
fn what_the_agent_of_a_session_became_says_what_it_was() {
    let blocked = |on| AgentStatus::Blocked { on };
    for (status, json) in [
        (AgentStatus::NoStatus, json!({ "is": "none" })),
        (AgentStatus::Idle, json!({ "is": "idle" })),
        (AgentStatus::Working, json!({ "is": "working" })),
        (AgentStatus::Done, json!({ "is": "done" })),
        (AgentStatus::Failed, json!({ "is": "failed" })),
        (blocked(None), json!({ "is": "blocked" })),
        (
            blocked(Some(WaitsFor::Permission)),
            json!({ "is": "blocked", "on": "permission" }),
        ),
        (
            blocked(Some(WaitsFor::Question)),
            json!({ "is": "blocked", "on": "question" }),
        ),
        (
            blocked(Some(WaitsFor::Login)),
            json!({ "is": "blocked", "on": "login" }),
        ),
    ] {
        let changed = Kind::SessionStatusChanged {
            from: AgentStatus::Working,
            to: status,
            became_at: at(LATER),
        };
        let json = json!({
            "kind": "session-status-changed",
            "from": { "is": "working" },
            "to": json,
            "became_at": LATER,
        });
        kind_is_written_as(changed, json);
    }
    let read = |json| serde_json::from_value::<AgentStatus>(json).expect("read");
    let later = json!({ "is": "asleep", "until": AT });
    assert_eq!(read(later), AgentStatus::Unknown);
    let on_another = json!({ "is": "blocked", "on": "budget" });
    assert_eq!(read(on_another), blocked(Some(WaitsFor::Unknown)));
}

#[test]
fn a_start_of_the_daemon_says_when_the_entry_before_was() {
    kind_is_written_as(
        Kind::DaemonStarted {
            last_entry_at: Some(at(LATER)),
        },
        json!({ "kind": "daemon-started", "last_entry_at": LATER }),
    );
    kind_is_written_as(
        Kind::DaemonStarted {
            last_entry_at: None,
        },
        json!({ "kind": "daemon-started" }),
    );
}

#[test]
fn each_kind_about_a_message_and_what_was_missed() {
    let to = || "tom".parse().expect("an address");
    for (of, called) in [
        (MessageKind::Note, "note"),
        (MessageKind::Escalation, "escalation"),
    ] {
        kind_is_written_as(
            Kind::MessageSent {
                to: to(),
                of,
                replies_to: RepliesTo::Nothing,
            },
            json!({
                "kind": "message-sent", "to": "tom", "type": called,
                "replies_to": { "is": "nothing" },
            }),
        );
    }
    kind_is_written_as(
        Kind::MessageSent {
            to: to(),
            of: MessageKind::Note,
            replies_to: RepliesTo::Unknown,
        },
        json!({ "kind": "message-sent", "to": "tom", "type": "note" }),
    );
    kind_is_written_as(
        Kind::MessageHandedOver { to: to() },
        json!({ "kind": "message-handed-over", "to": "tom" }),
    );
    kind_is_written_as(
        Kind::EventsMissed { events: 37 },
        json!({ "kind": "events-missed", "events": 37 }),
    );
}

#[test]
fn the_state_and_its_change() {
    let entry = numbered(1, Kind::ChangeAppeared);
    let json = json!({ "number": 1, "at": AT, "class": "fact", "kind": "change-appeared" });

    is_written_as(
        &tail(2000, [entry.clone()]),
        &json!({
            "journal": "7f3a9c",
            "started": 1,
            "keeping": { "is": "kept" },
            "most": 2000,
            "entries": [json],
            "budgets": [],
            "refusals": [],
        }),
    );
    let reason = "the disk is full".to_owned();
    is_written_as(
        &JournalChange::KeepingChanged {
            keeping: Keeping::NotKept { reason },
        },
        &json!({
            "change": "keeping-changed",
            "keeping": { "is": "not-kept", "reason": "the disk is full" },
        }),
    );
    is_written_as(
        &JournalChange::EntryAdded {
            entry: Box::new(entry),
        },
        &json!({ "change": "entry-added", "entry": json }),
    );
}

fn budget(host: &str, remaining: u32) -> Budget {
    Budget {
        host: host.parse().expect("a host"),
        said_at: at(AT),
        remaining,
        limit: 5000,
        resets_at: at(LATER),
    }
}

#[test]
fn what_is_left_at_a_forge_and_its_change() {
    let json = json!({
        "host": "github.com", "said_at": AT, "remaining": 4943, "limit": 5000, "resets_at": LATER,
    });
    let budget = budget("github.com", 4943);
    is_written_as(&budget, &json);
    is_written_as(
        &JournalChange::BudgetChanged { budget },
        &json!({ "change": "budget-changed", "budget": json }),
    );
}

#[test]
fn a_forge_refuses_until_it_answers_again() {
    let refusal = |host: &str, until: &str| Refusal {
        host: host.parse().expect("a host"),
        until: at(until),
    };
    let refuses = |refusal| JournalChange::ForgeRefuses { refusal };
    let json = json!({ "host": "github.com", "until": LATER });
    is_written_as(
        &refuses(refusal("github.com", LATER)),
        &json!({ "change": "forge-refuses", "refusal": json }),
    );
    let host = "github.com".parse().expect("a host");
    let answers = JournalChange::ForgeAnswersAgain { host };
    is_written_as(
        &answers,
        &json!({ "change": "forge-answers-again", "host": "github.com" }),
    );

    let mut tail = tail(2000, []);
    for (host, until) in [
        ("github.com", AT),
        ("git.example.org", AT),
        ("github.com", LATER),
    ] {
        tail.apply(refuses(refusal(host, until)));
    }
    let other = refusal("git.example.org", AT);
    assert_eq!(tail.refusals, [other.clone(), refusal("github.com", LATER)]);
    tail.apply(answers);
    assert_eq!(tail.refusals, [other]);
}

#[test]
fn a_state_of_an_older_daemon_has_no_budgets_and_no_refusals() {
    let older = json!({
        "journal": "7f3a9c", "started": 1, "keeping": { "is": "kept" }, "most": 2000, "entries": [],
    });
    let read: Tail = serde_json::from_value(older).expect("read");
    assert_eq!(read, tail(2000, []));
}

#[test]
fn a_change_of_what_is_left_takes_the_place_of_what_the_same_forge_said_before() {
    let mut tail = tail(2000, []);
    for (host, left) in [
        ("github.com", 10),
        ("git.example.org", 70),
        ("github.com", 9),
    ] {
        let budget = budget(host, left);
        tail.apply(JournalChange::BudgetChanged { budget });
    }
    let by_host = [budget("git.example.org", 70), budget("github.com", 9)];
    assert_eq!(tail.budgets, by_host);
}

#[test]
fn what_a_later_version_says_is_read_with_the_rest_of_its_entry() {
    let tail: Tail = serde_json::from_value(json!({
        "journal": "7f3a9c",
        "started": 1,
        "keeping": { "is": "kept-elsewhere", "where": "minipc" },
        "most": 2000,
        "budgets": [],
        "entries": [
            {
                "number": 1, "at": AT, "machine": "minipc",
                "actor": { "who": "me" },
                "subject": { "is": "workspace", "address": "kp/radio" },
                "class": "fact", "kind": "task-ready", "task": { "id": 4 }, "number_of": [1, 2],
            },
            {
                "number": 2, "at": AT,
                "actor": { "who": "machine", "name": "devbox" },
                "subject": { "is": "task", "id": 4 },
                "class": "fact", "kind": "workspace-placed", "how": "by hand",
            },
            {
                "number": 3, "at": AT, "class": "fact", "kind": "forge-asked", "took_ms": 1,
                "question": { "about": "reviews", "of": 3 },
                "because": "a-task-needs-it",
                "outcome": { "is": "half-answered", "missing": 3 },
            },
            {
                "number": 4, "at": AT, "class": "fact", "kind": "pull-request-changed", "pull_request": 13,
                "became": { "is": "queued", "place": 2 },
            },
            {
                "number": 5, "at": AT, "class": "fact", "kind": "message-sent", "to": "tom", "type": "poem",
                "replies_to": { "is": "chapter", "of": 3 },
            },
            {
                "number": 6, "at": AT, "class": "fact", "kind": "change-moved", "head": "mirrored",
                "from": "a".repeat(40), "to": "b".repeat(40),
            },
        ],
    }))
    .expect("the tail is read");

    assert_eq!(tail.keeping, Keeping::Unknown);
    let entries: Vec<_> = tail.entries.into_iter().collect();
    assert_eq!(
        entries[0],
        Entry {
            actor: Some(Actor::Me),
            subject: Some(Subject::Workspace {
                address: "kp/radio".parse().expect("an address"),
            }),
            ..numbered(1, Kind::Unknown)
        }
    );
    assert_eq!(
        entries[1],
        Entry {
            actor: Some(Actor::Unknown),
            subject: Some(Subject::Unknown),
            ..numbered(2, Kind::WorkspacePlaced)
        }
    );
    let kinds: Vec<_> = entries[2..]
        .iter()
        .map(|entry| entry.kind.clone())
        .collect();
    assert_eq!(
        kinds,
        [
            Kind::ForgeAsked {
                question: ForgeQuestion::Unknown,
                because: AskedBecause::Unknown,
                took_ms: 1,
                outcome: AskOutcome::Unknown,
            },
            Kind::PullRequestChanged {
                pull_request: item(13),
                became: PullRequestBecame::Unknown,
            },
            Kind::MessageSent {
                to: "tom".parse().expect("an address"),
                of: MessageKind::Unknown,
                replies_to: RepliesTo::Unknown,
            },
            Kind::ChangeMoved {
                head: Head::Unknown,
                from: commit("a"),
                to: commit("b"),
            },
        ]
    );
}

#[test]
fn the_class_of_an_entry_is_written_next_to_its_kind_whatever_that_is() {
    let classes = each![Class:
        Class::Fact => Class::Fact,
        Class::Traffic => Class::Traffic,
        Class::Unknown => Class::Unknown,
    ];
    for (class, called) in classes.into_iter().zip(["fact", "traffic", "unknown"]) {
        let entry = Entry {
            class,
            ..numbered(7, Kind::Unknown)
        };
        let json = json!({ "number": 7, "at": AT, "class": called, "kind": "unknown" });
        is_written_as(&entry, &json);
    }
    let later = json!({ "number": 7, "at": AT, "class": "rumour", "kind": "journal-read" });
    let read: Entry = serde_json::from_value(later).expect("read");
    assert_eq!(read.class, Class::Unknown);
}

#[test]
fn a_kind_of_a_later_version_is_read_with_no_key_of_its_own() {
    let entry: Entry = serde_json::from_value(
        json!({ "number": 7, "at": AT, "class": "fact", "kind": "journal-read" }),
    )
    .expect("read");

    assert_eq!(entry, numbered(7, Kind::Unknown));
}

#[test]
fn a_key_that_is_named_as_a_field_of_an_entry_is_that_field_whatever_the_kind() {
    let entry: Entry = serde_json::from_value(json!({
        "number": 7, "at": AT, "class": "fact", "kind": "task-ready",
        "actor": { "task": 4, "who": "worker" },
        "subject": { "is": "task", "number": 4 },
    }))
    .expect("read");
    // So a kind that had a number of its own could not say it next to that of its entry.
    let twice = format!(
        r#"{{ "number": 7, "at": "{AT}", "class": "fact", "kind": "task-ready", "number": 4 }}"#
    );
    let twice = serde_json::from_str::<Entry>(&twice);

    assert_eq!(
        entry,
        Entry {
            actor: Some(Actor::Unknown),
            subject: Some(Subject::Unknown),
            ..numbered(7, Kind::Unknown)
        }
    );
    assert!(twice.is_err(), "{twice:?}");
}

#[test]
fn a_change_of_a_later_version_leaves_the_entries_as_they_are() {
    let change: JournalChange =
        serde_json::from_value(json!({ "change": "totals-changed", "left": 3 })).expect("read");
    let mut tail = tail(2, [numbered(1, Kind::ChangeLeft)]);
    let before = tail.clone();

    assert_eq!(change, JournalChange::Unknown);
    tail.apply(change);

    assert_eq!(tail, before);
}

#[test]
fn a_change_adds_an_entry_once_and_the_oldest_goes_when_the_tail_is_full() {
    let added = |number| JournalChange::EntryAdded {
        entry: Box::new(numbered(number, Kind::ChangeLeft)),
    };
    let numbers = |tail: &Tail| -> Vec<u64> {
        tail.entries
            .iter()
            .map(|entry| entry.number.get())
            .collect()
    };
    let mut tail = tail(2, []);

    tail.apply(added(1));
    tail.apply(added(2));
    assert_eq!(numbers(&tail), [1, 2]);
    tail.apply(added(3));
    assert_eq!(numbers(&tail), [2, 3]);
    tail.apply(added(3));
    tail.apply(added(2));
    assert_eq!(numbers(&tail), [2, 3]);
}

#[test]
fn reading_after_an_entry() {
    let id = |id: &str| id.parse::<EntryId>().expect("an ID");
    let after = id("entry-7f3a9c-816");
    let asked = ReadAfter { after };
    assert_eq!(
        serde_json::to_value(OperationRequest::new(&asked)).expect("written"),
        json!({ "operation": "read", "after": "entry-7f3a9c-816" })
    );
    let read: JournalOperation =
        serde_json::from_value(json!({ "operation": "read", "after": "entry-7f3a9c-816" }))
            .expect("read");
    assert_eq!(read, JournalOperation::Read(asked));

    is_written_as(
        &EntriesAfter {
            entries: vec![numbered(817, Kind::ChangeLeft)],
            unreadable: vec![UnreadableEntry {
                number: NonZeroU64::new(818).expect("a number"),
                reason: "it is damaged".to_owned(),
            }],
            through: id("entry-7f3a9c-818"),
            newest: id("entry-7f3a9c-4813"),
            keeping: Keeping::Kept,
        },
        &json!({
            "entries": [serde_json::to_value(numbered(817, Kind::ChangeLeft)).expect("written")],
            "unreadable": [{ "number": 818, "reason": "it is damaged" }],
            "through": "entry-7f3a9c-818",
            "newest": "entry-7f3a9c-4813",
            "keeping": { "is": "kept" },
        }),
    );
}

#[test]
fn why_nothing_is_read_after_an_entry() {
    let journal = |id: &str| id.parse().expect("an ID");
    let errors = each![ReadAfterError:
        ReadAfterError::NotYours => ReadAfterError::NotYours,
        ReadAfterError::AnotherJournal { .. } => ReadAfterError::AnotherJournal {
            journal: journal("7f3a9c"),
            of: journal("000000"),
        },
        ReadAfterError::LaterThanNewest { newest: Some(_) } => ReadAfterError::LaterThanNewest {
            newest: Some("entry-7f3a9c-816".parse().expect("an ID")),
        },
        ReadAfterError::LaterThanNewest { newest: None } => {
            ReadAfterError::LaterThanNewest { newest: None }
        },
        ReadAfterError::NotRead { .. } => ReadAfterError::NotRead {
            reason: "the disk is slow".to_owned(),
        },
    ];
    let written = [
        json!({ "error": "not-yours" }),
        json!({ "error": "another-journal", "journal": "7f3a9c", "of": "000000" }),
        json!({ "error": "later-than-newest", "newest": "entry-7f3a9c-816" }),
        json!({ "error": "later-than-newest" }),
        json!({ "error": "not-read", "reason": "the disk is slow" }),
    ];
    for (error, json) in errors.iter().zip(&written) {
        is_written_as(error, json);
    }
}
