//! Review over seeds alone: a source of rows and a forge, both in memory.
//!
//! The rows are stated as they are written here, with no session and no worktree behind them:
//! it is the proof that the inbox is built from what a source says, whatever the source is.
//!
//! `widgets` has a row for `main`, and a stack: a worktree on `feat/auth`, the session on `feat/login`
//! that was started from it, and under that session the worktree of an agent it started, on a pull request
//! of someone else that asks for my review. Next to them are a fix whose checks still run, and a draft.
//! `gadgets` has a worktree whose pull request was closed, one whose branch was merged at the commit it is at, and a pull request
//! with no worktree, which has an item of its own.
//! Two rows have nothing attached at all.
//!
//! The clones are in memory too: they hold the head of each pull request of `widgets`, with a commit or two
//! and a patch that is written out in `seeds/`, so every one of them shows a diff and nothing is fetched.
//!
//! What review keeps is kept in the [archive](DevArchive) of `komrade-dev`, in memory: it is gone when
//! `komrade-dev` stops, and the seeded forge says it all again.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::TimeZone;
use komrade_kernel::{Repository, SessionId};
use komrade_review::{
    BranchName, ChangeDiff, ChangeId, CheckCounts, CheckState, Checks, Commit, CommitId,
    CommitRange, Concern, DiffStore, FetchSource, FileAtHead, ForgeCheck, ForgeChecks,
    ForgeContent, ForgeHost, Happened, KeptDiff, LocalHead, LongText, Looked, MergedDetails,
    MergedPullRequest, Opened, PullRequestNumber, PullRequestSummary, ReviewStore, ReviewStores,
    SourceId, Timeline, TimelineEntry, Timestamp, Unmerged, UnmergedState,
};
use komrade_review_inbox::{Attachment, GroupId, RowId, RowsStated, StatedGroup, StatedRow};
use komrade_review_memory::{MemoryClones, MemoryFeed, MemoryHead, MemoryRows};
use komrade_review_server::{ReviewContext, Titled};

use crate::archive::DevArchive;
use crate::stamps::Stamped;

/// The host of the seeded forge.
const FORGE: &str = "github.com";
const WIDGETS: &str = "github.com/acme/widgets";
const GADGETS: &str = "github.com/acme/gadgets";

/// The login that the seeded forge knows me by.
const ME: &str = "dev";
const SOMEONE_ELSE: &str = "robin";

/// Review's parts in memory, as `komrade-dev` hands them to the daemon.
pub struct DevReview {
    row_sources: BTreeMap<SourceId, Titled<MemoryRows>>,
    forges: BTreeMap<ForgeHost, Titled<MemoryFeed>>,
    clones: MemoryClones,
    archive: DevArchive,
}

impl ReviewContext for DevReview {
    type Rows = MemoryRows;
    type Forge = MemoryFeed;
    type Merging = MemoryFeed;
    type Clones = MemoryClones;
    /// The archive context of `komrade-dev`, of which review sees its own stores.
    type Stores = DevArchive;

    fn clones(&self) -> &MemoryClones {
        &self.clones
    }

    fn stores(&self) -> &DevArchive {
        &self.archive
    }

    fn row_sources(&self) -> &BTreeMap<SourceId, Titled<MemoryRows>> {
        &self.row_sources
    }

    fn forges(&self) -> &BTreeMap<ForgeHost, Titled<MemoryFeed>> {
        &self.forges
    }

    fn merging(&self, host: &ForgeHost) -> Option<&MemoryFeed> {
        self.forges.get(host).map(|forge| &forge.source)
    }
}

