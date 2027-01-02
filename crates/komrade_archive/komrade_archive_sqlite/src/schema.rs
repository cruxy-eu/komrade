//! The tables of the archive, as the steps that bring an archive from one version to the next.
//!
//! An archive says its version in the `user_version` of SQLite, which is 0 where nobody set it: that is what komrade
//! v0.1.0 wrote, and what the builds after it wrote before an archive had a version.
//!
//! A step never changes once a release has it. What a table becomes is a new step at the end of [`STEPS`].

/// What brings an archive from the version before to `version`. It is taken whole or not at all.
pub(crate) struct Step {
    pub(crate) version: i64,
    /// One SQL statement each.
    pub(crate) statements: &'static [&'static str],
}

/// Every step, in order: the first brings an archive to version 1, and each next one a version further.
pub(crate) const STEPS: &[Step] = &[
    Step {
        version: 1,
        // An archive with no version has some of these tables, or all.
        statements: &[
            KNOWN_PULL_REQUESTS,
            CHANGE_MARKS,
            FLEET_DIRECTORY,
            WORKSPACES,
            WORKSPACES_FORGOTTEN,
        ],
    },
    Step {
        version: SESSIONS_SINCE,
        statements: &[SESSIONS],
    },
    Step {
        version: POLLING_SINCE,
        statements: &[POLLING],
    },
    Step {
        version: 4,
        statements: &[WORKSPACE_LAYOUTS],
    },
    Step {
        version: 5,
        statements: &[SESSIONS_TOKEN_KEY],
    },
    Step {
        version: 6,
        statements: &[
            MAIL_BOOK,
            MAIL_MESSAGES,
            "CREATE INDEX mail_messages_by_id ON mail_messages (id)",
            "CREATE INDEX mail_messages_by_safehouse ON mail_messages (safehouse)",
            "CREATE INDEX mail_messages_by_request ON mail_messages (writer, request)",
            "CREATE INDEX mail_messages_by_sender ON mail_messages (sender)",
            "CREATE INDEX mail_messages_by_recipient ON mail_messages (recipient)",
            MAILBOXES,
        ],
    },
    Step {
        version: 7,
        // Whose the mail of before is was not kept with it, only what they were called then. The next session with that
        // name would read it, so it is let go: the copy that is made before this step has it. The book stays, so no
        // number is given twice.
        statements: &[
            "DROP TABLE mail_messages",
            "DROP TABLE mailboxes",
            MAIL_MESSAGES_WITH_HOLDER,
            "CREATE INDEX mail_messages_by_id ON mail_messages (id)",
            "CREATE INDEX mail_messages_by_safehouse ON mail_messages (safehouse)",
            "CREATE INDEX mail_messages_by_request ON mail_messages (writer, request)",
            "CREATE INDEX mail_messages_by_holder ON mail_messages (holder)",
            "CREATE INDEX mail_messages_by_sender ON mail_messages (sender)",
            "CREATE INDEX mail_messages_by_recipient ON mail_messages (recipient)",
            MAILBOXES_OF_HOLDERS,
        ],
    },
    Step {
        version: 8,
        // The entries of a mailbox did not say who wrote each message, and an answer could have a subject: such a mailbox
        // and such an answer would count as damaged for ever. So that mail is let go, as in the step before.
        statements: &[
            "DELETE FROM mail_messages",
            "DELETE FROM mailboxes",
            WORKSPACES_FORGOTTEN_PLACED_AT,
        ],
    },
    Step {
        version: 9,
        // A question that was read says by whom now. In my mailbox and in that of a session it is whoever has it. Which
        // session read one to a workspace was not kept. No session has the ID that is written there, so the main one of
        // now is handed the question once more, when somebody waits for the answer.
        statements: &[r#"UPDATE mailboxes SET mailbox = replace(
                mailbox,
                '"read":"read"',
                '"read":{"read":{"by":"' ||
                    CASE WHEN holder LIKE 'workspace:%' THEN 'session:not-kept' ELSE holder END || '"}}'
            )"#],
    },
    Step {
        version: 10,
        statements: &[JOURNAL_BOOK, JOURNAL_ENTRIES],
    },
    Step {
        version: 11,
        statements: &[
            QUESTIONS,
            "CREATE INDEX questions_by_end ON questions (over_at, id)",
        ],
    },
    Step {
        version: 12,
        // A message is a note or an escalation now, and a mailbox has what nobody read alone. The mail of before had
        // questions, with what they were asked and who had to answer: it is let go, as in version 8. The journal still
        // says that each was sent.
        statements: &[
            "DELETE FROM mail_messages",
            "DELETE FROM mailboxes",
            r#"UPDATE journal_entries SET entry = replace(replace(replace(replace(
                entry,
                '"of":"question"', '"of":"note"'),
                '"of":"answer"', '"of":"note"'),
                '"of":"taken-back"', '"of":"note"'),
                '"of":"went-on"', '"of":"note"')
                WHERE entry LIKE '%"message-sent":%'"#,
        ],
    },
    Step {
        version: 13,
        statements: &[REVIEW_LOGS],
    },
    Step {
        version: 14,
        // A question that is over can have another answer in the place of the first one. No row changes: the version keeps a
        // build that cannot read such a question from the archive.
        statements: &[],
    },
    Step {
        version: 15,
        // The marks of a change have the seen mark and the viewed marks from here on, in the document they had. A build
        // from before reads that document too, and would write it back without them.
        statements: &[],
    },
    Step {
        version: 16,
        // The journal has a question of its own for what a pull request says in full from here on, which a build from before
        // cannot read.
        statements: &[KNOWN_CONTENT],
    },
    Step {
        version: 17,
        statements: &[KEPT_DIFFS],
    },
    Step {
        version: 18,
        // A session says when its first agent ran and when I named it the main one, in the document it had. A build from
        // before would write that document back without them. The journal has an entry of its own for the second.
        statements: &[],
    },
    Step {
        version: 19,
        // A review log has the finished reviews from here on, in the document it had, which a build from before cannot read.
        statements: &[],
    },
    Step {
        version: 20,
        // A question may have the code that it is about, in the document it had, which a build from before cannot read.
        statements: &[],
    },
    Step {
        version: 21,
        // An entry of a message says which one it replies to from here on, which a build from before cannot read. Those that
        // are there do not say it: the mail has it only of messages that it still keeps.
        statements: &[],
    },
    Step {
        version: 22,
        statements: &[QUESTIONS_DELETED],
    },
];

