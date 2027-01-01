//! What changes hold, to show without a daemon: the content of each change of the inbox that the app holds
//! itself, as review would say it on the stream of that change, with names that are nobody's.
//!
//! A change is named as it is anywhere, by its [`ChangeRef`]. The first of them is the change of the mockup
//! `docs/specs/pr-review-v2.html`, with a file that is new, one that is gone, one that moved, and lines that are
//! new since my last look.

use chrono::TimeDelta;
use komrade_control_api::{Change, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_shell::{ChangeRef, FilePath};
use komrade_kernel::{Repository, SessionId};
use komrade_review_api::{
    AddComment, AtBase, ChangeHead, Changed, CodeLines, Columns, Comment, DraftError, EndSending,
    FinishedReview, Given, NamedThread, Place, Reply, ReplyBy, ResolvedBy, ReviewedDiff, Says,
    Sending, SendingEnded, Sits, Span, Stamp, StampKind, Stands, Thread, ThreadNow, Threads,
    Timestamp, Verdict, Words, Written, WrittenLines, WrittenText,
};
use komrade_review_api::{
    ChangeContent, ChangeFiles, ChangeSummary, ChangedFile, ContentChange, FileAtHead, FileMarks,
    FileSince, FileStatus as WireStatus, FileText, FilesAtHead, FilesMarked, HeadsNow, LineRange,
    MarkViewed, SeenMark, SinceSeen, UnmarkViewed, ViewState,
};
use komrade_review_api::{
    Check, CheckState, Checks, ContentState, ForgeError, ForgeVerdict, Happened, HeadChecks,
    ItemText, LongText, Opened, PullRequestContent, ReadContent, Shown, Timeline, TimelineEntry,
    WhyNotRead,
};
use komrade_review_diff::{FileStatus, Layout, LineKind, Patch};
use komrade_workspaces_api::FileList;

use crate::{
    ChangeMark, ChangeMessage, FilesMessage, Finish, Mailed, MarkWas, NotWritten, Side, Since,
    Take, Write, Wrote, undoing,
};

const GADGETS: &str = "example.com/acme/gadgets";
const GIZMOS: &str = "example.com/acme/gizmos";
const WIDGETS: &str = "example.com/acme/widgets";

/// The diff of each change, by its repository and its branch.
const PATCHES: [(&str, &str, &str); 14] = [
    (
        GADGETS,
        "feature/api/operations",
        include_str!("../fixtures/operations.patch"),
    ),
    (
        GADGETS,
        "feature/orders/parcels",
        include_str!("../fixtures/parcels.patch"),
    ),
    (
        GADGETS,
        "feature/orders/poll",
        include_str!("../fixtures/poll.patch"),
    ),
    (
        GADGETS,
        "feature/daemon/mount-orders",
        include_str!("../fixtures/mount.patch"),
    ),
    (
        GADGETS,
        "fix/list/selection",
        include_str!("../fixtures/selection.patch"),
    ),
    (
        GADGETS,
        "chore/deps/parser",
        include_str!("../fixtures/deps.patch"),
    ),
    (
        GIZMOS,
        "feature/fetch/fail",
        include_str!("../fixtures/fetch.patch"),
    ),
    (
        GIZMOS,
        "feature/ui/armed-failures",
        include_str!("../fixtures/armed.patch"),
    ),
    (
        GIZMOS,
        "refactor/api/revision",
        include_str!("../fixtures/revision.patch"),
    ),
    (
        WIDGETS,
        "fix/backup/resume",
        include_str!("../fixtures/backup.patch"),
    ),
    (
        WIDGETS,
        "docs/release-notes",
        include_str!("../fixtures/notes.patch"),
    ),
    (
        GIZMOS,
        "fix/links",
        include_str!("../fixtures/links-gizmos.patch"),
    ),
    (
        WIDGETS,
        "fix/links",
        include_str!("../fixtures/links-widgets.patch"),
    ),
    (
        SPIKE.0,
        SPIKE.1,
        include_str!("../fixtures/partitions.patch"),
    ),
];

/// The change that has no pull request, by its repository and its branch: its files are the ones of its checkout.
const SPIKE: (&str, &str) = (GIZMOS, "spike/partitions");

/// When the files of `change` were fetched from its checkout, when they are the ones of that.
fn fetched_at(change: &ChangeRef) -> Option<Timestamp> {
    let of = change.repository.to_string();
    ((of.as_str(), change.branch.as_str()) == SPIKE)
        .then(|| "2026-11-30T13:58:00Z".parse().expect("a moment"))
}

/// The files that git tracks in each repository, by its name. The ones that a change makes are listed with it.
const TRACKED: [(&str, &[&str]); 3] = [
    (
        "gadgets",
        &[
            ".github/workflows/ci.yml",
            ".gitignore",
            "Cargo.lock",
            "Cargo.toml",
            "README.md",
            "docs/api.md",
            "docs/start.md",
            "gadgets_api/Cargo.toml",
            "gadgets_api/src/errors.rs",
            "gadgets_api/src/lib.rs",
            "gadgets_api/src/revision.rs",
            "gadgets_api/tests/serde.rs",
            "gadgets_server/Cargo.toml",
            "gadgets_server/src/main.rs",
            "gadgets_server/src/stream.rs",
            "gadgets_ui/src/list.rs",
            "rustfmt.toml",
        ],
    ),
    (
        "gizmos",
        &[
            "Cargo.toml",
            "README.md",
            "docs/fetch.md",
            "gizmos_ui/src/partitions.rs",
            "src/fetch.rs",
            "src/lib.rs",
            "src/revision.rs",
        ],
    ),
    (
        "widgets",
        &[
            "Cargo.toml",
            "README.md",
            "docs/backup.md",
            "docs/fetching.md",
            "src/backup/resume.rs",
            "src/lib.rs",
        ],
    ),
];

/// The files of a worktree of `repository`, as the first message of their stream.
pub fn files_of(repository: &Repository) -> FilesMessage {
    let mut tracked = TRACKED.into_iter();
    let paths = tracked.find(|(name, _)| *name == repository.name());
    let paths = paths.map_or(&[][..], |(_, paths)| paths);
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: FileList::Listed {
            paths: paths.iter().map(|path| (*path).to_owned()).collect(),
            left_out: 0,
        },
    })
}