/// One seeded row that has a worktree: the one of a seeded session, at a path that is on no disk,
/// or one made by hand.
struct Worktree {
    path: &'static str,
    title: &'static str,
    repository: &'static str,
    branch: &'static str,
    /// The ID of its session and the name of the session's tmux session.
    session: Option<(&'static str, &'static str)>,
    started_from: Option<&'static str>,
    /// The path of the worktree whose row this one is listed under.
    under: Option<&'static str>,
    /// The pull request that merged its branch.
    merged: Option<Merged>,
    /// The number and the title of the one that was closed and not merged.
    closed: Option<(u64, &'static str)>,
}

/// One seeded pull request that was merged into `main`, with its head at the commit that its worktree is at.
struct Merged {
    number: u64,
    title: &'static str,
    /// The digit that the commit is made of.
    commit: char,
}

const WORKTREES: [Worktree; 8] = [
    Worktree {
        path: "/dev/widgets/main",
        title: "main",
        repository: WIDGETS,
        branch: "main",
        session: None,
        started_from: None,
        under: None,
        merged: None,
        closed: None,
    },
    Worktree {
        path: "/dev/widgets/auth",
        title: "auth",
        repository: WIDGETS,
        branch: "feat/auth",
        session: None,
        started_from: None,
        under: None,
        merged: None,
        closed: None,
    },
    Worktree {
        path: "/dev/a1b2c3d4",
        title: "add login form",
        repository: WIDGETS,
        branch: "feat/login",
        session: Some(("a1b2c3d4", "widgets/login")),
        started_from: Some("feat/auth"),
        under: None,
        merged: None,
        closed: None,
    },
    Worktree {
        path: "/dev/widgets/remember-me",
        title: "remember-me",
        repository: WIDGETS,
        branch: "feat/remember-me",
        session: None,
        started_from: Some("feat/login"),
        under: Some("/dev/a1b2c3d4"),
        merged: None,
        closed: None,
    },
    Worktree {
        path: "/dev/e5f6a7b8",
        title: "fix the api timeout",
        repository: WIDGETS,
        branch: "fix/api-timeout",
        session: Some(("e5f6a7b8", "widgets/api-timeout")),
        started_from: Some("main"),
        under: None,
        merged: None,
        closed: None,
    },
    Worktree {
        path: "/dev/0099aabb",
        title: "remove dead code",
        repository: WIDGETS,
        branch: "chore/cleanup",
        session: Some(("0099aabb", "widgets/cleanup")),
        started_from: Some("main"),
        under: None,
        merged: None,
        closed: None,
    },
    Worktree {
        path: "/dev/gadgets/scratch",
        title: "scratch",
        repository: GADGETS,
        branch: "scratch",
        session: None,
        started_from: None,
        under: None,
        merged: None,
        closed: Some((2, "Try another upload")),
    },
    Worktree {
        path: "/dev/gadgets/icons",
        title: "icons",
        repository: GADGETS,
        branch: "feat/icons",
        session: None,
        started_from: Some("main"),
        under: None,
        merged: Some(Merged {
            number: 3,
            title: "Draw the icons",
            commit: '7',
        }),
        closed: None,
    },
];

/// The name of the row of the worktree at `path`.
fn row_id(path: &str) -> RowId {
    RowId::new(&format!("worktree:{path}"))
}

impl Worktree {
    fn change(&self) -> ChangeId {
        ChangeId {
            repository: self.repository.parse().expect("a repository"),
            branch: BranchName::new(self.branch).expect("a branch name"),
        }
    }

    /// The pull request that merged its branch, as the forge says it.
    fn merged(&self) -> Option<MergedPullRequest> {
        let merged = self.merged.as_ref()?;
        Some(MergedPullRequest {
            number: PullRequestNumber::new(merged.number).expect("a pull request number"),
            head: commit(merged.commit),
            at: seeded_at(),
            details: Some(MergedDetails {
                title: merged.title.to_owned(),
                base: BranchName::new("main").expect("a branch name"),
                url: format!("https://{}/pull/{}", self.repository, merged.number),
            }),
        })
    }

    /// The pull request of its branch that was not merged, as the forge says it.
    fn unmerged(&self) -> Option<Unmerged> {
        let (number, title) = self.closed?;
        Some(Unmerged {
            number: PullRequestNumber::new(number).expect("a pull request number"),
            state: UnmergedState::Closed,
            title: title.to_owned(),
            base: BranchName::new("main").expect("a branch name"),
            url: format!("https://{}/pull/{number}", self.repository),
        })
    }

