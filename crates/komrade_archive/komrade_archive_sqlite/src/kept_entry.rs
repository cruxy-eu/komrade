//! What the database keeps of an entry of the journal, as a document of its own, and how it is read back.
//!
//! The number and the moment of an entry stand in columns next to the document, and nowhere in it. Its kind is a part of
//! the document by itself, so no key of a kind can be taken for one of the entry.
//!
//! Each type here says how the one of the journal that it names is written. A part that is added there does not compile
//! until it is here too. A key that this build does not know is an error: without it the entry may say something else.

use chrono::{DateTime, SecondsFormat, Utc};
use komrade_journal::{
    Actor, AgentStatus, AskOutcome, AskedBecause, Entry, EntryNumber, ForgeQuestion, Happened,
    Head, Kind, MessageKind, Points, PullRequestBecame, RepliesTo, ReviewNumber, Subject, Verdict,
    WaitsFor,
};
use komrade_kernel::{
    Address, BranchName, CommitId, ForgeHost, ItemNumber, MessageId, Repository, SafehouseId,
    SessionAddress, SessionId, WorkspaceAddress,
};
use serde::{Deserialize, Serialize};

use crate::document::place_of;

/// What is kept is no entry that this build reads, or an entry could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeptEntryError {
    #[error("it is no entry: {reason}")]
    NotAnEntry { reason: String },
    #[error("the entry {number} cannot be written: {reason}")]
    NotWritten { number: EntryNumber, reason: String },
}

/// The columns of an entry, but its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EntryRow {
    pub(crate) at: String,
    /// The document.
    pub(crate) entry: String,
}

/// The row of `entry`. The same entry has the same row.
pub(crate) fn write(entry: &Entry) -> Result<EntryRow, KeptEntryError> {
    let mut document = Vec::new();
    let mut serializer = serde_json::Serializer::new(&mut document);
    let not_written = |reason: String| KeptEntryError::NotWritten {
        number: entry.number,
        reason,
    };
    KeptHappened::serialize(&entry.happened, &mut serializer)
        .map_err(|error| not_written(place_of(&error)))?;
    Ok(EntryRow {
        at: entry.at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
        entry: String::from_utf8(document).map_err(|error| not_written(error.to_string()))?,
    })
}

/// The entry `number`, of which `row` is the row.
pub(crate) fn read(number: EntryNumber, row: &EntryRow) -> Result<Entry, KeptEntryError> {
    let mut document = serde_json::Deserializer::from_str(&row.entry);
    let happened = KeptHappened::deserialize(&mut document).map_err(damaged)?;
    document.end().map_err(damaged)?;
    Ok(Entry {
        number,
        at: read_moment(&row.at)?,
        happened,
    })
}

/// The moment in the column `at`.
pub(crate) fn read_moment(at: &str) -> Result<DateTime<Utc>, KeptEntryError> {
    let at = DateTime::parse_from_rfc3339(at).map_err(|_| not_an_entry("its moment is none"))?;
    Ok(at.to_utc())
}

fn damaged(error: serde_json::Error) -> KeptEntryError {
    not_an_entry(place_of(&error))
}

fn not_an_entry(error: impl ToString) -> KeptEntryError {
    KeptEntryError::NotAnEntry {
        reason: error.to_string(),
    }
}

/// How an optional value is written, of a type that `$kept` says how to write.
macro_rules! optional {
    ($module:ident: $type:ty, $kept:literal) => {
        mod $module {
            use serde::{Deserialize, Deserializer, Serialize, Serializer};

            use super::*;

            #[derive(Serialize)]
            struct Written<'a>(#[serde(with = $kept)] &'a $type);

            #[derive(Deserialize)]
            struct Read(#[serde(with = $kept)] $type);

            pub(super) fn serialize<S: Serializer>(
                value: &Option<$type>,
                serializer: S,
            ) -> Result<S::Ok, S::Error> {
                value.as_ref().map(Written).serialize(serializer)
            }

            pub(super) fn deserialize<'de, D: Deserializer<'de>>(
                deserializer: D,
            ) -> Result<Option<$type>, D::Error> {
                let read = Option::<Read>::deserialize(deserializer)?;
                Ok(read.map(|Read(value)| value))
            }
        }
    };
}