/// The files that are new since my last look, of the changes I have seen: the repository and the branch, the path, and the
/// first and the last line of each run that the change adds, and of each that it removes.
const NEW: [NewFile; 4] = [
    NewFile {
        of: (GADGETS, "feature/api/operations"),
        path: "gadgets_api/src/revision.rs",
        added: &[(1, 38)],
        removed: &[],
    },
    NewFile {
        of: (GADGETS, "feature/api/operations"),
        path: "gadgets_api/tests/serde.rs",
        added: &[(32, 60)],
        removed: &[],
    },
    NewFile {
        of: (GADGETS, "feature/api/operations"),
        path: "gadgets_server/src/stream.rs",
        added: &[(39, 39), (41, 42), (46, 50)],
        removed: &[(43, 43)],
    },
    NewFile {
        of: (GIZMOS, "feature/fetch/fail"),
        path: "src/fetch.rs",
        added: &[(10, 15)],
        removed: &[],
    },
];

struct NewFile {
    of: (&'static str, &'static str),
    path: &'static str,
    added: &'static [(u32, u32)],
    removed: &'static [(u32, u32)],
}

/// The files of the first change that I viewed.
const VIEWED: [&str; 2] = ["Cargo.toml", "docs/api.md"];

/// The commits that every fixture is at: a head, and the commit it is compared with.
const HEAD: &str = "1111111111111111111111111111111111111111";
const BASE: &str = "0000000000000000000000000000000000000000";
/// The head that I saw of the changes that say what is new since then.
const SEEN_HEAD: &str = "3333333333333333333333333333333333333333";

/// What one change holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureChange {
    pub change: ChangeRef,
    /// The first message of its stream: its files at its head, each with its patch.
    pub message: ChangeMessage,
    /// What its stream says after that, of a change that I have seen: what is new in it since, and which files I viewed.
    pub marked: Option<ChangeMessage>,
}

/// What each change holds: what review would say on the stream of each.
pub fn changes() -> Vec<FixtureChange> {
    PATCHES
        .iter()
        .map(|(repository, branch, patch)| {
            let change = ChangeRef {
                repository: repository.parse().expect("a repository"),
                branch: (*branch).to_owned(),
            };
            let mut message = snapshot(patch);
            let mut marked = None;
            if let StreamMessage::Snapshot(snapshot) = &mut message {
                if let ChangeFiles::Ready(at) = &mut snapshot.state.files {
                    at.fetched_at = fetched_at(&change);
                    marked = marks_of((repository, branch), at);
                    if marked.is_some() {
                        at.marks.since = SinceSeen::Comparing;
                    }
                }
                let threads = threads_of(&change);
                snapshot.state.threads = Threads::Ready { threads };
            }
            FixtureChange {
                change,
                message,
                marked: marked.map(|marked| {
                    StreamMessage::Change(Change {
                        revision: Revision::new(2),
                        change: ContentChange::FilesMarked(marked),
                    })
                }),
            }
        })
        .collect()
}

/// How I stand with the files `at` of the change `of`, when I have seen it.
fn marks_of(of: (&str, &str), at: &FilesAtHead) -> Option<FilesMarked> {
    let new = |path: &str| NEW.iter().find(|new| new.of == of && new.path == path);
    if !NEW.iter().any(|new| new.of == of) {
        return None;
    }
    let runs = |runs: &[(u32, u32)]| {
        let runs = runs.iter().map(|&(first, last)| LineRange {
            start: first,
            count: last - first + 1,
        });
        runs.collect()
    };
    let files = at.files.iter().map(|file| match new(&file.path) {
        None => FileSince::Same,
        Some(new) => FileSince::New {
            added: runs(new.added),
            removed: runs(new.removed),
        },
    });
    let viewed = VIEWED
        .iter()
        .filter(|path| at.files.iter().any(|file| file.path == **path));
    Some(FilesMarked {
        head: at.head.clone(),
        base: at.base.clone(),
        fetched_at: at.fetched_at,
        marks: FileMarks {
            since: SinceSeen::Compared {
                files: files.collect(),
                left: Vec::new(),
            },
            viewed: viewed.map(|path| (*path).to_owned()).collect(),
        },
    })
}

