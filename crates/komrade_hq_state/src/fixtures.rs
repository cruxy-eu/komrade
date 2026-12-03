//! An inbox to show without a daemon: one in the shape of the mockup `docs/specs/pr-review-v2.html`,
//! as review would state it today, with names that are nobody's.
//!
//! The mockup lists pull requests. Review lists worktrees and sessions under their projects, with the pull request
//! of each attached and its stack under it, so the pull requests are here on the rows of the worktrees that hold
//! them: a stack of four, one of two, checks that passed, run and failed, drafts, and worktrees with no pull request.
//!
//! Each pull request changes files: [`files`] says which, as the patch that git would write. The first of them
//! is the change of the mockup, with a file that is new, one that is gone, one that moved, and lines that are new
//! since my last look.

use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_kernel::{Repository, SessionId};
use komrade_review_api::{
    Attachment, Checks, Concern, Group, Inbox, PullRequest, Row, Source, SourceStatus, Timestamp,
};

use crate::arrange::{self, Attached};
use crate::{ChangedFiles, InboxMessage, UnseenLines};

const GADGETS: &str = "example.com/acme/gadgets";
const GIZMOS: &str = "example.com/acme/gizmos";
const WIDGETS: &str = "example.com/acme/widgets";

const ME: &str = "dev";
const A_COLLEAGUE: &str = "robin";

const PASSED: Checks = Checks {
    passed: 8,
    failed: 0,
    running: 0,
};
const RUNNING: Checks = Checks {
    passed: 5,
    failed: 0,
    running: 3,
};
const FAILED: Checks = Checks {
    passed: 6,
    failed: 2,
    running: 0,
};
const NO_CHECKS: Checks = Checks {
    passed: 0,
    failed: 0,
    running: 0,
};

/// The patch of each pull request of the inbox, by its repository and its number.
const PATCHES: [(&str, u64, &str); 11] = [
    (GADGETS, 104, include_str!("../fixtures/operations.patch")),
    (GADGETS, 105, include_str!("../fixtures/parcels.patch")),
    (GADGETS, 107, include_str!("../fixtures/poll.patch")),
    (GADGETS, 108, include_str!("../fixtures/mount.patch")),
    (GADGETS, 101, include_str!("../fixtures/selection.patch")),
    (GADGETS, 99, include_str!("../fixtures/deps.patch")),
    (GIZMOS, 412, include_str!("../fixtures/fetch.patch")),
    (GIZMOS, 414, include_str!("../fixtures/armed.patch")),
    (GIZMOS, 409, include_str!("../fixtures/revision.patch")),
    (WIDGETS, 1694, include_str!("../fixtures/backup.patch")),
    (WIDGETS, 1692, include_str!("../fixtures/notes.patch")),
];

/// The lines that are new since my last look, in the files of one pull request: its repository and its number,
/// the path of a file, and the first and the last line of a run in that file after the change.
const UNSEEN: [(&str, u64, &str, u32, u32); 6] = [
    (GADGETS, 104, "gadgets_api/src/revision.rs", 1, 38),
    (GADGETS, 104, "gadgets_api/tests/serde.rs", 32, 60),
    (GADGETS, 104, "gadgets_server/src/stream.rs", 39, 39),
    (GADGETS, 104, "gadgets_server/src/stream.rs", 41, 42),
    (GADGETS, 104, "gadgets_server/src/stream.rs", 46, 50),
    (GIZMOS, 412, "src/fetch.rs", 10, 15),
];

/// The moment the fixtures are as of.
pub fn as_of() -> Timestamp {
    "2026-11-30T14:02:00Z".parse().expect("a moment")
}

/// The inbox as the first message of a stream, of a run that no daemon has.
pub fn snapshot() -> InboxMessage {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: inbox(),
    })
}

/// What the pull requests of the inbox change, each with the name of its row: what review would say on the stream
/// of each change.
pub fn files() -> Vec<(String, ChangedFiles)> {
    let inbox = inbox();
    arrange::every_row(&inbox)
        .filter_map(|row| {
            let pull_request = row.pull_request()?;
            let is_this =
                |repository: &str, number: u64| pull_request.url == url(repository, number);
            let (_, _, patch) = PATCHES
                .iter()
                .find(|(repository, number, _)| is_this(repository, *number))?;
            let unseen = UNSEEN
                .iter()
                .filter(|(repository, number, ..)| is_this(repository, *number))
                .map(|(_, _, path, first, last)| UnseenLines {
                    path: (*path).to_owned(),
                    first: *first,
                    last: *last,
                })
                .collect();
            let files = ChangedFiles {
                patch: (*patch).to_owned(),
                unseen,
            };
            Some((row.id.clone(), files))
        })
        .collect()
}