optional!(optional_actor: Actor, "KeptActor");
optional!(optional_subject: Subject, "KeptSubject");
optional!(optional_points: Points, "KeptPoints");
optional!(optional_waits_for: WaitsFor, "KeptWaitsFor");

#[derive(Serialize, Deserialize)]
#[serde(remote = "Happened", deny_unknown_fields)]
struct KeptHappened {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "optional_actor"
    )]
    actor: Option<Actor>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "optional_subject"
    )]
    subject: Option<Subject>,
    #[serde(with = "KeptKind")]
    kind: Kind,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Actor", rename_all = "kebab-case", deny_unknown_fields)]
enum KeptActor {
    Me,
    Daemon,
    Session { address: SessionAddress },
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Subject", rename_all = "kebab-case", deny_unknown_fields)]
enum KeptSubject {
    Forge {
        host: ForgeHost,
    },
    Change {
        repository: Repository,
        branch: BranchName,
    },
    Workspace {
        address: WorkspaceAddress,
    },
    Session {
        id: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<SessionAddress>,
    },
    Message {
        id: MessageId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        safehouse: Option<SafehouseId>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Kind", rename_all = "kebab-case", deny_unknown_fields)]
enum KeptKind {
    ForgeAsked {
        #[serde(with = "KeptForgeQuestion")]
        question: ForgeQuestion,
        #[serde(with = "KeptAskedBecause")]
        because: AskedBecause,
        took_ms: u64,
        #[serde(with = "KeptAskOutcome")]
        outcome: AskOutcome,
    },
    ChangeAppeared,
    ChangeMoved {
        #[serde(with = "KeptHead")]
        head: Head,
        from: CommitId,
        to: CommitId,
    },
    ChangeLeft,
    VerdictGiven {
        #[serde(with = "KeptReviewNumber")]
        review: ReviewNumber,
        #[serde(with = "KeptVerdict")]
        verdict: Verdict,
    },
    PullRequestChanged {
        number: ItemNumber,
        #[serde(with = "KeptPullRequestBecame")]
        became: PullRequestBecame,
    },
    WorkspacePlaced,
    WorkspaceAdopted,
    WorkspaceArchived,
    WorkspaceRemoved,
    WorkspaceWithdrawn,
    SessionStarted,
    SessionEnded,
    MainSessionNamed,
    SessionStatusChanged {
        #[serde(with = "KeptAgentStatus")]
        from: AgentStatus,
        #[serde(with = "KeptAgentStatus")]
        to: AgentStatus,
        became_at: DateTime<Utc>,
    },
    MessageSent {
        to: Address,
        #[serde(with = "KeptMessageKind")]
        of: MessageKind,
        /// Since version 21.
        #[serde(
            default = "not_known",
            skip_serializing_if = "is_not_known",
            with = "KeptRepliesTo"
        )]
        replies_to: RepliesTo,
    },
    MessageHandedOver {
        to: Address,
    },
    DaemonStarted {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_entry_at: Option<DateTime<Utc>>,
    },
    EventsMissed {
        events: u64,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "AgentStatus", rename_all = "kebab-case", deny_unknown_fields)]
enum KeptAgentStatus {
    NoStatus,
    Idle,
    Working,
    Done,
    Failed,
    Blocked {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "optional_waits_for"
        )]
        on: Option<WaitsFor>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "WaitsFor", rename_all = "kebab-case", deny_unknown_fields)]
enum KeptWaitsFor {
    Permission,
    Question,
    Login,
}

#[derive(Serialize, Deserialize)]
#[serde(
    remote = "ForgeQuestion",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
enum KeptForgeQuestion {
    PullRequests,
    Merges {
        branches: usize,
    },
    Number {
        number: ItemNumber,
        repositories: usize,
    },
    Titles {
        repositories: usize,
    },
    Text {
        number: ItemNumber,
        repository: Repository,
    },
    Content {
        number: ItemNumber,
        repository: Repository,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(
    remote = "AskedBecause",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
enum KeptAskedBecause {
    BeganToWork,
    PullRequestLookedAt,
    ToldToAsk,
    BranchesJoined,
    SomebodyWaits,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "AskOutcome", rename_all = "kebab-case", deny_unknown_fields)]
enum KeptAskOutcome {
    Answered {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "optional_points"
        )]
        points: Option<Points>,
    },
    NotSignedIn,
    MustWait {
        until: DateTime<Utc>,
    },
    Unreachable {
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "optional_points"
        )]
        points: Option<Points>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Points", deny_unknown_fields)]
