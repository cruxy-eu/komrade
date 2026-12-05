//! What changes hold, to show without a daemon: the content of each change of the inbox that the app holds
//! itself, as review would say it on the stream of that change, with names that are nobody's.
//!
//! A change is named as it is anywhere, by its [`ChangeRef`]. The first of them is the change of the mockup
//! `docs/specs/pr-review-v2.html`, with a file that is new, one that is gone, one that moved, and lines that are
//! new since my last look.

use komrade_control_api::{Revision, RunId, Snapshot, StreamMessage};
use komrade_hq_shell::{ChangeRef, FilePath};
use komrade_review_api::{
    ChangeContent, ChangeFiles, ChangeSummary, ChangedFile, FileStatus as WireStatus, FilesAtHead,
};
use komrade_review_diff::{FileStatus, Patch};

use crate::{ChangeMessage, UnseenLines};

const GADGETS: &str = "example.com/acme/gadgets";
const GIZMOS: &str = "example.com/acme/gizmos";
const WIDGETS: &str = "example.com/acme/widgets";

/// The diff of each change, by its repository and its branch.
const PATCHES: [(&str, &str, &str); 11] = [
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
];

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

/// The first message of the stream of a change whose diff is `patch`.
fn snapshot(patch: &str) -> ChangeMessage {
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
    }))
}

/// The first message of the stream of a change whose files stand as `files`, of a run that no daemon has.
fn said(files: ChangeFiles) -> ChangeMessage {
    StreamMessage::Snapshot(Snapshot {
        run: RunId::from_random_bits(0),
        revision: Revision::new(1),
        state: ChangeContent {
            summary: ChangeSummary::default(),
            files,
        },
    })
}