/// What I wrote on the code of `change` before: on the first one stamps of each colour, on parts and on lines, and words
/// alone. Two of them were sent, of which an agent answered one, and two are resolved.
fn threads_of(change: &ChangeRef) -> Vec<ThreadNow> {
    if (
        change.repository.to_string().as_str(),
        change.branch.as_str(),
    ) != (GADGETS, "feature/api/operations")
    {
        return Vec::new();
    }
    let lines = |start, count| Span {
        start,
        count,
        columns: None,
    };
    let part = |line, first, last| Span {
        columns: Some(Columns { first, last }),
        ..lines(line, 1)
    };
    let new = |span| Place {
        old: None,
        new: Some(span),
    };
    let on_both = Place {
        old: Some(lines(5, 4)),
        new: Some(lines(5, 10)),
    };
    let revision = "gadgets_api/src/revision.rs";
    let written = [
        (
            "Cargo.toml",
            new(part(10, 12, 16)),
            Some(StampKind::Why),
            None,
        ),
        (
            "Cargo.toml",
            new(lines(16, 1)),
            None,
            Some("Is this used outside the client?"),
        ),
        ("docs/api.md", on_both, Some(StampKind::Overdone), None),
        (
            revision,
            new(part(12, 12, 19)),
            Some(StampKind::Rename),
            Some("Call it Version, as the docs do."),
        ),
        (revision, new(lines(15, 2)), Some(StampKind::Keep), None),
        (revision, new(lines(22, 5)), Some(StampKind::Test), None),
        // A long line, and lines that have one that was sent.
        (revision, new(lines(10, 1)), Some(StampKind::ProveIt), None),
        (revision, new(lines(22, 5)), Some(StampKind::Why), None),
        ("docs/api.md", new(lines(1, 1)), Some(StampKind::Move), None),
        (
            revision,
            new(lines(12, 1)),
            Some(StampKind::Bad),
            Some("A name says more than a number."),
        ),
    ];
    let threads = written.into_iter().zip(1..);
    let threads = threads.map(|((path, place, stamp, words), number)| {
        let says = Says {
            stamp,
            words: words.map(typed),
            suggestion: None,
        };
        let at = Timestamp::UNIX_EPOCH;
        let mut thread = thread(number, path, says, at);
        thread.written.old = place.old.map(|span| written_on(path, Side::Old, span));
        thread.written.new = place.new.map(|span| written_on(path, Side::New, span));
        let resolved = |by| Stands::Resolved {
            by,
            at,
            message: None,
        };
        match stamp {
            Some(StampKind::Keep) => thread.stands = Stands::Sent { message: None },
            Some(StampKind::Test) => {
                thread.stands = Stands::Sent { message: None };
                thread.replies.push(Reply {
                    number: 20,
                    by: ReplyBy::Session {
                        session: SessionId::from("a1b2c3d4"),
                    },
                    words: typed(
                        "Not yet. `a_later_revision_is_news` is new, in `gadgets_api/tests/revision.rs`: \
                         it fails when `next` gives the same number.",
                    ),
                    at,
                });
            }
            Some(StampKind::Move) => thread.stands = resolved(ResolvedBy::Me),
            Some(StampKind::Bad) => {
                let session = SessionId::from("gone");
                thread.stands = resolved(ResolvedBy::Session(session));
            }
            _ => {}
        }
        ThreadNow {
            thread,
            sits: Sits::At {
                path: path.to_owned(),
                place,
            },
        }
    });
    threads.collect()
}

/// The lines `span` of the file at `path` on `side` of the first change, as far as its diff has them.
fn written_on(path: &str, side: Side, span: Span) -> WrittenLines {
    let (_, _, patch) = PATCHES[0];
    let patch = Patch::parse(patch).expect("a patch");
    let file = patch.files().iter().find(|it| it.path() == path);
    let hunks = file.into_iter().flat_map(|file| file.hunks());
    let rows = hunks.flat_map(|hunk| hunk.laid_out(Layout::Split));
    let cells = rows.filter_map(|row| match side {
        Side::Old => row.old,
        Side::New | Side::Unified => row.new,
    });
    let is_in_it = |number| (span.start..span.start + span.count).contains(&number);
    let lines = cells.filter(|cell| is_in_it(cell.number));
    WrittenLines {
        span,
        text: CodeLines(lines.map(|cell| cell.text.to_owned()).collect()),
        before: CodeLines(Vec::new()),
        after: CodeLines(Vec::new()),
        clues: Vec::new(),
        before_stood: 0,
        after_stood: 0,
        file: String::new(),
    }
}

fn typed(text: &str) -> Words {
    Words {
        text: WrittenText::new(text),
        given: Given::Typed,
    }
}

fn stamp_of(kind: StampKind) -> Stamp {
    Stamp {
        kind,
        sentence: String::new(),
    }
}

fn thread(number: u32, path: &str, says: Says, at: Timestamp) -> Thread {
    let stamp = says.stamp.map(stamp_of);
    Thread {
        id: number,
        comment: Comment {
            number,
            stamp,
            words: says.words,
            suggestion: says.suggestion,
            at,
        },
        replies: Vec::new(),
        again: None,
        stands: Stands::NotSent,
        written: Written {
            head: HEAD.to_owned(),
            of_head: ChangeHead::Pushed,
            base: BASE.to_owned(),
            path: path.to_owned(),
            at_base: AtBase::SamePath,
            old: None,
            new: None,
        },
    }
}

/// What comes of sending what I wrote on the code.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SendingScene {
    /// The mail takes it.
    #[default]
    Sent,
    /// The mail refuses it.
    Refused,
    /// The file of a comment cannot be read, so nothing is handed over.
    NotRead,
}

/// What comes of putting back what I took off or replaced.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RestoringScene {
    #[default]
    Restored,
    /// Review holds no files of the change now, which passes.
    NoFiles,
    /// It is refused for good.
    Refused,
}

