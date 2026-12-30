//! What changes hold, to show without a daemon: the content of each change of the inbox that the app holds
//! itself, as review would say it on the stream of that change, with names that are nobody's.
//!
//! A change is named as it is anywhere, by its [`ChangeRef`]. The first of them is the change of the mockup
//! `docs/specs/pr-review-v2.html`, with a file that is new, one that is gone, one that moved, and lines that are
//! new since my last look.

use chrono::TimeDelta;
use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_shell::{ChangeRef, FilePath};
use komrade_kernel::Repository;
use komrade_review_api::{
    ChangeContent, ChangeFiles, ChangeSummary, ChangedFile, Check, CheckState, Checks,
    ContentState, FileAtHead, FileMarks, FileStatus as WireStatus, FileText, FilesAtHead,
    ForgeError, ForgeVerdict, Happened, HeadChecks, ItemText, LongText, Opened, PullRequestContent,
    ReadContent, Shown, Timeline, TimelineEntry, WhyNotRead,
};
use komrade_review_diff::{FileStatus, LineKind, Patch};
use komrade_workspaces_api::FileList;

use crate::{ChangeMessage, FilesMessage, UnseenLines};

const GADGETS: &str = "example.com/acme/gadgets";
const GIZMOS: &str = "example.com/acme/gizmos";
const WIDGETS: &str = "example.com/acme/widgets";

/// The diff of each change, by its repository and its branch.
const PATCHES: [(&str, &str, &str); 13] = [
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
];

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

/// The lines that are new since my last look, in the files of one change: its repository and its branch,
/// the path of a file, and the first and the last line of a run in that file after the change.
const UNSEEN: [(&str, &str, &str, u32, u32); 6] = [
    (
        GADGETS,
        "feature/api/operations",
        "gadgets_api/src/revision.rs",
        1,
        38,
    ),
    (
        GADGETS,
        "feature/api/operations",
        "gadgets_api/tests/serde.rs",
        32,
        60,
    ),
    (
        GADGETS,
        "feature/api/operations",
        "gadgets_server/src/stream.rs",
        39,
        39,
    ),
    (
        GADGETS,
        "feature/api/operations",
        "gadgets_server/src/stream.rs",
        41,
        42,
    ),
    (
        GADGETS,
        "feature/api/operations",
        "gadgets_server/src/stream.rs",
        46,
        50,
    ),
    (GIZMOS, "feature/fetch/fail", "src/fetch.rs", 10, 15),
];

/// The commits that every fixture is at: a head, and the commit it is compared with.
const HEAD: &str = "1111111111111111111111111111111111111111";
const BASE: &str = "0000000000000000000000000000000000000000";

/// What one change holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureChange {
    pub change: ChangeRef,
    /// The first message of its stream: its files at its head, each with its patch.
    pub message: ChangeMessage,
    /// Its lines that are new since my last look.
    pub unseen: Vec<UnseenLines>,
}

/// What each change holds: what review would say on the stream of each.
pub fn changes() -> Vec<FixtureChange> {
    PATCHES
        .iter()
        .map(|(repository, branch, patch)| {
            let unseen = UNSEEN
                .iter()
                .filter(|(of, on, ..)| (of, on) == (repository, branch))
                .map(|(_, _, path, first, last)| UnseenLines {
                    path: FilePath::new(*path),
                    first: *first,
                    last: *last,
                })
                .collect();
            FixtureChange {
                change: ChangeRef {
                    repository: repository.parse().expect("a repository"),
                    branch: (*branch).to_owned(),
                },
                message: snapshot(patch),
                unseen,
            }
        })
        .collect()
}

/// What review says of a change that no forge knows a pull request of, as the first message of its stream:
/// for a row of the inbox that names a branch and has no pull request.
pub fn without_pull_request() -> ChangeMessage {
    said(ChangeFiles::NoPullRequest)
}

/// `message`, the first message of the stream of a change, with what the inbox says of that change in it.
pub fn about(mut message: ChangeMessage, summary: ChangeSummary) -> ChangeMessage {
    if let StreamMessage::Snapshot(snapshot) = &mut message {
        snapshot.state.content = in_full(&summary);
        snapshot.state.summary = summary;
    }
    message
}

/// The pull request whose forge does not answer any more, so what it said is old.
pub const NOT_ANSWERED: u64 = 104;

/// The pull request that its forge says nothing of yet.
pub const ON_ITS_WAY: u64 = 101;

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
            description: text(include_str!("../fixtures/description.md")),
            checks: HeadChecks::Known {
                checks: checks(pull_request.checks, &pull_request.url),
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