/// The version that has the sessions. The step to it also takes over those that were kept in files before, in the same
/// transaction, so an archive of this version has them, and never takes them over again.
pub(crate) const SESSIONS_SINCE: i64 = 2;

/// The version that has what the daemon was last told to poll. The step to it takes that over from its file, as the
/// step to [`SESSIONS_SINCE`] does the sessions.
pub(crate) const POLLING_SINCE: i64 = 3;

/// The version that `steps` bring an archive to.
pub(crate) fn newest(steps: &[Step]) -> i64 {
    steps.last().map_or(0, |step| step.version)
}

/// The IDs of the questions that I deleted, so that none of them is asked again.
const QUESTIONS_DELETED: &str = "CREATE TABLE questions_deleted (
    id TEXT PRIMARY KEY
)";

/// The document of each root of review's known pull requests, under the host of its forge.
const KNOWN_PULL_REQUESTS: &str = "CREATE TABLE IF NOT EXISTS review_known_pull_requests (
    host TEXT PRIMARY KEY,
    root TEXT NOT NULL
)";

/// The document of the marks of each change, under its repository and its branch.
const CHANGE_MARKS: &str = "CREATE TABLE IF NOT EXISTS review_change_marks (
    repository TEXT NOT NULL,
    branch TEXT NOT NULL,
    root TEXT NOT NULL,
    PRIMARY KEY (repository, branch)
)";

/// The document of the fleet directory, in one row.
const FLEET_DIRECTORY: &str = "CREATE TABLE IF NOT EXISTS fleet_directory (
    id INTEGER PRIMARY KEY,
    root TEXT NOT NULL
)";

/// The table of this store: the document of each workspace under its address, and none where one was removed.
pub(crate) const WORKSPACES: &str = "CREATE TABLE IF NOT EXISTS workspaces (
    address TEXT PRIMARY KEY,
    project TEXT NOT NULL,
    root TEXT
)";

/// The directory of each workspace that was forgotten and stayed on the disk. A row counts only while the one of its
/// address in `workspaces` holds nothing.
pub(crate) const WORKSPACES_FORGOTTEN: &str = "CREATE TABLE IF NOT EXISTS workspaces_forgotten (
    address TEXT PRIMARY KEY,
    project TEXT NOT NULL,
    directory TEXT NOT NULL
)";

/// When each was placed. Those that were forgotten before hold nothing there, and neither did their records.
pub(crate) const WORKSPACES_FORGOTTEN_PLACED_AT: &str =
    "ALTER TABLE workspaces_forgotten ADD COLUMN placed_at TEXT";

/// The record of each session of this machine, under its ID.
const SESSIONS: &str = "CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    root TEXT NOT NULL
)";