    /// The commit that it is at, when its seed says one. No clone is behind it.
    fn head(&self) -> Option<LocalHead> {
        Some(LocalHead {
            commit: commit(self.merged.as_ref()?.commit),
            at: seeded_at(),
            source: FetchSource {
                address: self.path.to_owned(),
                head_ref: format!("refs/heads/{}", self.branch),
            },
        })
    }
}

/// The row of a seeded worktree, in the group of a configured project that is called after its repository.
fn worktree_row(worktree: &Worktree) -> StatedRow {
    let change = worktree.change();
    let repository = &change.repository;
    let project = format!("{}/{}", repository.owner(), repository.name());
    let mut attachments = vec![Attachment::Worktree {
        path: PathBuf::from(worktree.path),
    }];
    attachments.extend(worktree.session.map(|(id, name)| Attachment::Session {
        id: SessionId::from(id),
        name: name.to_owned(),
    }));
    attachments.push(Attachment::Branch {
        change,
        base: worktree
            .started_from
            .map(|base| BranchName::new(base).expect("a branch name")),
    });
    StatedRow {
        group: Some(StatedGroup {
            id: GroupId::new(&format!("configured-project:{project}")),
            title: Some(project),
        }),
        parent: worktree.under.map(row_id),
        attachments,
        head: worktree.head(),
        ..StatedRow::new(row_id(worktree.path), worktree.title)
    }
}

/// Every seeded row: the worktrees, and two rows that have a name and a title and nothing else.
fn rows() -> Vec<StatedRow> {
    let note = RowId::new("note:welcome");
    let under_the_note = StatedRow {
        parent: Some(note.clone()),
        badges: vec!["seed".to_owned()],
        ..StatedRow::new(RowId::new("note:nested"), "and so has the row under it")
    };
    let mut rows: Vec<StatedRow> = WORKTREES.iter().map(worktree_row).collect();
    rows.push(StatedRow::new(note, "This row has nothing attached"));
    rows.push(under_the_note);
    rows
}

/// One seeded pull request.
struct Seed {
    repository: &'static str,
    number: u64,
    title: &'static str,
    author: &'static str,
    draft: bool,
    head: &'static str,
    base: &'static str,
    /// The digit that its head commit is made of.
    head_commit: char,
    checks: CheckCounts,
    /// What it changes, as the clones hold it. A pull request without it has a head that cannot be fetched.
    diff: Option<SeededDiff>,
}

/// What a seeded pull request changes.
struct SeededDiff {
    /// The first line of the message of each of its commits, the oldest first.
    commits: &'static [&'static str],
    /// Its diff, as git would write it.
    patch: &'static str,
}

/// The digit that the commit every seeded head is compared with is made of.
const MERGE_BASE: char = '0';

const ALL_PASSED: CheckCounts = CheckCounts {
    passed: 4,
    failed: 0,
    running: 0,
};

