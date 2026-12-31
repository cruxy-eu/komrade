//! An inbox to show without a daemon: one in the shape of the mockup `docs/specs/pr-review-v2.html`,
//! as review would state it today, with names that are nobody's.
//!
//! The mockup lists pull requests. Review lists workspaces under their project, and worktrees under their configured
//! project, with the pull request of each attached and its stack under it, so the pull requests are here on the rows
//! that hold them: a stack of four, one of two, checks that passed, run and failed, drafts, and rows with no pull
//! request. The tiles are the ones of the mockup `docs/specs/hq-tiles.html`: the project has a folder, a
//! child workspace that a session started, a workspace with two repositories, a pull request with no
//! workspace, and about a hundred worktrees that nobody adopted.
//!
//! [`changes`] names the change of each row that has one, so that whoever holds what a change holds can say it
//! of the row.

use komrade_control_api::{Change as StreamChange, Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_shell::{ChangeRef, RowId};
use komrade_kernel::{Repository, SessionId};
use komrade_review_api::{
    Adoption, Attachment, ChangeSummary, Checks, Concern, Group, HeadAt, Heads, HeadsNow, Inbox,
    InboxChange, Looked, PullRequest, ReadState, Row, Source, SourceKind, SourceStatus, StackPlace,
    StackedChange, StackedPullRequest, Timestamp,
};
use komrade_sessions_api::{
    Agent, AgentCli, AgentState, BlockedOn, Place, Session, SessionList, TerminalState,
};

use crate::arrange::{self, Attached};
use crate::{InboxMessage, SessionsMessage};

const GADGETS: &str = "example.com/acme/gadgets";
const GIZMOS: &str = "example.com/acme/gizmos";
const WIDGETS: &str = "example.com/acme/widgets";

/// The project of the fixtures.
const PLATFORM: &str = "platform";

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

/// The moment the fixtures are as of.
pub fn as_of() -> Timestamp {
    "2026-11-30T14:02:00Z".parse().expect("a moment")
}

/// The inbox as the first message of a stream, of a run that no daemon has, as of [`as_of`].
pub fn snapshot() -> InboxMessage {
    snapshot_at(as_of())
}

/// The same, with the last activity of each item counted back from `now`, as a window that is drawn now shows it.
pub fn snapshot_at(now: Timestamp) -> InboxMessage {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: inbox_at(now),
    })
}

/// The sessions of that machine as the first message of a stream, started so long before `now`. The agents in them are
/// in the states of the mockup `docs/specs/hq-main-screen.html`.
pub fn sessions_at(now: Timestamp) -> SessionsMessage {
    let minutes = |minutes: i64| now - chrono::TimeDelta::minutes(minutes);
    let in_the_project = |id, workspace: &str, state, started_at, prompt: Option<&str>| {
        let address = format!("{PLATFORM}/{workspace}");
        Session {
            place: address
                .parse()
                .map_or(Place::Free, |workspace| Place::Workspace { workspace }),
            terminal: format!("{address}/claude"),
            directory: format!("/work/{address}").into(),
            ..free(id, "claude", state, started_at, prompt)
        }
    };
    let mut sessions = vec![
        free(
            "a1b2c3d4",
            "gadgets/operations",
            TerminalState::Live,
            minutes(2 * HOUR),
            Some("A revision for every change"),
        ),
        free(
            "c3d4e5f6",
            "gadgets/keep-selection",
            TerminalState::Down,
            minutes(DAY),
            None,
        ),
        in_the_project(
            "e5f6a7b8",
            "0.19/fail-fetch",
            TerminalState::Live,
            minutes(20),
            Some("Let a fetch fail after N records, to test a restart"),
        ),
        in_the_project(
            "f7a8b9c0",
            "0.19/spike",
            TerminalState::Live,
            minutes(4),
            Some("Several partitions in one go"),
        ),
        in_the_project(
            "d4e5f6a7",
            "0.19/fix_offsets",
            TerminalState::Down,
            minutes(6 * HOUR),
            Some("Offsets overflow"),
        ),
        in_the_project(
            "0099aabb",
            "backup-resume",
            TerminalState::Live,
            minutes(3 * DAY),
            Some("Why the check fails"),
        ),
    ];
    let agents = [
        ("a1b2c3d4", AgentState::Working, minutes(2)),
        ("e5f6a7b8", AgentState::Done, minutes(20)),
        (
            "f7a8b9c0",
            AgentState::Blocked {
                on: Some(BlockedOn::Question),
            },
            minutes(4),
        ),
        (
            "0099aabb",
            AgentState::Blocked {
                on: Some(BlockedOn::Permission),
            },
            minutes(26 * HOUR),
        ),
    ];
    for session in &mut sessions {
        let of_it = agents.iter().find(|(id, ..)| session.id.as_str() == *id);
        session.agent = of_it.map(|(_, status, since)| Agent {
            cli: AgentCli::Claude,
            status: *status,
            since: *since,
        });
    }
    sessions.sort_by(|one, other| one.id.as_str().cmp(other.id.as_str()));
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: SessionList {
            sessions,
            terminals: Vec::new(),
        },
    })
}

