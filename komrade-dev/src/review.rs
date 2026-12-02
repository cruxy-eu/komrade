//! Review over seeded pull requests: one forge in memory, with what concerns me on it.
//!
//! `widgets` has a stack of three: two pull requests of mine, and one of someone else on top that asks for my review.
//! Next to it are a fix of mine whose checks still run, and a draft. `gadgets` has one that asks for my review.

use std::collections::BTreeMap;

use chrono::TimeZone;
use komrade_kernel::Repository;
use komrade_review::{
    BranchName, Checks, CommitId, Concern, FetchSource, ForgeHost, PullRequestNumber,
    PullRequestSummary, Timestamp,
};
use komrade_review_memory::MemoryFeed;
use komrade_review_server::ReviewContext;

/// The host of the seeded forge.
const FORGE: &str = "github.com";
const WIDGETS: &str = "github.com/acme/widgets";
const GADGETS: &str = "github.com/acme/gadgets";

/// The login that the seeded forge knows me by.
const ME: &str = "dev";
const SOMEONE_ELSE: &str = "robin";

/// Review's parts in memory, as `komrade-dev` hands them to the daemon.
pub struct DevReview {
    forges: BTreeMap<ForgeHost, MemoryFeed>,
}

impl ReviewContext for DevReview {
    type Forge = MemoryFeed;

    fn forges(&self) -> &BTreeMap<ForgeHost, MemoryFeed> {
        &self.forges
    }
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
    checks: Checks,
}

const ALL_PASSED: Checks = Checks {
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
        checks: Checks {
            passed: 3,
            failed: 1,
            running: 0,
        },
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
        checks: Checks {
            passed: 3,
            failed: 0,
            running: 1,
        },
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
        checks: Checks {
            passed: 0,
            failed: 0,
            running: 0,
        },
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
    },
];

impl DevReview {
    /// The forge of `github.com` with the seeded pull requests.
    pub fn seeded() -> Self {
        let forge = ForgeHost::new(FORGE).expect("a host");
        let feed = MemoryFeed::new(forge.clone(), SEEDS.iter().map(pull_request));
        Self {
            forges: BTreeMap::from([(forge, feed)]),
        }
    }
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
        head_commit: CommitId::new(&seed.head_commit.to_string().repeat(40)).expect("a commit"),
        base: BranchName::new(seed.base).expect("a branch name"),
        from_fork: false,
        checks: seed.checks,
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
        repository,
    }
}

fn seeded_at() -> Timestamp {
    chrono::Utc
        .with_ymd_and_hms(2026, 6, 26, 9, 10, 0)
        .single()
        .expect("a moment")
}