/// The page of the pull request `number` of `repository`.
fn url(repository: &str, number: u64) -> String {
    format!("https://{repository}/pull/{number}")
}

/// The inbox: three projects, their worktrees and sessions, and the stacks under them.
pub fn inbox() -> Inbox {
    Inbox {
        sources: vec![
            Source {
                id: "sessions".to_owned(),
                title: "Sessions".to_owned(),
                status: SourceStatus::Current { at: as_of() },
            },
            Source {
                id: "example.com".to_owned(),
                title: "Example".to_owned(),
                status: SourceStatus::Current { at: as_of() },
            },
        ],
        groups: vec![gadgets(), gizmos(), widgets()],
    }
}

fn gadgets() -> Group {
    let mount = Change {
        number: 108,
        title: "feat(daemon): mount the orders feature",
        branch: "feature/daemon/mount-orders",
        base: "feature/orders/poll",
        draft: true,
        checks: NO_CHECKS,
        ..Change::of(GADGETS)
    };
    let poll = Change {
        number: 107,
        title: "feat(orders): poll the warehouse for open orders",
        branch: "feature/orders/poll",
        base: "feature/orders/parcels",
        draft: true,
        checks: FAILED,
        ..Change::of(GADGETS)
    };
    let parcels = Change {
        number: 105,
        title: "feat(orders): orders, parcels and the feed port",
        branch: "feature/orders/parcels",
        base: "feature/api/operations",
        checks: RUNNING,
        ..Change::of(GADGETS)
    };
    let operations = Change {
        number: 104,
        title: "feat(api): operations, errors and a live stream",
        branch: "feature/api/operations",
        ..Change::of(GADGETS)
    };
    let selection = Change {
        number: 101,
        title: "fix(list): keep the selection when a row disappears",
        branch: "fix/list/selection",
        checks: NO_CHECKS,
        ..Change::of(GADGETS)
    };
    let deps = Change {
        number: 99,
        title: "chore(deps): upgrade the parser",
        branch: "chore/deps/parser",
        ..Change::of(GADGETS)
    };
    let four = |position| Some((position, 4));
    project(
        "acme/gadgets",
        vec![
            worktree(GADGETS, "main", "main"),
            Row {
                children: vec![Row {
                    children: vec![Row {
                        children: vec![mount.stacked(four(4))],
                        ..poll.stacked(four(3))
                    }],
                    ..parcels.stacked(four(2))
                }],
                ..operations.in_session("operations", "a1b2c3d4", four(1))
            },
            selection.in_session("keep-selection", "c3d4e5f6", None),
            deps.in_worktree("deps", None),
        ],
    )
}

fn gizmos() -> Group {
    let armed = Change {
        number: 414,
        title: "feat(ui): show armed failures per partition",
        branch: "feature/ui/armed-failures",
        base: "feature/fetch/fail",
        checks: RUNNING,
        ..Change::of(GIZMOS)
    };
    let fetch = Change {
        number: 412,
        title: "feat(fetch): fail a fetch after N records",
        branch: "feature/fetch/fail",
        ..Change::of(GIZMOS)
    };
    let revision = Change {
        number: 409,
        title: "refactor(api): one revision counter per run",
        branch: "refactor/api/revision",
        author: A_COLLEAGUE,
        concern: Concern::AsksMyReview,
        ..Change::of(GIZMOS)
    };
    let two = |position| Some((position, 2));
    project(
        "acme/gizmos",
        vec![
            Row {
                children: vec![armed.stacked(two(2))],
                ..fetch.in_session("fail-fetch", "e5f6a7b8", two(1))
            },
            revision.in_worktree("revision-counter", None),
            worktree(GIZMOS, "scratch", "scratch"),
        ],
    )
}

