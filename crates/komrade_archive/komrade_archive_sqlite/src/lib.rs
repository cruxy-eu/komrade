//! The archive of a daemon in one SQLite database, `archive.db`: where it keeps what it must not lose.
//!
//! [`SqliteArchive::open`] opens the database at the path it is handed, and is the archive context of a
//! daemon over it: a store for each kind of aggregate root that a feature keeps.
//!
//! | Store | Fills | Keeps | In the table |
//! |---|---|---|---|
//! | [`SqliteKnownPullRequestsStore`] | `komrade_review::KnownPullRequestsStore` | What each forge last said: one root for each forge, by its host. | `review_known_pull_requests` |
//! | [`SqliteKnownContentStore`] | `komrade_review::KnownContentStore` | What a forge last said of each pull request in full: one root for each, by its repository and its number, with when it was read. | `review_known_content` |
//! | [`SqliteChangeMarksStore`] | `komrade_review::ChangeMarksStore` | The marks of each change: one root for each change, by its repository and its branch. | `review_change_marks` |
//! | [`SqliteReviewStore`] | `komrade_review::ReviewStore` | What I wrote about each change: one root for each, with since when the change is gone. | `review_logs` |
//! | [`SqliteDiffStore`] | `komrade_review::DiffStore` | The diffs that my reviews name: one root for each, by the hash of what it holds. | `review_kept_diffs` |
//! | [`SqliteDirectoryStore`] | `komrade_fleet::DirectoryStore` | This daemon's copy of the fleet directory: one root, in one row. | `fleet_directory` |
//! | [`SqlitePollingStore`] | `komrade_fleet::PollingStore` | What the daemon was last told to poll, in one row. | `polling` |
//! | [`SqliteWorkspaceStore`] | `komrade_workspaces::WorkspaceStore` | The workspaces of each project: one root for each, by its address, which stays when it is removed, and the directory of each that was only forgotten. | `workspaces`, `workspaces_forgotten` |
//! | [`SqliteLayoutStore`] | `komrade_workspaces::LayoutStore` | How the panes of each workspace are laid out: one root for each, by the address of its workspace, which goes with that. | `workspace_layouts` |
//! | [`SqliteSessionStore`] | `komrade_session::SessionStore` | The records of the sessions of this machine: one root for each, by its ID. | `sessions` |
//! | [`SqliteTokenKeyStore`] | `komrade_session::TokenKeyStore` | The key that signs the tokens of the sessions, in one row. | `sessions_token_key` |
//! | [`SqliteMailStore`] | `komrade_walkie_talkie::MailStore` | The mail: one row for each message, which is never written again, one root for each mailbox, by its holder, and what the IDs of the messages are made from. | `mail_messages`, `mailboxes`, `mail_book` |
//! | [`SqliteJournalStore`] | `komrade_journal::JournalStore` | The journal: one row for each entry, by its number, which is never written again, and what tells the journal from every other one. | `journal_entries`, `journal_book` |
//! | [`SqliteQuestionStore`] | `komrade_questions::QuestionStore` | The questions, open and over: one root for each, by its ID. | `questions` |
//!
//! A store works on whole roots. A root is one row, written as one JSON document that is this crate's own (the key is
//! its bytes),
//! so a save is one statement and a root is never kept in part.
//! A store checks nothing: it hands back what it was handed.
//! An implementation returns only the errors of its contract, and no error here names the database behind it:
//! what the database said is text in the field `reason`.
//!
//! The archive has a version, and `schema` holds the steps from each to the next. An archive of an earlier version is
//! copied, and then brought to the version of this build; one of a later version is refused and left as it is.
//! What a daemon kept in files before the archive had it is handed in as [`FormerFiles`], and taken over once.
//!
//! It does not build on `komrade-store-sqlite`, the factory's database of issues and counters:
//! the two stand side by side, and neither depends on the other.
//!
//! # IO
//!
//! This crate is part of the IO edge: it reads and writes one database file, and the copies of it.
//! What a root is as a document, and how one is read back, is sans-IO code, in `kept`, `kept_content`, `kept_marks`,
//! `kept_directory`, `kept_polling`, `kept_workspace`, `kept_layout`, `kept_session`, `kept_message`, `kept_mailbox`, `kept_entry` and `kept_question`, and
//! which tables each version has is in `schema`.

mod archive;
mod change_marks;
mod connection;
mod diffs;
mod document;
mod fleet_directory;
mod former;
mod former_files;
mod journal;
mod kept;
mod kept_content;
mod kept_diff;
mod kept_directory;
mod kept_entry;
mod kept_layout;
mod kept_mailbox;
mod kept_marks;
mod kept_message;
mod kept_polling;
mod kept_question;
mod kept_review_log;
mod kept_session;
mod kept_workspace;
mod known_content;
mod known_pull_requests;
mod layouts;
mod mail;
mod migration;
mod polling;
mod private;
mod questions;
mod review_logs;
mod schema;
mod sessions;
mod token_key;
mod workspaces;

pub use archive::{OpenArchiveError, SqliteArchive};
pub use change_marks::SqliteChangeMarksStore;
pub use diffs::SqliteDiffStore;
pub use fleet_directory::SqliteDirectoryStore;
pub use former_files::{FormerFiles, NoFormerFiles};
pub use journal::SqliteJournalStore;
pub use known_content::SqliteKnownContentStore;
pub use known_pull_requests::SqliteKnownPullRequestsStore;
pub use layouts::SqliteLayoutStore;
pub use mail::SqliteMailStore;
pub use polling::SqlitePollingStore;
pub use questions::SqliteQuestionStore;
pub use review_logs::SqliteReviewStore;
pub use sessions::SqliteSessionStore;
pub use token_key::SqliteTokenKeyStore;
pub use workspaces::SqliteWorkspaceStore;