const SEEDS: [Seed; 6] = [
    Seed {
        repository: WIDGETS,
        number: 11,
        title: "Add the auth middleware",
        author: ME,
        draft: false,
        head: "feat/auth",
        base: "main",
        head_commit: 'd',
        checks: ALL_PASSED,
        diff: Some(SeededDiff {
            commits: &["Add the auth middleware", "Ask for a session on /widgets"],
            patch: include_str!("../seeds/auth.patch"),
        }),
    },
    Seed {
        repository: WIDGETS,
        number: 12,
        title: "Add the login form",
        author: ME,
        draft: false,
        head: "feat/login",
        base: "feat/auth",
        head_commit: 'a',
        checks: ALL_PASSED,
        diff: Some(SeededDiff {
            commits: &["Add the login form"],
            patch: include_str!("../seeds/login.patch"),
        }),
    },
    Seed {
        repository: WIDGETS,
        number: 14,
        title: "Remember me on login",
        author: SOMEONE_ELSE,
        draft: false,
        head: "feat/remember-me",
        base: "feat/login",
        head_commit: 'e',
        checks: CheckCounts {
            passed: 3,
            failed: 1,
            running: 0,
        },
        diff: Some(SeededDiff {
            commits: &["Let a session last a month", "Add the checkbox"],
            patch: include_str!("../seeds/remember-me.patch"),
        }),
    },
    Seed {
        repository: WIDGETS,
        number: 9,
        title: "Fix the API timeout",
        author: ME,
        draft: false,
        head: "fix/api-timeout",
        base: "main",
        head_commit: 'b',
        checks: CheckCounts {
            passed: 3,
            failed: 0,
            running: 1,
        },
        diff: Some(SeededDiff {
            commits: &["Give up on a request that takes too long"],
            patch: include_str!("../seeds/api-timeout.patch"),
        }),
    },
    Seed {
        repository: WIDGETS,
        number: 15,
        title: "Remove dead code",
        author: ME,
        draft: true,
        head: "chore/cleanup",
        base: "main",
        head_commit: 'c',
        checks: CheckCounts {
            passed: 0,
            failed: 0,
            running: 0,
        },
        diff: Some(SeededDiff {
            commits: &["Remove the first importer"],
            patch: include_str!("../seeds/cleanup.patch"),
        }),
    },
    Seed {
        repository: GADGETS,
        number: 3,
        title: "Retry the upload",
        author: SOMEONE_ELSE,
        draft: false,
        head: "fix/upload-retry",
        base: "main",
        head_commit: 'f',
        checks: ALL_PASSED,
        diff: None,
    },
];

impl DevReview {
    /// The seeded rows, stated once, and the forge of `github.com` with the seeded pull requests,
    /// over `archive`.
    pub fn seeded(archive: DevArchive) -> Self {
        let forge = ForgeHost::new(FORGE).expect("a host");
        let feed = MemoryFeed::new(forge.clone(), SEEDS.iter().map(pull_request));
        for seed in &SEEDS {
            feed.hold_content(pull_request(seed).id(), in_full(seed));
        }
        for worktree in &WORKTREES {
            if let Some(merged) = worktree.merged() {
                feed.merge(worktree.change(), merged);
            }
            if let Some(unmerged) = worktree.unmerged() {
                feed.hold_unmerged(worktree.change(), unmerged);
            }
        }
        let seeds = MemoryRows::new(RowsStated {
            as_of: seeded_at(),
            looked: Looked::Everywhere,
            groups: Vec::new(),
            rows: rows(),
        });
        Self {
            row_sources: BTreeMap::from([(SourceId::new("seeds"), Titled::new("Seeds", seeds))]),
            forges: BTreeMap::from([(forge, Titled::new("GitHub, seeded", feed))]),
            clones: clones(),
            archive,
        }
    }
}

/// Keeps in `archive` what I wrote about the login form, with the diff that I reviewed.
pub async fn seed_stamps(archive: &DevArchive) -> Result<(), Box<dyn std::error::Error>> {
    let seed = SEEDS.iter().find(|seed| seed.head == "feat/login");
    let seed = seed.expect("the seed of the login form");
    let head = head(seed).expect("what it changes");
    let files = files_of(&head.diff.patch);
    let stamped = Stamped {
        change: ChangeId {
            branch: BranchName::new(seed.head).expect("a branch name"),
            repository: head.repository,
        },
        range: head.range,
        patch: &head.diff.patch.parse().expect("the patch of a seed"),
        at: seeded_at(),
    };
    // One patch for each file.
    let patches = head.diff.patch.split("\ndiff --git ");
    let patches = patches.enumerate().map(|(at, patch)| match at {
        0 => format!("{}\n", patch.trim_end()),
        _ => format!("diff --git {}\n", patch.trim_end()),
    });
    let diff = KeptDiff::new(patches.collect());
    let log = stamped.log(&diff, |path| match files.get(path) {
        Some(FileAtHead::Text(text)) => text.clone(),
        other => panic!("{path} is a text of the seed, and not {other:?}"),
    });
    archive.kept_diffs().save(&diff).await?;
    archive.review_logs().save(&log).await?;
    Ok(())
}

/// The commit that is made of `digit`.
fn commit(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).expect("a commit")
}