/// A session in a plain directory, whose terminal is called as it is.
fn free(
    id: &str,
    name: &str,
    state: TerminalState,
    started_at: Timestamp,
    prompt: Option<&str>,
) -> Session {
    Session {
        id: SessionId::from(id),
        place: Place::Free,
        name: name.to_owned(),
        terminal: name.to_owned(),
        state,
        directory: format!("/work/{name}").into(),
        branch: None,
        prompt: prompt.map(str::to_owned),
        started_at,
        agent: None,
        conversation: None,
        role: komrade_sessions_api::SessionRole::Other,
    }
}

/// The same, on a machine with no project: the worktrees of a configured project alone.
pub fn snapshot_without_project_at(now: Timestamp) -> InboxMessage {
    let mut inbox = inbox_at(now);
    inbox.groups.truncate(1);
    // The same worktrees, under their configured project.
    let configured = gadgets();
    inbox.groups[0].id = configured.id;
    inbox.groups[0].title = configured.title;
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: inbox,
    })
}

/// How long ago each item last changed, by its title, in minutes. An item that is not here has no moment.
/// Two are older than a week, and both are read.
const AGES: [(&str, i64); 12] = [
    ("main", 3 * DAY),
    ("operations", 3),
    ("keep-selection", 2 * HOUR),
    ("deps", 12 * DAY),
    ("fail-fetch", 40),
    ("links", 4 * HOUR),
    ("refactor(api): one revision counter per run", 4 * DAY),
    ("scratch", 45 * DAY),
    ("backup-resume", DAY + 2 * HOUR),
    ("release-notes", 5 * DAY),
    ("fix_offsets", 6 * HOUR),
    ("slow-start", 7 * DAY),
];

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;

/// A row of the fixtures that names a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureChange {
    pub row: RowId,
    pub change: ChangeRef,
    /// What its row says of it, as the stream of the change would.
    pub summary: ChangeSummary,
    /// The head of its pull request, or of its checkout when it has none, and how I stand with it as its row says.
    pub heads: HeadsNow,
}

/// The rows of the inbox that name a change, in the order of the inbox.
pub fn changes() -> Vec<FixtureChange> {
    let inbox = inbox();
    let mut changes: Vec<FixtureChange> = arrange::every_row(&inbox)
        .filter_map(|row| {
            let pushed = row.pull_request().map(|it| HeadAt {
                commit: it.head_commit.clone(),
                at: it.updated_at,
            });
            let local = pushed.is_none().then(|| HeadAt {
                commit: "1".repeat(40),
                at: as_of(),
            });
            Some(FixtureChange {
                row: RowId::new(&row.id),
                change: row.change_ref()?,
                summary: ChangeSummary {
                    base: row.branch().and_then(|(_, base)| base.map(str::to_owned)),
                    pull_request: row.pull_request().cloned(),
                    stack: row.stack().map(|(position, size)| StackPlace {
                        position,
                        size,
                        id: None,
                    }),
                    ..ChangeSummary::default()
                },
                heads: HeadsNow {
                    heads: Heads { local, pushed },
                    state: row.state,
                    last_verdict: row.last_verdict.clone(),
                },
            })
        })
        .collect();
    let stacks: Vec<Vec<StackedChange>> = changes
        .iter()
        .map(|it| match it.summary.stack {
            Some(_) => stack_of(it, &changes),
            None => Vec::new(),
        })
        .collect();
    for (change, stack) in changes.iter_mut().zip(stacks) {
        change.summary.stack_changes = stack;
    }
    changes
}

