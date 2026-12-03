//! What pull requests change, to show without a daemon: the patch of each pull request of the inbox that the app
//! holds itself, as git would write it, with names that are nobody's.
//!
//! A pull request is named as it is anywhere, by its [`PullRequestRef`]. The first of them is the change of
//! the mockup `docs/specs/pr-review-v2.html`, with a file that is new, one that is gone, one that moved, and lines
//! that are new since my last look.

use komrade_hq_shell::{FilePath, PullRequestRef};

use crate::{ChangedFiles, UnseenLines};

const GADGETS: &str = "example.com/acme/gadgets";
const GIZMOS: &str = "example.com/acme/gizmos";
const WIDGETS: &str = "example.com/acme/widgets";

/// The patch of each pull request, by its repository and its number.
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

/// What one pull request changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureChange {
    pub pull_request: PullRequestRef,
    pub files: ChangedFiles,
}

/// What each pull request changes: what review would say on the stream of each change.
pub fn changes() -> Vec<FixtureChange> {
    PATCHES
        .iter()
        .map(|(repository, number, patch)| {
            let unseen = UNSEEN
                .iter()
                .filter(|(of, pull_request, ..)| (of, pull_request) == (repository, number))
                .map(|(_, _, path, first, last)| UnseenLines {
                    path: FilePath::new(*path),
                    first: *first,
                    last: *last,
                })
                .collect();
            FixtureChange {
                pull_request: PullRequestRef {
                    repository: repository.parse().expect("a repository"),
                    number: *number,
                },
                files: ChangedFiles {
                    patch: (*patch).to_owned(),
                    unseen,
                },
            }
        })
        .collect()
}