/// The review of a daemon that is not there: it does what I write on the code, and forgets it when the app quits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Desk {
    /// What is written on each change that was asked for, with where it is.
    threads: Vec<(ChangeRef, Vec<ThreadNow>)>,
    /// What was taken of a change, and did not end yet.
    on_its_way: Vec<(ChangeRef, Sending)>,
    messages: u32,
    /// How many reviews were finished.
    reviews: u32,
    sending: SendingScene,
    restoring: RestoringScene,
    /// How I stand with the files of each change that I marked something on.
    marks: Vec<(ChangeRef, FileMarks)>,
    /// The seen mark of each change that I marked as seen.
    seen: Vec<(ChangeRef, SeenMark)>,
    /// What was new on each of those that I had seen before, at [`SEEN_HEAD`].
    since_before: Vec<(ChangeRef, SinceSeen)>,
    /// The threads that went, each with where it was.
    went: Vec<ThreadNow>,
    /// How many messages of a stream it gave.
    messages_of_a_stream: u64,
}

impl Desk {
    /// One where `sending` comes of sending.
    pub fn that_sends(sending: SendingScene) -> Self {
        Self {
            sending,
            ..Self::default()
        }
    }

    /// One where `restoring` comes of putting something back.
    pub fn that_restores(restoring: RestoringScene) -> Self {
        Self {
            restoring,
            ..Self::default()
        }
    }

    /// Sets `mark` or takes it back, and says what the stream of its change says then.
    pub fn mark(&mut self, mark: ChangeMark) -> (ChangeRef, ChangeMessage, MarkWas) {
        let change = mark.change();
        let seen = self.seen.iter().position(|(it, _)| *it == change);
        let mut seen = seen.map(|at| self.seen.remove(at).1);
        let since = self.marks_on(&change).since.clone();
        if seen.is_none() && since != SinceSeen::NeverSeen {
            seen = Some(SeenMark {
                head: SEEN_HEAD.to_owned(),
                base: BASE.to_owned(),
            });
            self.since_before.push((change.clone(), since));
        }
        let since_before = self.since_before.iter().find(|(it, _)| *it == change);
        let since_before = since_before.map(|(_, since)| since.clone());
        let marks = self.marks_on(&change);
        let was = match &mark {
            ChangeMark::Seen(_)
            | ChangeMark::NotSeen(_)
            | ChangeMark::Read(_)
            | ChangeMark::NotRead(_) => MarkWas::Seen(seen.clone()),
            ChangeMark::Viewed(MarkViewed { path, .. })
            | ChangeMark::NotViewed(UnmarkViewed { path, .. }) => {
                MarkWas::Viewed(match marks.viewed.contains(path) {
                    true => ViewState::Viewed,
                    false => ViewState::NotViewed,
                })
            }
        };
        match mark {
            ChangeMark::NotSeen(_) => {
                seen = None;
                marks.since = SinceSeen::NeverSeen;
            }
            ChangeMark::Seen(it) => {
                let nothing_new = SinceSeen::Compared {
                    files: Vec::new(),
                    left: Vec::new(),
                };
                let before = since_before.filter(|_| it.head == SEEN_HEAD);
                marks.since = before.unwrap_or(nothing_new);
                seen = Some(SeenMark {
                    head: it.head,
                    base: it.base,
                });
            }
            ChangeMark::Viewed(it) => {
                marks.viewed.retain(|path| *path != it.path);
                marks.viewed.push(it.path);
            }
            // The card of the change says that, and not its files.
            ChangeMark::Read(_) | ChangeMark::NotRead(_) => {}
            ChangeMark::NotViewed(it) => marks.viewed.retain(|path| *path != it.path),
        }
        let marks = marks.clone();
        self.seen.extend(seen.map(|seen| (change.clone(), seen)));
        let message = self.next_message(ContentChange::FilesMarked(FilesMarked {
            head: HEAD.to_owned(),
            base: BASE.to_owned(),
            fetched_at: fetched_at(&change),
            marks,
        }));
        (change, message, was)
    }

    fn next_message(&mut self, change: ContentChange) -> ChangeMessage {
        self.messages_of_a_stream += 1;
        StreamMessage::Change(Change {
            // The first two are the ones of the change.
            revision: Revision::new(2 + self.messages_of_a_stream),
            change,
        })
    }

    /// What the stream of `change` says is written on it now. Of a comment that came back only that says where it is.
    pub fn threads_on(&mut self, change: &ChangeRef) -> ChangeMessage {
        let threads = self.of(change.clone()).clone();
        self.next_message(ContentChange::ThreadsChanged {
            threads: Threads::Ready { threads },
        })
    }

    fn marks_on(&mut self, change: &ChangeRef) -> &mut FileMarks {
        let there = self.marks.iter().position(|(it, _)| it == change);
        let at = there.unwrap_or_else(|| {
            let of_it = changes().into_iter().find(|it| it.change == *change);
            let marks = match of_it.and_then(|it| it.marked) {
                Some(StreamMessage::Change(Change {
                    change: ContentChange::FilesMarked(marked),
                    ..
                })) => marked.marks,
                _ => FileMarks::default(),
            };
            self.marks.push((change.clone(), marks));
            self.marks.len() - 1
        });
        &mut self.marks[at].1
    }