/// The changes of the stack of `change` among `all`, from the trunk up. No made-up change has two stacked on it.
fn stack_of(change: &FixtureChange, all: &[FixtureChange]) -> Vec<StackedChange> {
    let of_its_repository = || {
        all.iter()
            .filter(|it| it.change.repository == change.change.repository)
    };
    let below = |it: &&FixtureChange| {
        let base = it.summary.base.as_ref()?;
        of_its_repository().find(|it| it.change.branch == *base && it.summary.stack.is_some())
    };
    let on_top = |it: &&FixtureChange| {
        let branch = Some(&it.change.branch);
        of_its_repository().find(|it| it.summary.base.as_ref() == branch)
    };
    let root = std::iter::successors(Some(change), below).last();
    let stack = std::iter::successors(root, on_top);
    let named = stack.map(|it| StackedChange {
        branch: it.change.branch.clone(),
        pull_request: it
            .summary
            .pull_request
            .as_ref()
            .map(|it| StackedPullRequest {
                number: it.number,
                title: it.title.clone(),
                draft: it.draft,
                checks: it.checks,
            }),
    });
    named.collect()
}

/// The inbox that a stream said, in which I read changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxOfAStream {
    inbox: Inbox,
    revision: u64,
    /// Up to which head I read each change, and how it stood before.
    read: Vec<(ChangeRef, String, ReadState)>,
}

impl InboxOfAStream {
    /// The inbox of `message`, which has the whole of it. None when it says one change alone.
    pub fn of(message: &InboxMessage) -> Option<Self> {
        match message {
            StreamMessage::Snapshot(first) | StreamMessage::Resync(first) => Some(Self {
                inbox: first.state.clone(),
                revision: first.revision.number(),
                read: Vec::new(),
            }),
            StreamMessage::Change(_) => None,
        }
    }

    /// What the stream says once I read `change` up to `head`: its group. None when no row has it unread.
    pub fn read(&mut self, change: &ChangeRef, head: &str) -> Option<InboxMessage> {
        let (before, says) = self.stands(change, ReadState::Read)?;
        self.read.push((change.clone(), head.to_owned(), before));
        Some(says)
    }

    /// The same once I take that back, with the head that I had read it up to.
    pub fn unread(&mut self, change: &ChangeRef) -> Option<(String, InboxMessage)> {
        let at = self.read.iter().position(|(it, ..)| it == change)?;
        let (_, head, before) = self.read.remove(at);
        let (_, says) = self.stands(change, before)?;
        Some((head, says))
    }

    /// Has `change` stand as `now`. Says how it stood, unless it stood so.
    fn stands(&mut self, change: &ChangeRef, now: ReadState) -> Option<(ReadState, InboxMessage)> {
        let mut groups = self.inbox.groups.iter_mut();
        let (before, group) = groups.find_map(|group| {
            let before = set_state(&mut group.rows, change, now)?;
            Some((before, group))
        })?;
        self.revision += 1;
        let says = StreamMessage::Change(StreamChange {
            revision: Revision::new(self.revision),
            change: InboxChange::GroupChanged(group.clone()),
        });
        Some((before, says))
    }
}

/// Has each of `rows` that is `change`, and those under them, stand as `now`. Says how one of them stood.
fn set_state(rows: &mut [Row], change: &ChangeRef, now: ReadState) -> Option<ReadState> {
    let mut before = None;
    for row in rows {
        let is_it = row.change_ref().as_ref() == Some(change);
        if is_it && row.state != Some(now) {
            before = row.state.replace(now).or(before);
        }
        before = set_state(&mut row.children, change, now).or(before);
    }
    before
}

/// The page of the pull request `number` of `repository`.
fn url(repository: &str, number: u64) -> String {
    format!("https://{repository}/pull/{number}")
}

/// The inbox: two projects, their worktrees, workspaces and sessions, and the stacks under them, as of
/// [`as_of`].
pub fn inbox() -> Inbox {
    inbox_at(as_of())
}

