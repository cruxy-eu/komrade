//! An inbox to show without a daemon: the one of the mockup `docs/specs/pr-review-v2.html`, as review would state
//! it today.
//!
//! The mockup lists pull requests. Review lists worktrees and sessions under their projects, with the pull request
//! of each attached and its stack under it, so the pull requests of the mockup are here on the rows of the
//! worktrees that hold them.

use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_kernel::{Repository, SessionId};
use komrade_review_api::{
    Attachment, Checks, Concern, Group, Inbox, PullRequest, Row, Source, SourceStatus, Timestamp,
};

use crate::InboxMessage;

const KOMRADE: &str = "github.com/cruxy/komrade";
const GASLIGHTMQ: &str = "github.com/cruxy/gaslightmq";
const KP: &str = "github.com/cymo/kp";

const ME: &str = "tom";
const A_COLLEAGUE: &str = "kris";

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

/// The inbox of the mockup: three projects, their worktrees and sessions, and the stacks under them.
pub fn inbox() -> Inbox {
    Inbox {
        sources: vec![
            Source {
                id: "sessions".to_owned(),
                title: "Sessions".to_owned(),
                status: SourceStatus::Current { at: as_of() },
            },
            Source {
                id: "github.com".to_owned(),
                title: "GitHub".to_owned(),
                status: SourceStatus::Current { at: as_of() },
            },
        ],
        groups: vec![gaslightmq(), komrade(), kp()],
    }
}

fn komrade() -> Group {
    let daemon = Change {
        number: 108,
        title: "feat(daemon): mount the review feature",
        branch: "feature/daemon/mount-review",
        base: "feature/review/poll-gh",
        draft: true,
        checks: NO_CHECKS,
        ..Change::of(KOMRADE)
    };
    let poll = Change {
        number: 107,
        title: "feat(review): poll gh for open pull requests",
        branch: "feature/review/poll-gh",
        base: "feature/review/stacks",
        draft: true,
        checks: FAILED,
        ..Change::of(KOMRADE)
    };
    let stacks = Change {
        number: 105,
        title: "feat(review): pull requests, stacks and the feed port",
        branch: "feature/review/stacks",
        base: "feature/control/operations",
        checks: RUNNING,
        ..Change::of(KOMRADE)
    };
    let control = Change {
        number: 104,
        title: "feat(control): operations, errors and live stream",
        branch: "feature/control/operations",
        ..Change::of(KOMRADE)
    };
    let picker = Change {
        number: 101,
        title: "fix(picker): keep the selection when a row disappears",
        branch: "fix/picker/selection",
        checks: NO_CHECKS,
        ..Change::of(KOMRADE)
    };
    let deps = Change {
        number: 99,
        title: "chore(deps): upgrade gix 0.90 → 0.91",
        branch: "chore/deps/gix",
        ..Change::of(KOMRADE)
    };
    project(
        "cruxy/komrade",
        vec![
            worktree(KOMRADE, "main", "main"),
            Row {
                children: vec![Row {
                    children: vec![Row {
                        children: vec![daemon.stacked()],
                        ..poll.stacked()
                    }],
                    ..stacks.stacked()
                }],
                ..control.in_session("control-api", "a1b2c3d4")
            },
            picker.in_session("picker-selection", "c3d4e5f6"),
            deps.in_worktree("deps"),
        ],
    )
}

fn gaslightmq() -> Group {
    let armed = Change {
        number: 414,
        title: "feat(ui): show armed lies per partition",
        branch: "feature/ui/armed-lies",
        base: "feature/lie/fail-fetch",
        checks: RUNNING,
        ..Change::of(GASLIGHTMQ)
    };
    let fetch = Change {
        number: 412,
        title: "feat(lie): fail a fetch after N records",
        branch: "feature/lie/fail-fetch",
        ..Change::of(GASLIGHTMQ)
    };
    let revision = Change {
        number: 409,
        title: "refactor(control): one revision counter per run",
        branch: "refactor/control/revision",
        author: A_COLLEAGUE,
        concern: Concern::AsksMyReview,
        ..Change::of(GASLIGHTMQ)
    };
    project(
        "cruxy/gaslightmq",
        vec![
            Row {
                children: vec![armed.stacked()],
                ..fetch.in_session("lie-fetch", "e5f6a7b8")
            },
            revision.in_worktree("revision-counter"),
            worktree(GASLIGHTMQ, "scratch", "scratch"),
        ],
    )
}

fn kp() -> Group {
    let backup = Change {
        number: 1694,
        title: "fix(backup): resume from the last committed offset",
        branch: "fix/backup/resume",
        checks: FAILED,
        ..Change::of(KP)
    };
    let notes = Change {
        number: 1692,
        title: "docs: 0.19.4 release notes",
        branch: "docs/release-notes",
        checks: NO_CHECKS,
        ..Change::of(KP)
    };
    project(
        "cymo/kp",
        vec![
            backup.in_session("backup-resume", "0099aabb"),
            notes.in_worktree("release-notes"),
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

    fn attachments(&self) -> Vec<Attachment> {
        let repository: Repository = self.repository.parse().expect("a repository");
        let url = format!("https://{repository}/pull/{}", self.number);
        vec![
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
        ]
    }

    /// The row of the worktree `name` that has this branch checked out.
    fn in_worktree(&self, name: &str) -> Row {
        let path = worktree_path(self.repository, name);
        let mut attachments = vec![Attachment::Worktree { path: path.clone() }];
        attachments.extend(self.attachments());
        Row {
            id: format!("worktree:{path}"),
            title: name.to_owned(),
            badges: Vec::new(),
            attachments,
            children: Vec::new(),
        }
    }

    /// The row of the worktree `name`, with the session `session` that works in it.
    fn in_session(&self, name: &str, session: &str) -> Row {
        let mut row = self.in_worktree(name);
        row.attachments.insert(
            1,
            Attachment::Session {
                id: SessionId::from(session),
            },
        );
        row
    }

    /// The row of this branch in the stack of another row, stacked on the row it is listed under.
    fn stacked(&self) -> Row {
        Row {
            id: format!("branch:{}:{}", self.repository, self.branch),
            title: self.title.to_owned(),
            badges: vec!["stacked".to_owned()],
            attachments: self.attachments(),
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
