//! What the database keeps of an entry of the journal, as a document of its own, and how it is read back.
//!
//! The number and the moment of an entry stand in columns next to the document, and nowhere in it. Its kind is a part of
//! the document by itself, so no key of a kind can be taken for one of the entry.
//!
//! Each type here says how the one of the journal that it names is written. A part that is added there does not compile
//! until it is here too.

use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use komrade_journal::{
    Actor, AgentStatus, AskOutcome, AskedBecause, Entry, EntryNumber, ForgeQuestion, Happened,
    Head, Kind, MessageKind, Points, PullRequestBecame, Subject, WaitsFor,
};
use komrade_kernel::{
    Address, BranchName, CommitId, ForgeHost, ItemNumber, MessageId, Repository, SafehouseId,
    SessionAddress, SessionId, WorkspaceAddress,
};
use serde::{Deserialize, Serialize};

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
        .map_err(|error| not_written(error.to_string()))?;
    Ok(EntryRow {
        at: entry.at.to_rfc3339_opts(SecondsFormat::AutoSi, true),
        entry: String::from_utf8(document).map_err(|error| not_written(error.to_string()))?,
    })
}

/// The entry `number`, of which `row` is the row.
pub(crate) fn read(number: EntryNumber, row: &EntryRow) -> Result<Entry, KeptEntryError> {
    let mut document = serde_json::Deserializer::from_str(&row.entry);
    let happened = KeptHappened::deserialize(&mut document).map_err(not_an_entry)?;
    document.end().map_err(not_an_entry)?;
    Ok(Entry {
        number,
        at: read_moment(&row.at)?,
        happened,
    })
}

/// The moment in the column `at`.
pub(crate) fn read_moment(at: &str) -> Result<DateTime<Utc>, KeptEntryError> {
    let at = DateTime::parse_from_rfc3339(at).map_err(not_an_entry)?;
    Ok(at.to_utc())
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

mod milliseconds {
    use chrono::TimeDelta;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(
        took: &TimeDelta,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(took.num_milliseconds())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<TimeDelta, D::Error> {
        let took = i64::deserialize(deserializer)?;
        TimeDelta::try_milliseconds(took)
            .ok_or_else(|| serde::de::Error::custom("it took longer than can be"))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Happened")]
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
#[serde(remote = "Actor", rename_all = "kebab-case")]
enum KeptActor {
    Me,
    Daemon,
    Session { address: SessionAddress },
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Subject", rename_all = "kebab-case")]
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
#[serde(remote = "Kind", rename_all = "kebab-case")]
enum KeptKind {
    ForgeAsked {
        #[serde(with = "KeptForgeQuestion")]
        question: ForgeQuestion,
        #[serde(with = "KeptAskedBecause")]
        because: AskedBecause,
        #[serde(rename = "took_ms", with = "milliseconds")]
        took: TimeDelta,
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
    },
    MessageHandedOver {
        to: Address,
    },
    EventsMissed {
        events: u64,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "AgentStatus", rename_all = "kebab-case")]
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
#[serde(remote = "WaitsFor", rename_all = "kebab-case")]
enum KeptWaitsFor {
    Permission,
    Question,
    Login,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "ForgeQuestion", rename_all = "kebab-case")]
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
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "AskedBecause", rename_all = "kebab-case")]
enum KeptAskedBecause {
    BeganToWork,
    PullRequestLookedAt,
    ToldToAsk,
    BranchesJoined,
    SomebodyWaits,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "AskOutcome", rename_all = "kebab-case")]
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
#[serde(remote = "Points")]
struct KeptPoints {
    cost: u32,
    remaining: u32,
    limit: u32,
    resets_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Head", rename_all = "kebab-case")]
enum KeptHead {
    Local,
    Pushed,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "PullRequestBecame", rename_all = "kebab-case")]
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
#[serde(remote = "MessageKind", rename_all = "kebab-case")]
enum KeptMessageKind {
    Note,
    Question,
    Answer,
    Escalation,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(actor: Option<Actor>, subject: Option<Subject>, kind: Kind) -> Entry {
        Entry {
            number: EntryNumber::FIRST,
            at: "2026-12-28T13:58:02.418Z".parse().unwrap(),
            happened: Happened {
                actor,
                subject,
                kind,
            },
        }
    }

    #[test]
    fn an_entry_is_kept_as_this_row() {
        let resets_at = "2026-12-28T14:00:00Z".parse().unwrap();
        let asked = Kind::ForgeAsked {
            question: ForgeQuestion::Merges { branches: 7 },
            because: AskedBecause::ToldToAsk,
            took: TimeDelta::milliseconds(412),
            outcome: AskOutcome::Answered {
                points: Some(Points {
                    cost: 1,
                    remaining: 4_821,
                    limit: 5_000,
                    resets_at,
                }),
            },
        };
        let host = "github.com".parse().unwrap();
        let blocked = Kind::SessionStatusChanged {
            from: AgentStatus::Working,
            to: AgentStatus::Blocked {
                on: Some(WaitsFor::Permission),
            },
            became_at: resets_at,
        };
        let id = "a1b2c3d4".into();
        for (entry, document) in [
            (
                entry(Some(Actor::Daemon), Some(Subject::Forge { host }), asked),
                r#"{"actor":"daemon","subject":{"forge":{"host":"github.com"}},"kind":{"forge-asked":{"question":{"merges":{"branches":7}},"because":"told-to-ask","took_ms":412,"outcome":{"answered":{"points":{"cost":1,"remaining":4821,"limit":5000,"resets_at":"2026-12-28T14:00:00Z"}}}}}}"#,
            ),
            (
                entry(None, Some(Subject::Session { id, address: None }), blocked),
                r#"{"subject":{"session":{"id":"a1b2c3d4"}},"kind":{"session-status-changed":{"from":"working","to":{"blocked":{"on":"permission"}},"became_at":"2026-12-28T14:00:00Z"}}}"#,
            ),
            (
                entry(None, None, Kind::ChangeLeft),
                r#"{"kind":"change-left"}"#,
            ),
        ] {
            let row = EntryRow {
                at: "2026-12-28T13:58:02.418Z".to_owned(),
                entry: document.to_owned(),
            };
            assert_eq!(write(&entry).as_ref(), Ok(&row));
            assert_eq!(read(entry.number, &row), Ok(entry));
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