/// The inbox, with the last activity of each item counted back from `now`.
pub fn inbox_at(now: Timestamp) -> Inbox {
    let mut inbox = Inbox {
        sources: vec![
            Source {
                id: "sessions".to_owned(),
                title: "Sessions".to_owned(),
                kind: SourceKind::Rows {
                    looked: Looked::Everywhere,
                },
                status: SourceStatus::Current { at: as_of() },
            },
            Source {
                id: "example.com".to_owned(),
                title: "Example".to_owned(),
                kind: SourceKind::Forge,
                status: SourceStatus::Current { at: as_of() },
            },
        ],
        groups: vec![
            Group {
                id: "project:gadgets".to_owned(),
                title: Some("gadgets".to_owned()),
                ..gadgets()
            },
            platform(),
        ],
    };
    for item in inbox.groups.iter_mut().flat_map(|group| &mut group.rows) {
        item.changed_at = AGES
            .iter()
            .find(|(title, _)| *title == item.title)
            .map(|(_, minutes)| now - chrono::TimeDelta::minutes(*minutes));
    }
    inbox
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
        state: ReadState::Unread { new: None },
        ..Change::of(GADGETS)
    };
    let operations = Change {
        number: 104,
        title: "feat(api): operations, errors and a live stream",
        branch: "feature/api/operations",
        state: ReadState::Unread { new: Some(2) },
        ..Change::of(GADGETS)
    };
    let selection = Change {
        number: 101,
        title: "fix(list): keep the selection when a row disappears",
        branch: "fix/list/selection",
        checks: NO_CHECKS,
        state: ReadState::Unread { new: Some(1) },
        ..Change::of(GADGETS)
    };
    let deps = Change {
        number: 99,
        title: "chore(deps): upgrade the parser",
        branch: "chore/deps/parser",
        ..Change::of(GADGETS)
    };
    let four = |position| Some((position, 4));
    configured_project(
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
                // Its stamps have somebody to go to.
                full_title: Some("gadgets/operations".to_owned()),
                answered: 1,
                ..operations.in_session("operations", "a1b2c3d4", four(1))
            },
            selection.in_session("keep-selection", "c3d4e5f6", None),
            deps.in_worktree("deps", None),
        ],
    )
}

