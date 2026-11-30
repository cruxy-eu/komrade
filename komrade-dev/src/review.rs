//! Review over seeded changes: the checkouts of the seeded sessions, what git knows of each, and a forge in memory.
//!
//! `widgets` lives on a forge: `feat/login` is stacked on a pull request of someone else's,
//! and someone stacked a pull request on it. `gadgets` has no forge, so git's side is all there is.

use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::TimeZone;
use komrade_daemon::SessionCheckout;
use komrade_kernel::{MachineName, Repository, SessionId};
use komrade_review::{
    BranchName, CheckoutId, CheckoutState, Checks, CommitId, Delivery, DiffState, LocalChange,
    PullRequestNumber, PullRequestSummary, Timestamp,
};
use komrade_review_memory::{MemoryFeed, MemoryLocalChanges};
use komrade_review_server::ReviewContext;

/// The host of the seeded forge.
const FORGE: &str = "github.com";
const WIDGETS: &str = "github.com/acme/widgets";
const GADGETS: &str = "git.example.org/acme/gadgets";
const MACHINE: &str = "dev";

/// Review's parts in memory, as `komrade-dev` hands them to the daemon.
pub struct DevReview {
    local_changes: MemoryLocalChanges,
    forges: BTreeMap<String, MemoryFeed>,
}

impl ReviewContext for DevReview {
    type LocalChanges = MemoryLocalChanges;
    type Forge = MemoryFeed;

    fn local_changes(&self) -> &MemoryLocalChanges {
        &self.local_changes
    }

    fn forges(&self) -> &BTreeMap<String, MemoryFeed> {
        &self.forges
    }
}

/// One seeded checkout: the worktree of a seeded session, and what git knows of it.
struct Seed {
    session: &'static str,
    repository: &'static str,
    branch: &'static str,
    base: &'static str,
    head: char,
    ahead: u32,
    unpushed: u32,
    uncommitted: bool,
}

/// The worktrees of the seeded sessions, at the paths the dev overview shows.
const SEEDS: [Seed; 3] = [
    Seed {
        session: "a1b2c3d4",
        repository: WIDGETS,
        branch: "feat/login",
        base: "feat/auth",
        head: 'a',
        ahead: 2,
        unpushed: 1,
        uncommitted: false,
    },
    Seed {
        session: "e5f6a7b8",
        repository: WIDGETS,
        branch: "fix/api-timeout",
        base: "main",
        head: 'b',
        ahead: 1,
        unpushed: 0,
        uncommitted: true,
    },
    Seed {
        session: "0099aabb",
        repository: GADGETS,
        branch: "chore/cleanup",
        base: "main",
        head: 'c',
        ahead: 3,
        unpushed: 3,
        uncommitted: false,
    },
];

impl DevReview {
    /// Git's side with the seeded worktrees, and the forge of `github.com` with the pull requests of `widgets`.
    pub fn seeded() -> Self {
        let states = SEEDS.iter().map(|seed| LocalChange {
            checkout: CheckoutId {
                machine: machine(),
                worktree: worktree(seed),
            },
            state: CheckoutState {
                base: branch(seed.base),
                head_commit: commit(seed.head),
                ahead: seed.ahead,
                unpushed: seed.unpushed,
                uncommitted: seed.uncommitted,
                diff: DiffState::new(&seed.head.to_string().repeat(8)).expect("a hash"),
            },
        });
        let widgets = Delivery {
            repository: repository(WIDGETS),
            pull_requests: vec![
                pull_request(11, "Add the auth middleware", "feat/auth", "main", 'd'),
                pull_request(12, "Add the login form", "feat/login", "feat/auth", 'a'),
                pull_request(
                    14,
                    "Remember me on login",
                    "feat/remember-me",
                    "feat/login",
                    'e',
                ),
                pull_request(9, "Fix the API timeout", "fix/api-timeout", "main", 'b'),
            ],
        };
        Self {
            local_changes: MemoryLocalChanges::new(states),
            forges: BTreeMap::from([(FORGE.to_owned(), MemoryFeed::new([widgets]))]),
        }
    }
}

/// The checkouts of the fleet: one for each seeded session.
pub fn checkouts() -> Vec<SessionCheckout> {
    SEEDS
        .iter()
        .map(|seed| SessionCheckout {
            machine: machine(),
            worktree: worktree(seed),
            repository: repository(seed.repository),
            branch: seed.branch.to_owned(),
            project: None,
            session: Some(SessionId::from(seed.session)),
            started_from: Some(seed.base.to_owned()),
        })
        .collect()
}

fn machine() -> MachineName {
    MachineName::new(MACHINE).expect("a machine name")
}

fn worktree(seed: &Seed) -> PathBuf {
    format!("/dev/{}", seed.session).into()
}

fn pull_request(
    number: u64,
    title: &str,
    head: &str,
    base: &str,
    head_commit: char,
) -> PullRequestSummary {
    PullRequestSummary {
        number: PullRequestNumber::new(number).expect("a pull request number"),
        title: title.to_owned(),
        author: "dev".to_owned(),
        draft: false,
        head: branch(head),
        head_commit: commit(head_commit),
        base: branch(base),
        from_fork: false,
        checks: Checks {
            passed: 4,
            failed: u32::from(number == 14),
            running: u32::from(number == 9),
        },
        updated_at: seeded_at(),
        url: format!("https://{WIDGETS}/pull/{number}"),
    }
}

fn seeded_at() -> Timestamp {
    chrono::Utc
        .with_ymd_and_hms(2026, 6, 26, 9, 10, 0)
        .single()
        .expect("a moment")
}

fn repository(name: &str) -> Repository {
    name.parse().expect("a repository")
}

fn branch(name: &str) -> BranchName {
    BranchName::new(name).expect("a branch name")
}

fn commit(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).expect("a commit")
}