/// The clones with every head that a seed says the changes of, and the files of each.
fn clones() -> MemoryClones {
    let clones = MemoryClones::default();
    for head in SEEDS.iter().filter_map(head) {
        for (path, file) in files_of(&head.diff.patch) {
            clones.hold_file(&head.repository, &head.range.head, &path, file);
        }
        clones.hold(head);
    }
    clones
}

/// The head of a seeded pull request as the clones hold it, when the seed says what it changes.
fn head(seed: &Seed) -> Option<MemoryHead> {
    let diff = seed.diff.as_ref()?;
    let commits = diff.commits.iter().enumerate().map(|(at, title)| Commit {
        // The last commit is the head, and the ones before it have a name that is theirs alone.
        id: if at + 1 == diff.commits.len() {
            commit(seed.head_commit)
        } else {
            CommitId::new(&format!("{at:0>39}{}", seed.head_commit)).expect("a commit")
        },
        title: (*title).to_owned(),
        author: seed.author.to_owned(),
        authored_at: seeded_at(),
    });
    Some(MemoryHead {
        repository: seed.repository.parse().expect("a repository"),
        range: CommitRange {
            base: commit(MERGE_BASE),
            head: commit(seed.head_commit),
        },
        diff: ChangeDiff {
            commits: commits.collect(),
            patch: diff.patch.to_owned(),
        },
    })
}

/// Each file of `patch` whole, as far as the patch tells: a line that it leaves out is there, and says so.
fn files_of(patch: &str) -> BTreeMap<String, FileAtHead> {
    let mut files: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut path = None;
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            path = None;
        } else if let Some(new) = line.strip_prefix("+++ b/") {
            path = Some(new.to_owned());
        } else if let Some(path) = &path {
            let lines = files.entry(path.clone()).or_default();
            if let Some(ranges) = line.strip_prefix("@@ ") {
                let start = ranges.split_once('+').map(|(_, new)| new);
                let start = start.and_then(|new| new.split([',', ' ']).next());
                let start: usize = start.and_then(|start| start.parse().ok()).unwrap_or(1);
                lines.resize(
                    start.saturating_sub(1),
                    "// a line that the seed leaves out",
                );
            } else if let Some(text) = line.strip_prefix(['+', ' ']) {
                lines.push(text);
            }
        }
    }
    let whole = |lines: Vec<&str>| lines.iter().map(|line| format!("{line}\n")).collect();
    files
        .into_iter()
        .map(|(path, lines)| (path, FileAtHead::Text(whole(lines))))
        .collect()
}

/// The summary of a seeded pull request. One that I did not open asks for my review.
fn pull_request(seed: &Seed) -> PullRequestSummary {
    let repository: Repository = seed.repository.parse().expect("a repository");
    let number = seed.number;
    PullRequestSummary {
        number: PullRequestNumber::new(number).expect("a pull request number"),
        title: seed.title.to_owned(),
        author: seed.author.to_owned(),
        draft: seed.draft,
        head: BranchName::new(seed.head).expect("a branch name"),
        head_commit: commit(seed.head_commit),
        base: BranchName::new(seed.base).expect("a branch name"),
        from_fork: false,
        checks: Checks::Counted(seed.checks),
        updated_at: seeded_at(),
        url: format!("https://{repository}/pull/{number}"),
        concern: Some(if seed.author == ME {
            Concern::OpenedByMe
        } else {
            Concern::AsksMyReview
        }),
        fetch: FetchSource {
            address: format!("https://{repository}.git"),
            head_ref: format!("refs/pull/{number}/head"),
        },
        stack: None,
        repository,
    }
}