/// The project `platform`, with two repositories: a folder `0.19` with a stack over two workspaces, a workspace that a
/// session of the first of them started, and a workspace with both repositories. In no folder there are workspaces, and
/// a pull request that no workspace has.
fn platform() -> Group {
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
        state: ReadState::Unread { new: Some(3) },
        ..Change::of(GIZMOS)
    };
    let links_of_gizmos = Change {
        number: 415,
        title: "docs: link to the guide of backups",
        branch: "fix/links",
        ..Change::of(GIZMOS)
    };
    let links_of_widgets = Change {
        number: 1695,
        title: "docs: link to fetching where it moved",
        branch: "fix/links",
        state: ReadState::Unread { new: Some(1) },
        ..Change::of(WIDGETS)
    };
    let revision = Change {
        number: 409,
        title: "refactor(api): one revision counter per run",
        branch: "refactor/api/revision",
        author: A_COLLEAGUE,
        concern: Concern::AsksMyReview,
        state: ReadState::Unread { new: None },
        ..Change::of(GIZMOS)
    };
    let backup = Change {
        number: 1694,
        title: "fix(backup): resume from the last committed offset",
        branch: "fix/backup/resume",
        checks: FAILED,
        state: ReadState::Unread { new: None },
        ..Change::of(WIDGETS)
    };
    let notes = Change {
        number: 1692,
        title: "docs: the release notes of 0.19.4",
        branch: "docs/release-notes",
        checks: NO_CHECKS,
        state: ReadState::Unread { new: Some(1) },
        ..Change::of(WIDGETS)
    };
    let two = |position| Some((position, 2));
    let mut spike = started_from("main", worktree(GIZMOS, "spike", "spike/partitions"));
    spike
        .attachments
        .insert(1, session("f7a8b9c0", String::new()));
    let fail_fetch = Row {
        state: None,
        attachments: vec![
            Attachment::Worktree {
                path: String::new(),
            },
            session("e5f6a7b8", String::new()),
        ],
        children: vec![
            workspace(
                "0.19/fail-fetch/gizmos",
                fetch.in_worktree("gizmos", two(1)),
            ),
            workspace(
                "0.19/armed-failures",
                armed.in_worktree("armed-failures", two(2)),
            ),
            workspace("0.19/spike", spike),
        ],
        can_join: vec![WIDGETS.parse().expect("a repository")],
        ..worktree(GIZMOS, "fail-fetch", "")
    };
    let links = Row {
        state: None,
        attachments: vec![Attachment::Worktree {
            path: String::new(),
        }],
        children: vec![
            workspace(
                "0.19/links/gizmos",
                links_of_gizmos.in_worktree("gizmos", None),
            ),
            workspace(
                "0.19/links/widgets",
                links_of_widgets.in_worktree("widgets", None),
            ),
        ],
        ..worktree(WIDGETS, "links", "")
    };
    let in_0_19 = |row: Row| Row {
        folders: vec!["0.19".to_owned()],
        ..workspace(&format!("0.19/{}", row.title), row)
    };
    let mut offsets = not_adopted("0.19", WIDGETS, "fix_offsets", "fix/offsets");
    offsets.attachments.insert(
        1,
        session("d4e5f6a7", format!("{PLATFORM}/0.19/fix_offsets/claude")),
    );
    let mut group = Group {
        id: format!("project:{PLATFORM}"),
        title: Some(PLATFORM.to_owned()),
        rows: vec![
            workspace(
                "backup-resume",
                backup.in_session("backup-resume", "0099aabb", None),
            ),
            workspace("release-notes", notes.in_worktree("release-notes", None)),
            revision.with_no_workspace(),
            workspace("scratch", worktree(GIZMOS, "scratch", "scratch")),
            in_0_19(fail_fetch),
            in_0_19(links),
            in_0_19(worktree(WIDGETS, "main", "release/0.19")),
            Row {
                folders: vec!["0.20".to_owned(), "fixes".to_owned()],
                ..workspace(
                    "0.20/fixes/slow-start",
                    worktree(GIZMOS, "slow-start", "fix/slow-start"),
                )
            },
            offsets,
        ],
    };
    group.rows.extend(quiet_worktrees());
    group.rows.iter_mut().for_each(with_codes);
    group
}

/// The worktrees of the project that nobody adopted and in which nothing goes on, one of them unread: as many as a
/// machine gathers in a year.
fn quiet_worktrees() -> Vec<Row> {
    const KINDS: [&str; 6] = ["chore", "docs", "feat", "fix", "refactor", "spike"];
    const THINGS: [&str; 16] = [
        "alerts", "backoff", "cache", "drain", "export", "filters", "groups", "headers", "import",
        "labels", "metrics", "paging", "quota", "retry", "schema", "timeouts",
    ];
    let folders = ["0.18", "0.19", "0.20", ""];
    let repositories = [GIZMOS, WIDGETS];
    let names = KINDS
        .iter()
        .flat_map(|kind| THINGS.iter().map(move |thing| (kind, thing)));
    names
        .enumerate()
        .map(|(at, (kind, thing))| {
            let mut row = not_adopted(
                folders[at % folders.len()],
                repositories[at % repositories.len()],
                &format!("{kind}_{thing}"),
                &format!("{kind}/{thing}"),
            );
            if (*kind, *thing) == ("fix", "retry") {
                row.state = Some(ReadState::Unread { new: Some(1) });
            }
            row
        })
        .collect()
}

/// The row of a worktree in the directory of the project that is no workspace of it, in `folder`, or in none when that is
/// empty.
fn not_adopted(folder: &str, repository: &str, name: &str, branch: &str) -> Row {
    let folders: Vec<String> = (!folder.is_empty())
        .then(|| folder.to_owned())
        .into_iter()
        .collect();
    let below = folders.iter().map(String::as_str).chain([name]);
    let below = below.collect::<Vec<_>>().join("/");
    Row {
        adoption: Some(Adoption::NotAdopted),
        folders,
        ..workspace(&below, worktree(repository, name, branch))
    }
}

