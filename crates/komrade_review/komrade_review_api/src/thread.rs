//! What I wrote on the code of a change, as it travels: its threads, where each sits and how it stands.

use std::fmt;

use komrade_kernel::{MessageId, SessionId};
use serde::{Deserialize, Serialize};

use crate::Timestamp;

/// What I wrote about a change. With `serde`, its `state` key names it: `{ "state": "loading" }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Threads {
    /// It is read where it is kept once somebody looks at the files of the change.
    #[default]
    Loading,
    Ready {
        /// By the number of each.
        threads: Vec<ThreadNow>,
    },
    /// It could not be read. It is kept all the same, and tried again when somebody starts to look at the change.
    NotRead,
}

/// A thread, and where it is in the files that the change has now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadNow {
    #[serde(flatten)]
    pub thread: Thread,
    pub sits: Sits,
}

/// Where a thread is now. With `serde`, its `state` key names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Sits {
    At {
        path: String,
        place: Place,
    },
    /// Its text is another one now, or it is not certain which one it is.
    Outdated {
        path: String,
    },
    /// Nothing stands in its place any more.
    Gone {
        path: String,
    },
    /// Its file is being read, or could not be.
    NotKnown,
}

/// A place in a file: lines at the head, lines at the base, or both.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<Span>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new: Option<Span>,
}

/// `count` lines from the line `start` on, or a part of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    /// The first line is 1.
    pub start: u32,
    pub count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Columns>,
}

/// From the column `first` of the first line to the column `last` of the last one, counted in code points from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Columns {
    pub first: u32,
    pub last: u32,
}

/// One thread: a comment of mine on a place of the code, with the replies to it.
///
/// It holds all that komrade needs to put it back after it went, so a client that undoes hands it back as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub id: u32,
    pub comment: Comment,
    /// What was said under it, the first one first. Mine that was not sent is one of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<Reply>,
    /// The number of the comment that this one asks for again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again: Option<u32>,
    pub stands: Stands,
    pub written: Written,
}

/// What a comment says: a stamp, words, or both, or a suggestion with or without words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// Its number within what I wrote about the change. An agent reads the same one.
    pub number: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<Stamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Words>,
    /// The lines that I would put in place of those that it is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<CodeLines>,
    pub at: Timestamp,
}

/// Words under the comment of a thread: `{ "number": 9, "by": { "session": "a1b2c3d4" }, "words": { "text": "…",
/// "given": "typed" }, "at": "2026-12-30T09:00:00Z" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    /// Its number, which no other reply and no comment on the change has.
    pub number: u32,
    pub by: ReplyBy,
    pub words: Words,
    pub at: Timestamp,
}

/// Who said it: `{ "who": "session", "session": "a1b2c3d4" }`, or `{ "who": "me", "state": "not-sent" }`.
///
/// The set is open: a writer that a client does not know reads as [`Unknown`](Self::Unknown), and the reply stays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "who", rename_all = "kebab-case")]
pub enum ReplyBy {
    Me(ReplyStands),
    Session {
        session: SessionId,
    },
    /// Somebody that this client does not know.
    #[serde(other)]
    Unknown,
}

/// How a reply of mine stands. With `serde`, its `state` key names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum ReplyStands {
    /// I can change it and take it off.
    NotSent,
    OnItsWay,
    Sent {
        /// The message that it went in. There is none when that was damaged.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<MessageId>,
    },
}

/// A stamp, with the sentence that it had when I set it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub kind: StampKind,
    pub sentence: String,
}

/// The set is open: a kind that a client does not know reads as [`Unknown`](Self::Unknown), and the thread stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StampKind {
    Delete,
    /// Delete on lines that the change took out.
    PutBack,
    Move,
    Bad,
    Overdone,
    Rename,
    Test,
    Why,
    ProveIt,
    Keep,
    /// A kind that this client does not know. Nobody can set it.
    #[serde(other)]
    Unknown,
}

/// What somebody wrote, or what I said aloud.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    pub text: WrittenText,
    pub given: Given,
}

/// How words were given. What was spoken may have a name spelled wrong.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Given {
    #[default]
    Typed,
    Spoken,
}

/// A text that somebody wrote. Its `Debug` says only how long it is. With `serde` it is that text.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WrittenText(String);

impl WrittenText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Debug for WrittenText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WrittenText({} bytes)", self.0.len())
    }
}

/// How a comment stands. With `serde`, its `state` key names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Stands {
    /// I can change it and take it off.
    NotSent,
    OnItsWay,
    Sent {
        /// The message that it went in. There is none when that was damaged.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<MessageId>,
    },
    Resolved {
        by: ResolvedBy,
        at: Timestamp,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<MessageId>,
    },
}

/// Who resolved a comment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResolvedBy {
    Me,
    Session(SessionId),
    /// The code says that it is done.
    Itself,
}

/// The code that a thread was written on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    /// The head that was on the screen, and the commit that it was compared with.
    pub head: String,
    /// Which head of the change that was.
    pub of_head: ChangeHead,
    pub base: String,
    pub path: String,
    pub at_base: AtBase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old: Option<WrittenLines>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new: Option<WrittenLines>,
}

/// One of the two heads that a change can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeHead {
    /// The head commit of its pull request, as its forge has it.
    Pushed,
    /// The commit that a checkout on the daemon's machine has its branch at.
    Local,
}

/// What the file was at the base.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AtBase {
    SamePath,
    RenamedFrom(String),
    /// The change made it.
    Nothing,
}

/// The lines of one side that a thread was written on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenLines {
    #[serde(flatten)]
    pub span: Span,
    pub text: CodeLines,
    /// Up to three lines before them, and after them.
    pub before: CodeLines,
    pub after: CodeLines,
    /// How the lines are found again.
    pub clues: Vec<Clue>,
    /// How often the lines before them, and after them, stood in the file.
    pub before_stood: u32,
    pub after_stood: u32,
    /// The hash of the whole file, in hexadecimal digits.
    pub file: String,
}

/// What told lines apart from every other place of their file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Clue {
    /// They stood there once.
    Once,
    /// Nothing else stood between the same lines.
    Place,
    /// The lines before them and after them stood together nowhere.
    Apart,
}

/// Lines of code. Code is nobody's business but its reader's, so its `Debug` says only how many there are.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CodeLines(pub Vec<String>);

impl fmt::Debug for CodeLines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CodeLines({} lines)", self.0.len())
    }
}