/// The document of what the daemon was last told to poll, in one row.
const POLLING: &str = "CREATE TABLE polling (
    id INTEGER PRIMARY KEY,
    root TEXT NOT NULL
)";

/// The document of how the panes of each workspace are laid out, under its address. A row goes in one transaction with
/// what `workspaces` holds of that workspace.
const WORKSPACE_LAYOUTS: &str = "CREATE TABLE workspace_layouts (
    address TEXT PRIMARY KEY,
    root TEXT NOT NULL
)";

/// The key that signs the tokens of the sessions, in one row.
const SESSIONS_TOKEN_KEY: &str = "CREATE TABLE sessions_token_key (
    id INTEGER PRIMARY KEY,
    key BLOB NOT NULL
)";

/// What the IDs of the messages are made from, in one row.
const MAIL_BOOK: &str = "CREATE TABLE mail_book (
    id INTEGER PRIMARY KEY,
    mark TEXT NOT NULL,
    last_number INTEGER NOT NULL
)";

/// The document of each message, with what it is looked up by, in the order in which this daemon kept them. That is not
/// the number in its ID once a message comes from another daemon. The writer is whoever sent it, whose address may change.
/// The body is the last column, so whoever reads the others does not read it.
const MAIL_MESSAGES: &str = "CREATE TABLE mail_messages (
    position INTEGER PRIMARY KEY,
    id TEXT NOT NULL,
    safehouse TEXT NOT NULL,
    writer TEXT NOT NULL,
    sender TEXT NOT NULL,
    recipient TEXT NOT NULL,
    request TEXT NOT NULL,
    message TEXT NOT NULL,
    body TEXT NOT NULL
)";

/// The document of each mailbox, under its address.
const MAILBOXES: &str = "CREATE TABLE mailboxes (
    address TEXT PRIMARY KEY,
    mailbox TEXT NOT NULL
)";

/// [`MAIL_MESSAGES`] with whose mailbox each went to, which stays the same when their address changes. `writer` and
/// `holder` are `me`, or `session:` and its ID; `sender` and `recipient` are what they were called.
const MAIL_MESSAGES_WITH_HOLDER: &str = "CREATE TABLE mail_messages (
    position INTEGER PRIMARY KEY,
    id TEXT NOT NULL,
    safehouse TEXT NOT NULL,
    writer TEXT NOT NULL,
    sender TEXT NOT NULL,
    holder TEXT NOT NULL,
    recipient TEXT NOT NULL,
    request TEXT NOT NULL,
    message TEXT NOT NULL,
    body TEXT NOT NULL
)";

/// The document of each mailbox, under its holder.
const MAILBOXES_OF_HOLDERS: &str = "CREATE TABLE mailboxes (
    holder TEXT PRIMARY KEY,
    mailbox TEXT NOT NULL
)";

/// What tells the journal from every other one, in one row.
const JOURNAL_BOOK: &str = "CREATE TABLE journal_book (
    id INTEGER PRIMARY KEY,
    journal TEXT NOT NULL
)";

/// The document of each entry of the journal under its number, with when it happened.
const JOURNAL_ENTRIES: &str = "CREATE TABLE journal_entries (
    number INTEGER PRIMARY KEY,
    at TEXT NOT NULL,
    entry TEXT NOT NULL
)";

/// The document of each question under its ID, from the moment it is asked, with when it was over once it is.
const QUESTIONS: &str = "CREATE TABLE questions (
    id TEXT PRIMARY KEY,
    over_at TEXT,
    question TEXT NOT NULL
)";

/// The document of what I wrote about each change, under its repository and its branch, with since when that is gone,
/// while it is.
const REVIEW_LOGS: &str = "CREATE TABLE review_logs (
    repository TEXT NOT NULL,
    branch TEXT NOT NULL,
    gone_since TEXT,
    root TEXT NOT NULL,
    PRIMARY KEY (repository, branch)
)";

/// The document of what a forge last said of each pull request in full, under its repository and its number, with when it
/// was read.
const KNOWN_CONTENT: &str = "CREATE TABLE review_known_content (
    repository TEXT NOT NULL,
    number INTEGER NOT NULL,
    read_at TEXT NOT NULL,
    root TEXT NOT NULL,
    PRIMARY KEY (repository, number)
)";

/// The document of each diff that a review names, under the hash of what it holds.
const KEPT_DIFFS: &str = "CREATE TABLE review_kept_diffs (
    state TEXT PRIMARY KEY,
    root TEXT NOT NULL
)";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_goes_one_version_further() {
        let versions: Vec<i64> = STEPS.iter().map(|step| step.version).collect();

        assert_eq!(versions, (1..=newest(STEPS)).collect::<Vec<_>>());
    }
}