struct KeptPoints {
    cost: u32,
    remaining: u32,
    limit: u32,
    resets_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Head", rename_all = "kebab-case", deny_unknown_fields)]
enum KeptHead {
    Local,
    Pushed,
}

#[derive(Serialize, Deserialize)]
#[serde(
    remote = "PullRequestBecame",
    rename_all = "kebab-case",
    deny_unknown_fields
)]
enum KeptPullRequestBecame {
    Came,
    Went,
    Merged {
        head: CommitId,
        at: DateTime<Utc>,
    },
    ChecksEnded {
        passed: u32,
        failed: u32,
        running: u32,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "ReviewNumber")]
struct KeptReviewNumber(u32);

#[derive(Serialize, Deserialize)]
#[serde(remote = "Verdict", rename_all = "kebab-case", deny_unknown_fields)]
enum KeptVerdict {
    Comment,
    Approve,
    RequestChanges,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "MessageKind", rename_all = "kebab-case", deny_unknown_fields)]
enum KeptMessageKind {
    Note,
    Escalation,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "RepliesTo", rename_all = "kebab-case")]
enum KeptRepliesTo {
    Message(MessageId),
    Nothing,
    /// An entry of before has no such key, and is written again as it was.
    #[serde(skip)]
    NotKnown,
}

fn not_known() -> RepliesTo {
    RepliesTo::NotKnown
}

fn is_not_known(replies_to: &RepliesTo) -> bool {
    match replies_to {
        RepliesTo::NotKnown => true,
        RepliesTo::Message(_) | RepliesTo::Nothing => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every entry of [`examples`](komrade_journal_conformance::examples), one on each line, as it is kept.
    const KEPT: &str = include_str!("kept_entry.jsonl");

    #[test]
    fn every_kind_with_every_value_is_kept_as_it_always_was() {
        let examples = komrade_journal_conformance::examples();
        assert_eq!(examples.len(), KEPT.lines().count());

        for (happened, document) in examples.into_iter().zip(KEPT.lines()) {
            let entry = Entry {
                number: EntryNumber::FIRST,
                at: "2026-12-28T13:58:02.418Z".parse().unwrap(),
                happened,
            };
            let row = EntryRow {
                at: "2026-12-28T13:58:02.418Z".to_owned(),
                entry: document.to_owned(),
            };
            assert_eq!(write(&entry).as_ref(), Ok(&row));
            assert_eq!(read(entry.number, &row), Ok(entry));
        }
    }

    #[test]
    fn the_reason_of_a_damaged_entry_says_where_and_not_what_stands_there() {
        for (at, entry) in [
            ("yesterday", r#"{"kind":"change-left"}"#),
            ("2026-12-28T13:58:02Z", r#"{"kind":"a-secret"}"#),
            (
                "2026-12-28T13:58:02Z",
                r#"{"kind":{"events-missed":{"events":"a-secret"}}}"#,
            ),
        ] {
            let row = EntryRow {
                at: at.to_owned(),
                entry: entry.to_owned(),
            };
            let reason = read(EntryNumber::FIRST, &row).unwrap_err().to_string();
            assert!(
                !reason.contains("secret") && !reason.contains(at),
                "{reason}"
            );
        }
    }

    #[test]
    fn what_this_build_does_not_know_is_no_entry() {
        let at = "2026-12-28T13:58:02Z";
        for (at, document) in [
            (at, "{}"),
            (at, "no document"),
            (at, r#"{"kind":"of-a-later-komrade"}"#),
            (at, r#"{"kind":"change-left"} and more"#),
            (at, r#"{"kind":"change-left","later":1}"#),
            (at, r#"{"kind":{"events-missed":{"events":3,"later":1}}}"#),
            ("yesterday", r#"{"kind":"change-left"}"#),
        ] {
            let row = EntryRow {
                at: at.to_owned(),
                entry: document.to_owned(),
            };
            assert!(read(EntryNumber::FIRST, &row).is_err(), "{row:?}");
        }
    }
}