    /// Does `write` at `at`, and says what a daemon would.
    pub fn write(&mut self, write: Write, at: Timestamp) -> Result<Wrote, NotWritten> {
        let (repository, branch) = match &write {
            Write::Add(it) => (&it.repository, &it.branch),
            Write::Change(it) => (&it.repository, &it.branch),
            Write::Delete(it) => (&it.repository, &it.branch),
            Write::Restore(it) => (&it.repository, &it.branch),
            Write::Resolve(it) => (&it.repository, &it.branch),
            Write::Reopen(it) => (&it.repository, &it.branch),
            Write::Take(it) => (&it.change.repository, &it.change.branch),
            Write::Mail(it) => (&it.change.repository, &it.change.branch),
            Write::End(it) => (&it.repository, &it.branch),
            Write::Finish(it) => (&it.change.repository, &it.change.branch),
        };
        let change = ChangeRef {
            repository: repository.clone(),
            branch: branch.clone(),
        };
        let write = match write {
            Write::Take(take) => return self.take(take),
            Write::Mail(_) if self.sending == SendingScene::Refused => {
                let reason = "The workspace has no room for more mail.".to_owned();
                return Ok(Wrote::Mailed(Mailed::Refused { reason }));
            }
            Write::Mail(_) => {
                self.messages += 1;
                let message = format!("msg-0fface-{}", self.messages);
                let message = message.parse().expect("the ID of a message");
                return Ok(Wrote::Mailed(Mailed::Sent {
                    message,
                    nobody_reads: None,
                }));
            }
            Write::End(end) => return self.end(change, end),
            Write::Finish(finish) => return self.finish(*finish, at),
            Write::Restore(restore) => match self.restoring {
                RestoringScene::Restored => Write::Restore(restore),
                RestoringScene::NoFiles => {
                    return Err(NotWritten::Refused(DraftError::NoFiles));
                }
                RestoringScene::Refused => {
                    let comment = restore.thread.comment.number;
                    return Err(NotWritten::Refused(DraftError::NeverWent { comment }));
                }
            },
            write => write,
        };
        let went = match &write {
            Write::Restore(restore) => {
                let of_it = |it: &ThreadNow| it.thread.id == restore.thread.id;
                let at = self.went.iter().position(of_it);
                at.map(|at| self.went.remove(at))
            }
            _ => None,
        };
        // No number is given twice.
        let gone = self.went.iter().map(|it| it.thread.comment.number).max();
        let threads = self.of(change);
        let there = threads.iter().map(|it| it.thread.comment.number).max();
        let last = there.max(gone).unwrap_or(0);
        let says_another = |comment| NotWritten::Refused(DraftError::SaysAnother { comment });
        let no_comment = |comment| NotWritten::Refused(DraftError::NoSuchComment { comment });
        match write {
            Write::Add(add) => {
                let (changed, went) = added(threads, add, last + 1, at)?;
                self.went.extend(went);
                Ok(Wrote::Changed(Box::new(changed)))
            }
            Write::Restore(restore) => {
                let thread = *restore.thread;
                let sits = went.map_or(Sits::NotKnown, |it| it.sits);
                let is_there =
                    |it: &ThreadNow| it.sits == sits && it.thread.stands == Stands::NotSent;
                let there = threads.iter().position(is_there);
                if let Some(at) = there {
                    let stands = &threads[at].thread;
                    if restore.saw != undoing::there(stands) {
                        return Err(says_another(stands.comment.number));
                    }
                }
                let there = there.map(|there| threads.remove(there));
                threads.push(ThreadNow {
                    thread: thread.clone(),
                    sits,
                });
                let before = there.as_ref().map(|it| it.thread.clone());
                self.went.extend(there);
                Ok(Wrote::Changed(Box::new(Changed { thread, before })))
            }
            Write::Change(change) => {
                let number = change.comment;
                let mut there = threads.iter_mut().map(|it| &mut it.thread);
                let thread = there
                    .find(|it| it.comment.number == number)
                    .ok_or_else(|| no_comment(number))?;
                if change.saw != undoing::said(thread) {
                    return Err(says_another(number));
                }
                let before = thread.clone();
                thread.comment.words = change.says.words;
                thread.comment.suggestion = change.says.suggestion;
                thread.comment.stamp = change.says.stamp.map(stamp_of);
                Ok(Wrote::Changed(Box::new(Changed {
                    thread: thread.clone(),
                    before: Some(before),
                })))
            }
            Write::Delete(delete) => {
                let number = delete.comment;
                let mut there = threads.iter();
                let there = there.position(|it| it.thread.comment.number == number);
                let there = there.ok_or_else(|| no_comment(number))?;
                if delete.saw != undoing::said(&threads[there].thread) {
                    return Err(says_another(number));
                }
                let gone = threads.remove(there);
                self.went.push(gone.clone());
                Ok(Wrote::Deleted(Box::new(gone.thread)))
            }
            Write::Resolve(resolve) => {
                let mut there = threads.iter_mut().map(|it| &mut it.thread);
                let thread = match resolve.named {
                    NamedThread::Thread(thread) => there
                        .find(|it| it.id == thread)
                        .ok_or(NotWritten::Refused(DraftError::NoSuchThread { thread }))?,
                    NamedThread::Comment(comment) => there
                        .find(|it| it.comment.number == comment)
                        .ok_or_else(|| no_comment(comment))?,
                };
                thread.stands = Stands::Resolved {
                    by: ResolvedBy::Me,
                    at,
                    message: None,
                };
                Ok(Wrote::Resolved(Box::new(thread.clone())))
            }
            Write::Reopen(reopen) => {
                let id = reopen.thread;
                let there = threads.iter().find(|it| it.thread.id == id);
                let there =
                    there.ok_or(NotWritten::Refused(DraftError::NoSuchThread { thread: id }))?;
                let number = last + 1;
                let mut again = there.clone();
                again.thread.id = number;
                again.thread.again = Some(again.thread.comment.number);
                again.thread.comment.number = number;
                again.thread.comment.at = at;
                again.thread.stands = Stands::NotSent;
                let thread = again.thread.clone();
                let is_there =
                    |it: &ThreadNow| it.sits == again.sits && it.thread.stands == Stands::NotSent;
                let there = threads.iter().position(is_there);
                if let Some(stands) = there.map(|there| &threads[there].thread)
                    && reopen.saw != undoing::there(stands)
                {
                    return Err(says_another(stands.comment.number));
                }
                let there = there.map(|there| threads.remove(there));
                threads.push(again);
                let before = there.as_ref().map(|it| it.thread.clone());
                self.went.extend(there);
                Ok(Wrote::Changed(Box::new(Changed { thread, before })))
            }
            Write::Take(_) | Write::Mail(_) | Write::End(_) | Write::Finish(_) => {
                unreachable!("they are done above")
            }
        }
    }