/// Gives each pull request of `row`, and of the rows under it, the code that the project has for its repository.
fn with_codes(row: &mut Row) {
    let code = row
        .change_ref()
        .map(|change| match change.repository.name() {
            "gizmos" => "g",
            _ => "w",
        });
    for attachment in &mut row.attachments {
        if let Attachment::PullRequest(pull_request) = attachment {
            pull_request.code = code.map(|code| code.parse().expect("a code"));
        }
    }
    row.children.iter_mut().for_each(with_codes);
}

/// `row` as the one of a workspace of the project `platform`, or of a worktree in one, at `below` its directory.
fn workspace(below: &str, row: Row) -> Row {
    let full_title = format!("{PLATFORM}/{below}");
    let at = format!("/work/{full_title}");
    let attachments = row.attachments.into_iter().map(|it| match it {
        Attachment::Worktree { .. } => Attachment::Worktree { path: at.clone() },
        Attachment::Session { id, .. } => Attachment::Session {
            id,
            name: Some(format!("{full_title}/claude")),
        },
        other => other,
    });
    Row {
        id: format!("worktree:{at}"),
        attachments: attachments.collect(),
        full_title: Some(full_title),
        ..row
    }
}

/// The group of the configured project `name`.
fn configured_project(name: &str, rows: Vec<Row>) -> Group {
    Group {
        id: format!("configured-project:{name}"),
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
    /// How I stand with it, as review would say it for the head that counts.
    state: ReadState,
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
            state: ReadState::Read,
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
                code: None,
                title: self.title.to_owned(),
                author: self.author.to_owned(),
                draft: self.draft,
                head_commit: format!("{:040x}", self.number),
                checks: Some(self.checks),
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
            full_title: None,
            folders: Vec::new(),
            state: Some(self.state),
            answered: 0,
            last_verdict: None,
            adoption: None,
            can_join: Vec::new(),
            badges: Vec::new(),
            attachments,
            children: Vec::new(),
            changed_at: None,
        }
    }

    /// The row of the worktree `name`, with the session `session` that works in it.
    fn in_session(&self, name: &str, session: &str, stack: Option<(u32, u32)>) -> Row {
        let mut row = self.in_worktree(name, stack);
        row.attachments.insert(
            1,
            self::session(
                session,
                format!(
                    "{}/{name}",
                    self.repository
                        .rsplit('/')
                        .next()
                        .unwrap_or(self.repository)
                ),
            ),
        );
        row
    }

    /// The item of this branch, which no workspace has.
    fn with_no_workspace(&self) -> Row {
        Row {
            id: format!("change:{}:{}", self.repository, self.branch),
            ..self.stacked(None)
        }
    }

    /// The row of this branch in the stack of another row, stacked on the row it is listed under.
    fn stacked(&self, stack: Option<(u32, u32)>) -> Row {
        Row {
            id: format!("branch:{}:{}", self.repository, self.branch),
            title: self.title.to_owned(),
            full_title: None,
            folders: Vec::new(),
            state: Some(self.state),
            answered: 0,
            last_verdict: None,
            adoption: None,
            can_join: Vec::new(),
            badges: Vec::new(),
            attachments: self.attachments(stack),
            children: Vec::new(),
            changed_at: None,
        }
    }
}

/// The session `id`, whose terminal is called `name`.
fn session(id: &str, name: String) -> Attachment {
    Attachment::Session {
        id: SessionId::from(id),
        name: Some(name),
    }
}

/// The row of a worktree with no pull request, on `branch`.
fn worktree(repository: &str, name: &str, branch: &str) -> Row {
    let path = worktree_path(repository, name);
    Row {
        id: format!("worktree:{path}"),
        title: name.to_owned(),
        full_title: None,
        folders: Vec::new(),
        state: Some(ReadState::Read),
        answered: 0,
        last_verdict: None,
        adoption: None,
        can_join: Vec::new(),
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
        changed_at: None,
    }
}

/// `row`, whose branch was started from the branch `base`.
fn started_from(base: &str, mut row: Row) -> Row {
    for attachment in &mut row.attachments {
        if let Attachment::Branch { base: of_it, .. } = attachment {
            *of_it = Some(base.to_owned());
        }
    }
    row
}

fn worktree_path(repository: &str, name: &str) -> String {
    let repository: Repository = repository.parse().expect("a repository");
    format!("/work/{}/{}/{name}", repository.owner(), repository.name())
}