/// What the seeded forge says of the pull request of `seed` in full: as many checks as its row counts, its commits, and
/// what somebody said of it.
fn in_full(seed: &Seed) -> ForgeContent {
    let page = format!("https://{}/pull/{}", seed.repository, seed.number);
    let checks = [
        (CheckState::Failed, seed.checks.failed),
        (CheckState::Running, seed.checks.running),
        (CheckState::Passed, seed.checks.passed),
    ];
    let states = checks
        .into_iter()
        .flat_map(|(state, count)| (0..count).map(move |_| state));
    let checks = states.enumerate().map(|(at, state)| ForgeCheck {
        name: format!("CI / job {}", at + 1),
        state,
        url: Some(format!("{page}/checks")),
    });
    let commits = head(seed).map(|head| head.diff.commits).unwrap_or_default();
    let mut entries: Vec<TimelineEntry> = commits
        .into_iter()
        .map(|commit| TimelineEntry {
            by: Some(seed.author.to_owned()),
            at: commit.authored_at,
            what: Happened::Commit {
                commit: commit.id,
                title: LongText::whole(commit.title),
            },
        })
        .collect();
    entries.push(TimelineEntry {
        by: Some(SOMEONE_ELSE.to_owned()),
        at: seeded_at(),
        what: Happened::Comment {
            text: LongText::whole("Can the *second* case have a test of its own?"),
            url: format!("{page}#comment"),
        },
    });
    ForgeContent {
        head_commit: commit(seed.head_commit),
        opened: Opened {
            by: Some(seed.author.to_owned()),
            at: seeded_at() - chrono::TimeDelta::days(3),
        },
        description: LongText::whole(format!(
            "{}.\n\n- It comes from `{}`\n- It goes into `{}`",
            seed.title, seed.head, seed.base
        )),
        checks: ForgeChecks::Known {
            checks: checks.collect(),
            left_out: 0,
        },
        timeline: Timeline {
            entries,
            left_out: 0,
        },
    }
}

fn seeded_at() -> Timestamp {
    chrono::Utc
        .with_ymd_and_hms(2026, 6, 26, 9, 10, 0)
        .single()
        .expect("a moment")
}

#[cfg(test)]
mod tests {
    use komrade_review::{
        ChangeFiles, ChangeHead, Clones, Delivery, FetchedHead, HeadToFetch, Input, MergedBranch,
        MergesFound, Output, Review, ReviewConfig, ReviewStores, Stands,
    };
    use komrade_review_inbox::{CheckoutAt, InboxProjection, Row};

    use super::*;

    /// Review and the inbox once the seeds were stated and delivered, handed to them as review's server does:
    /// the branches of the rows to review and then the rows to the inbox, and each event of review to the inbox.
    fn stated_and_delivered() -> (Review, InboxProjection) {
        let seeds = SourceId::new("seeds");
        let forge = ForgeHost::new(FORGE).unwrap();
        let mut review = Review::new(ReviewConfig::new([(
            forge.clone(),
            "GitHub, seeded".to_owned(),
        )]));
        let mut inbox =
            InboxProjection::new([(seeds.clone(), "Seeds".to_owned())], review.changes());
        let stated = RowsStated {
            as_of: seeded_at(),
            looked: Looked::Everywhere,
            groups: Vec::new(),
            rows: rows(),
        };
        let inputs = [
            Input::BranchesStated {
                source: seeds.clone(),
                stated: stated.branches(),
            },
            Input::Delivered(Delivery {
                host: forge,
                pull_requests: SEEDS.iter().map(pull_request).collect(),
            }),
            Input::MergesFound(MergesFound {
                host: ForgeHost::new(FORGE).unwrap(),
                branches: WORKTREES
                    .iter()
                    .map(|worktree| MergedBranch {
                        change: worktree.change(),
                        pull_requests: worktree.merged().into_iter().collect(),
                        unmerged: worktree.unmerged(),
                    })
                    .collect(),
            }),
        ];
        inbox.stated(&seeds, stated);
        for input in inputs {
            for output in review.handle(input, seeded_at()) {
                if let Output::Emit(event) = output {
                    inbox.heard(&event);
                }
            }
        }
        inbox.settle(review.changes());
        (review, inbox)
    }