    fn finish(&mut self, finish: Finish, at: Timestamp) -> Result<Wrote, NotWritten> {
        let says_nothing = finish.words.is_none() && self.of(finish.change).is_empty();
        match finish.verdict {
            Verdict::Comment | Verdict::RequestChanges if says_nothing => {
                Err(NotWritten::Refused(DraftError::SaysNothing))
            }
            Verdict::Comment | Verdict::RequestChanges | Verdict::Approve => {
                self.reviews += 1;
                Ok(Wrote::Finished(Box::new(FinishedReview {
                    review: self.reviews,
                    verdict: finish.verdict,
                    head: finish.head,
                    at,
                    diff: ReviewedDiff::Kept,
                })))
            }
        }
    }

    fn take(&mut self, take: Take) -> Result<Wrote, NotWritten> {
        let mut on_its_way = self.on_its_way.iter();
        if let Some((_, sending)) = on_its_way.find(|(it, _)| *it == take.change) {
            return Ok(Wrote::Taken {
                sending: Box::new(sending.clone()),
                since: Since::Before,
            });
        }
        let Some(address) = take.to else {
            return Err(NotWritten::Refused(DraftError::NothingToSend));
        };
        if self.sending == SendingScene::NotRead {
            let mut threads = self.of(take.change).iter();
            let unread = threads.find(|it| it.thread.stands == Stands::NotSent);
            return Err(NotWritten::Refused(match unread {
                Some(it) => DraftError::NotPlaced {
                    comment: it.thread.comment.number,
                },
                None => DraftError::NothingToSend,
            }));
        }
        let mut comments = Vec::new();
        for it in self.of(take.change.clone()) {
            if it.thread.stands == Stands::NotSent {
                it.thread.stands = Stands::OnItsWay;
                comments.push(it.thread.comment.number);
            }
        }
        if comments.is_empty() {
            return Err(NotWritten::Refused(DraftError::NothingToSend));
        }
        let sending = Sending {
            request: format!("made-up-{}", take.request),
            address,
            text: WrittenText::new(format!("{} stamps", comments.len())),
            comments,
            left: 0,
        };
        self.on_its_way.push((take.change, sending.clone()));
        Ok(Wrote::Taken {
            sending: Box::new(sending),
            since: Since::Now,
        })
    }

    fn end(&mut self, change: ChangeRef, end: EndSending) -> Result<Wrote, NotWritten> {
        self.on_its_way.retain(|(it, _)| *it != change);
        let stands = match end.ended {
            SendingEnded::Sent { message } => Stands::Sent { message },
            SendingEnded::Refused => Stands::NotSent,
        };
        let mut ended = Vec::new();
        for it in self.of(change) {
            if it.thread.stands == Stands::OnItsWay {
                it.thread.stands = stands.clone();
                ended.push(it.thread.clone());
            }
        }
        Ok(Wrote::Ended(ended))
    }

    fn of(&mut self, change: ChangeRef) -> &mut Vec<ThreadNow> {
        let there = self.threads.iter().position(|(it, _)| *it == change);
        let at = there.unwrap_or_else(|| {
            let threads = threads_of(&change);
            self.threads.push((change, threads));
            self.threads.len() - 1
        });
        &mut self.threads[at].1
    }
}

/// Adds the comment `add` to `threads`, or to the one of its place that was not sent.
fn added(
    threads: &mut Vec<ThreadNow>,
    add: AddComment,
    number: u32,
    at: Timestamp,
) -> Result<(Changed, Option<ThreadNow>), NotWritten> {
    let sits = Sits::At {
        path: add.path.clone(),
        place: add.place.clone(),
    };
    let stamp = match add.says.stamp {
        Some(StampKind::Delete) if add.place.new.is_none() => Some(StampKind::PutBack),
        stamp => stamp,
    };
    let words = add.says.words;
    let mut thread = thread(
        number,
        &add.path,
        Says {
            stamp,
            words,
            suggestion: add.says.suggestion,
        },
        at,
    );
    let is_there = |it: &ThreadNow| it.sits == sits && it.thread.stands == Stands::NotSent;
    let there = threads.iter().position(is_there);
    if let Some(stands) = there.map(|there| &threads[there].thread)
        && add.saw != undoing::there(stands)
    {
        let comment = stands.comment.number;
        return Err(NotWritten::Refused(DraftError::SaysAnother { comment }));
    }
    let went = there.map(|there| threads.remove(there));
    let before = went.as_ref().map(|it| it.thread.clone());
    if let Some(before) = &before {
        let (now, was) = (&mut thread.comment, &before.comment);
        // A stamp and a suggestion take the place of each other.
        if now.stamp.is_none() && now.suggestion.is_none() {
            now.stamp.clone_from(&was.stamp);
            now.suggestion.clone_from(&was.suggestion);
        }
        now.words = now.words.take().or_else(|| was.words.clone());
    }
    threads.push(ThreadNow {
        thread: thread.clone(),
        sits,
    });
    Ok((Changed { thread, before }, went))
}