fn widgets() -> Group {
    let backup = Change {
        number: 1694,
        title: "fix(backup): resume from the last committed offset",
        branch: "fix/backup/resume",
        checks: FAILED,
        ..Change::of(WIDGETS)
    };
    let notes = Change {
        number: 1692,
        title: "docs: the release notes of 0.19.4",
        branch: "docs/release-notes",
        checks: NO_CHECKS,
        ..Change::of(WIDGETS)
    };
    project(
        "acme/widgets",
        vec![
            backup.in_session("backup-resume", "0099aabb", None),
            notes.in_worktree("release-notes", None),
        ],
    )
}

/// The group of the project `name`.
fn project(name: &str, rows: Vec<Row>) -> Group {
    Group {
        id: format!("project:{name}"),
        title: Some(name.to_owned()),
        rows,
    }
}

/// A branch of a repository with its pull request.
struct Change {
    repository: &'static str,
    number: u64,
    title: &'static str,
    branch: &'static str,
    base: &'static str,
    author: &'static str,
    draft: bool,
    checks: Checks,
    concern: Concern,
}

impl Change {
    /// A pull request that I opened on `main` of `repository`, with every check passed.
    /// What says which one it is, is for its maker to fill in.
    fn of(repository: &'static str) -> Self {
        Self {
            repository,
            number: 0,
            title: "",
            branch: "",
            base: "main",
            author: ME,
            draft: false,
            checks: PASSED,
            concern: Concern::OpenedByMe,
        }
    }

    /// What is attached to a row of this branch, with its place in a stack of `(position, size)` when it is
    /// in one.
    fn attachments(&self, stack: Option<(u32, u32)>) -> Vec<Attachment> {
        let repository: Repository = self.repository.parse().expect("a repository");
        let url = url(self.repository, self.number);
        let mut attachments = vec![
            Attachment::Branch {
                repository,
                branch: self.branch.to_owned(),
                base: Some(self.base.to_owned()),
            },
            Attachment::PullRequest(PullRequest {
                number: self.number,
                title: self.title.to_owned(),
                author: self.author.to_owned(),
                draft: self.draft,
                head_commit: format!("{:040x}", self.number),
                checks: self.checks,
                updated_at: as_of(),
                url,
                concern: Some(self.concern),
            }),
        ];
        attachments.extend(stack.map(|(position, size)| Attachment::Stack {
            position,
            size,
            id: None,
        }));
        attachments
    }

    /// The row of the worktree `name` that has this branch checked out.
    fn in_worktree(&self, name: &str, stack: Option<(u32, u32)>) -> Row {
        let path = worktree_path(self.repository, name);
        let mut attachments = vec![Attachment::Worktree { path: path.clone() }];
        attachments.extend(self.attachments(stack));
        Row {
            id: format!("worktree:{path}"),
            title: name.to_owned(),
            badges: Vec::new(),
            attachments,
            children: Vec::new(),
        }
    }

    /// The row of the worktree `name`, with the session `session` that works in it.
    fn in_session(&self, name: &str, session: &str, stack: Option<(u32, u32)>) -> Row {
        let mut row = self.in_worktree(name, stack);
        row.attachments.insert(
            1,
            Attachment::Session {
                id: SessionId::from(session),
            },
        );
        row
    }

    /// The row of this branch in the stack of another row, stacked on the row it is listed under.
    fn stacked(&self, stack: Option<(u32, u32)>) -> Row {
        Row {
            id: format!("branch:{}:{}", self.repository, self.branch),
            title: self.title.to_owned(),
            badges: Vec::new(),
            attachments: self.attachments(stack),
            children: Vec::new(),
        }
    }
}

/// The row of a worktree with no pull request, on `branch`.
fn worktree(repository: &str, name: &str, branch: &str) -> Row {
    let path = worktree_path(repository, name);
    Row {
        id: format!("worktree:{path}"),
        title: name.to_owned(),
        badges: Vec::new(),
        attachments: vec![
            Attachment::Worktree { path },
            Attachment::Branch {
                repository: repository.parse().expect("a repository"),
                branch: branch.to_owned(),
                base: None,
            },
        ],
        children: Vec::new(),
    }
}

fn worktree_path(repository: &str, name: &str) -> String {
    let repository: Repository = repository.parse().expect("a repository");
    format!("/work/{}/{}/{name}", repository.owner(), repository.name())
}