    #[tokio::test]
    async fn every_pull_request_of_a_seeded_row_has_files_that_review_reads() {
        let seeded = DevReview::seeded(DevArchive::default());
        let (mut review, _) = stated_and_delivered();

        let mut read = Vec::new();
        for seed in SEEDS.iter().filter(|seed| seed.repository == WIDGETS) {
            let summary = pull_request(seed);
            let change = ChangeId {
                repository: summary.repository.clone(),
                branch: summary.head.clone(),
            };
            let followers = Input::ChangeFollowersChanged {
                change: change.clone(),
                unread: ChangeHead::Pushed,
                followers: 1,
            };
            review.handle(followers, seeded_at());
            let wanted = HeadToFetch {
                repository: summary.repository.clone(),
                source: summary.fetch.clone(),
                which: ChangeHead::Pushed,
                head: summary.head_commit.clone(),
                base: summary.base.clone(),
            };
            let fetched = seeded.clones.fetch(&wanted).await;
            let FetchedHead { range, base } = fetched.expect("the head is held");
            let diff = seeded
                .clones
                .read(&summary.repository, &range)
                .await
                .expect("the head is read");
            review.handle(
                Input::Fetched {
                    change: change.clone(),
                    which: ChangeHead::Pushed,
                    against: summary.base.clone(),
                    range,
                    base,
                    diff,
                    counted: Vec::new(),
                },
                seeded_at(),
            );
            let ChangeFiles::Ready(files) = &review
                .content(&change, ChangeHead::Pushed)
                .expect("its forge has it")
                .files
            else {
                panic!("the patch of #{} is no diff", seed.number);
            };
            read.push((seed.number, files.commits.len(), files.files.len()));
        }

        assert_eq!(
            read,
            [(11, 2, 2), (12, 1, 2), (14, 2, 2), (9, 1, 2), (15, 1, 2)]
        );
    }

    fn titles(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.title.as_str()).collect()
    }

    #[test]
    fn the_seeds_alone_make_the_whole_inbox_with_rows_that_have_nothing_attached() {
        let (_, inbox) = stated_and_delivered();

        let groups = &inbox.inbox().groups;
        let listed: Vec<(Option<&str>, Vec<&str>)> = groups
            .iter()
            .map(|group| (group.title.as_deref(), titles(&group.rows)))
            .collect();
        assert_eq!(
            listed,
            [
                (None, vec!["This row has nothing attached"]),
                (
                    Some("acme/gadgets"),
                    vec!["scratch", "icons", "Retry the upload"]
                ),
                (
                    Some("acme/widgets"),
                    vec![
                        "main",
                        "auth",
                        "add login form",
                        "fix the api timeout",
                        "remove dead code",
                    ]
                ),
            ]
        );
        let merged = groups[1].rows[1]
            .attachments
            .iter()
            .find_map(|it| match it {
                Attachment::MergedPullRequest {
                    number, checkout, ..
                } => Some((number.get(), *checkout)),
                _ => None,
            });
        assert_eq!(merged, Some((3, CheckoutAt::MergedCommit)));
        let note = &groups[0].rows[0];
        assert_eq!(note.attachments, []);
        assert_eq!(titles(&note.children), ["and so has the row under it"]);
        let login = &groups[2].rows[2];
        assert_eq!(
            titles(&login.children),
            ["Add the auth middleware", "remember-me"],
            "the session's stack: the pull request below it, and the worktree it started on the one stacked on it"
        );
        assert_eq!(login.children[1].children, []);
    }
    #[tokio::test]
    async fn the_login_form_has_a_stamp_for_each_way_in_which_one_stands() {
        let archive = DevArchive::default();
        seed_stamps(&archive).await.unwrap();
        let change = ChangeId {
            repository: WIDGETS.parse().unwrap(),
            branch: "feat/login".parse().unwrap(),
        };
        let log = archive.review_logs().load(&change).await.unwrap().unwrap();
        let stand: Vec<Stands> = log.threads().map(|it| log.stands(it)).collect();
        assert_eq!(
            stand,
            [
                Stands::Resolved,
                Stands::Sent,
                Stands::NotSent,
                Stands::NotSent
            ]
        );
        let review = log.last_review().unwrap();
        let diff = archive.kept_diffs().load(review.diff.state().unwrap());
        assert!(diff.await.unwrap().is_some());
    }
}