/// What review says of a change that has no pull request and that nobody says the base of, as the first message of its
/// stream: for a row of the inbox that names a branch alone.
pub fn without_base() -> ChangeMessage {
    said(ChangeFiles::NoBase {
        head: HEAD.to_owned(),
    })
}

/// `message`, the first message of the stream of a change, with what the inbox says of that change in it.
pub fn about(
    mut message: ChangeMessage,
    summary: ChangeSummary,
    HeadsNow {
        heads,
        state,
        last_verdict,
    }: HeadsNow,
) -> ChangeMessage {
    if let StreamMessage::Snapshot(snapshot) = &mut message {
        snapshot.state.content = in_full(&summary);
        snapshot.state.summary = summary;
        snapshot.state.heads = heads;
        snapshot.state.state = state;
        snapshot.state.last_verdict = last_verdict;
    }
    message
}

/// The pull request whose forge does not answer any more, so what it said is old.
pub const NOT_ANSWERED: u64 = 104;

/// The pull request that its forge says nothing of yet.
pub const ON_ITS_WAY: u64 = 101;

/// The pull request that says much of itself.
pub const SAYS_MUCH: u64 = 107;

/// What a forge says in full of the pull request of `summary`, whose checks are as many as the row counts.
fn in_full(summary: &ChangeSummary) -> PullRequestContent {
    let Some(pull_request) = &summary.pull_request else {
        return PullRequestContent::default();
    };
    let (state, hours) = match pull_request.number {
        ON_ITS_WAY => {
            return PullRequestContent {
                state: ContentState::Reading,
                last: None,
            };
        }
        NOT_ANSWERED => {
            let error = ForgeError::Unreachable {
                reason: "timed out".to_owned(),
            };
            let why = WhyNotRead::NotAnswered(error);
            (ContentState::NotRead { why }, 2)
        }
        _ => (ContentState::Read, 0),
    };
    let text = |text: &str| LongText {
        text: ItemText::new(text),
        shown: Shown::Whole,
    };
    let before = |minutes| pull_request.updated_at - TimeDelta::minutes(minutes);
    let entry = |by: &str, minutes, what| TimelineEntry {
        by: Some(by.to_owned()),
        at: before(minutes),
        what,
    };
    let url = |what: &str| format!("{}#{what}", pull_request.url);
    let commit = |id: &str, title| Happened::Commit {
        commit: id.repeat(10),
        title: text(title),
    };
    let day = 24 * 60;
    let entries = vec![
        entry(
            "mira",
            3 * day,
            commit("07be", "feat(orders): an order and its parcels"),
        ),
        entry(
            "lin",
            day + 10,
            Happened::Review {
                verdict: ForgeVerdict::Approved,
                text: text(""),
                comments: 0,
                url: url("review-1"),
            },
        ),
        entry(
            "lin",
            day,
            Happened::Comment {
                text: text(
                    "Does the stream say anything when the last parcel arrives, or do I compare the revisions?",
                ),
                url: url("comment-1"),
            },
        ),
        entry(
            "mira",
            190,
            commit("c41d", "feat(orders): a parcel that arrived"),
        ),
        entry(
            "mira",
            180,
            commit("a41f", "test(orders): a parcel counts once"),
        ),
        entry(
            "jonas",
            40,
            Happened::Review {
                verdict: ForgeVerdict::RequestedChanges,
                text: text(
                    "A parcel counts twice when the warehouse answers late and the client sends it again. \
                     Can `take` look at the number first?",
                ),
                comments: 3,
                url: url("review-2"),
            },
        ),
    ];
    PullRequestContent {
        state,
        last: Some(ReadContent {
            at: before(1 + hours * 60),
            head_commit: pull_request.head_commit.clone(),
            opened: Opened {
                by: Some(pull_request.author.clone()),
                at: before(3 * day + 5),
            },
            description: text(match pull_request.number {
                SAYS_MUCH => include_str!("../fixtures/long-description.md"),
                _ => include_str!("../fixtures/description.md"),
            }),
            checks: HeadChecks::Known {
                checks: checks(pull_request.checks.unwrap_or_default(), &pull_request.url),
                left_out: 0,
            },
            timeline: Timeline {
                entries,
                left_out: 0,
            },
        }),
    }
}

/// As many checks as `counts` says, in no order of how they stand.
fn checks(counts: Checks, url: &str) -> Vec<Check> {
    const JOBS: [&str; 5] = ["test", "lint", "docs", "build", "bench"];
    const PARTS: [&str; 3] = ["api", "server", "daemon"];
    let names = PARTS
        .iter()
        .flat_map(|part| JOBS.iter().map(move |job| format!("{job} / {part}")));
    let states = [
        (counts.passed, CheckState::Passed),
        (counts.failed, CheckState::Failed),
        (counts.running, CheckState::Running),
    ];
    let states = states
        .into_iter()
        .flat_map(|(count, state)| std::iter::repeat_n(state, count as usize));
    let checks = names.cycle().zip(states).map(|(name, state)| Check {
        url: Some(format!("{url}/checks")),
        name,
        state,
    });
    checks.collect()
}

/// The first message of the stream of a change whose diff is `patch`.
pub(crate) fn snapshot(patch: &str) -> ChangeMessage {
    let files = Patch::split(patch).expect("a patch").into_iter();
    let files = files.map(|(file, patch)| {
        let (status, old_path) = match file.status() {
            FileStatus::Added => (WireStatus::Added, None),
            FileStatus::Deleted => (WireStatus::Deleted, None),
            FileStatus::Modified => (WireStatus::Modified, None),
            FileStatus::Renamed { from } => (WireStatus::Renamed, Some(from.clone())),
            FileStatus::Copied { from } => (WireStatus::Copied, Some(from.clone())),
        };
        ChangedFile {
            path: file.path().to_owned(),
            old_path,
            status,
            binary: file.is_binary(),
            added: file.added(),
            removed: file.removed(),
            patch: patch.to_owned(),
        }
    });
    said(ChangeFiles::Ready(FilesAtHead {
        fetched_at: None,
        head: HEAD.to_owned(),
        base: BASE.to_owned(),
        commits: Vec::new(),
        files: files.collect(),
        marks: FileMarks::default(),
    }))
}

/// The whole of the file at `path` of `change`: the lines that its patch has, and made up ones where it has none.
/// Nothing when the change does not have it.
pub fn file_at_head(change: &ChangeRef, path: &FilePath) -> Option<FileAtHead> {
    let is_it = |(repository, branch, _): &&(&str, &str, &str)| {
        change.repository.to_string() == *repository && change.branch == *branch
    };
    let (_, _, patch) = PATCHES.iter().find(is_it)?;
    let patch: Patch = patch.parse().ok()?;
    let file = patch.files().iter().find(|it| it.path() == path.as_str())?;
    if file.is_binary() {
        return Some(FileAtHead::Binary { bytes: 48_213 });
    }
    let mut lines: Vec<String> = Vec::new();
    let made_up = |lines: &mut Vec<String>, up_to: usize| {
        for number in lines.len() + 1..=up_to {
            lines.push(match number % 6 {
                1 => format!("/// Part {number} of this file, which the change leaves alone."),
                2 => format!("fn part_{number}() -> usize {{"),
                3 => format!("    let part = {number};"),
                4 => "    part + 1".to_owned(),
                5 => "}".to_owned(),
                _ => String::new(),
            });
        }
    };
    for hunk in file.hunks() {
        let range = hunk.new_lines();
        let before = range.start as usize - usize::from(range.count > 0);
        made_up(&mut lines, before);
        let new = hunk
            .lines()
            .iter()
            .filter(|it| it.kind != LineKind::Removed);
        lines.extend(new.map(|it| it.text.clone()));
    }
    let end = lines.len() + 24;
    made_up(&mut lines, end);
    Some(FileAtHead::Text {
        text: FileText::new(lines.join("\n") + "\n"),
    })
}

/// The first message of the stream of a change whose files stand as `files`, of a run that no daemon has.
fn said(files: ChangeFiles) -> ChangeMessage {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: ChangeContent {
            files,
            ..ChangeContent::default()
        },
    })
}

/// How many files [`large`] has to be as large as a pull request gets.
pub const LARGE_FILES: usize = 1_000;

/// How many lines each file of [`large`] changes to be as large as a pull request gets: with [`LARGE_FILES`], a
/// hundred thousand lines.
pub const LARGE_LINES_PER_FILE: usize = 100;

/// How many lines one hunk of [`large`] changes: it removes 8 and adds 12, between 3 lines that stay on each side.
const LARGE_HUNK_REMOVES: usize = 8;
const LARGE_HUNK_ADDS: usize = 12;
const LARGE_HUNK_KEEPS: usize = 3;

/// How many files of [`large`] are in one folder, and how often one of them is a lockfile.
const LARGE_FILES_PER_FOLDER: usize = 20;
const LARGE_LOCKFILE_EVERY: usize = 50;

/// The first message of the stream of a change of `files` files that each change `lines_per_file` lines, in hunks
/// of 20, in folders of 20 files, with a lockfile among every 50: how the app is held to a pull request that is as
/// large as they get.
pub fn large(files: usize, lines_per_file: usize) -> ChangeMessage {
    let changed = LARGE_HUNK_REMOVES + LARGE_HUNK_ADDS;
    let hunks = lines_per_file.div_ceil(changed);
    let mut patch = String::new();
    for file in 0..files {
        let folder = file / LARGE_FILES_PER_FOLDER;
        let path = if file % LARGE_LOCKFILE_EVERY == LARGE_LOCKFILE_EVERY - 1 {
            format!("crates/part_{folder}/Cargo.lock")
        } else {
            format!("crates/part_{folder}/src/module_{file}.rs")
        };
        patch.push_str(&format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n"
        ));
        for hunk in 0..hunks {
            let old_count = 2 * LARGE_HUNK_KEEPS + LARGE_HUNK_REMOVES;
            let new_count = 2 * LARGE_HUNK_KEEPS + LARGE_HUNK_ADDS;
            let (old_start, new_start) = (1 + hunk * 2 * old_count, 1 + hunk * 2 * new_count);
            patch.push_str(&format!(
                "@@ -{old_start},{old_count} +{new_start},{new_count} @@ fn part_{hunk}() {{\n"
            ));
            let keep = |patch: &mut String, line: usize| {
                patch.push_str(&format!("     let value_{line} = compute({line});\n"));
            };
            (0..LARGE_HUNK_KEEPS).for_each(|line| keep(&mut patch, line));
            for line in 0..LARGE_HUNK_REMOVES {
                patch.push_str(&format!("-    total += value_{line} * {hunk};\n"));
            }
            for line in 0..LARGE_HUNK_ADDS {
                patch.push_str(&format!(
                    "+    total = total.saturating_add(value_{line} * {hunk});\n"
                ));
            }
            (LARGE_HUNK_KEEPS..2 * LARGE_HUNK_KEEPS).for_each(|line| keep(&mut patch, line));
        }
    }
    snapshot(&patch)
}
