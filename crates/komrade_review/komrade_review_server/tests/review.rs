//! Review mounted on a control server, over its contracts in memory, as the desktop app sees it through its client.

use std::collections::BTreeMap;

use chrono::TimeZone;
use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_kernel::{MachineName, Repository};
use komrade_review::{
    BranchName, Checkout, CheckoutState, Checks, CommitId, Delivery, DiffState, LocalChange,
    PullRequestNumber, PullRequestSummary, ReviewEvent, Timestamp,
};
use komrade_review_client::{self as wire, InboxStream, ReviewClient};
use komrade_review_memory::{MemoryFeed, MemoryLocalChanges};
use komrade_review_server::{ReviewContext, ReviewEvents, ReviewServer};
use tempfile::TempDir;
use tokio::net::UnixListener;

const FORGE: &str = "example.com";
const WIDGETS: &str = "example.com/acme/widgets";
const GADGETS: &str = "example.com/acme/gadgets";
const MACHINE: &str = "laptop";
const WORKTREE: &str = "/work/one";
const BRANCH: &str = "feature/one";
const BASE: &str = "main";
const HEAD: &str = "1111111111111111111111111111111111111111";
const DIFF: &str = "d1ff";
const NUMBER: u64 = 1;
const RUN: &str = "9f86d081884c7d65";

/// Review's parts in memory: git's side with one worktree, and the forge of `example.com`.
#[derive(Clone)]
struct Memory {
    local_changes: MemoryLocalChanges,
    forges: BTreeMap<String, MemoryFeed>,
}

impl ReviewContext for Memory {
    type LocalChanges = MemoryLocalChanges;
    type Forge = MemoryFeed;

    fn local_changes(&self) -> &MemoryLocalChanges {
        &self.local_changes
    }

    fn forges(&self) -> &BTreeMap<String, MemoryFeed> {
        &self.forges
    }
}

impl Memory {
    /// The worktree of [`BRANCH`] one commit ahead of [`BASE`], and its pull request on the forge.
    fn one_change() -> Self {
        let checkout = checkout();
        let state = CheckoutState {
            base: BranchName::new(BASE).unwrap(),
            head_commit: CommitId::new(HEAD).unwrap(),
            ahead: 1,
            unpushed: 0,
            uncommitted: false,
            diff: DiffState::new(DIFF).unwrap(),
        };
        let delivery = Delivery {
            repository: widgets(),
            pull_requests: vec![PullRequestSummary {
                number: PullRequestNumber::new(NUMBER).unwrap(),
                title: "the first change".into(),
                author: "someone".into(),
                draft: false,
                head: BranchName::new(BRANCH).unwrap(),
                head_commit: CommitId::new(HEAD).unwrap(),
                base: BranchName::new(BASE).unwrap(),
                from_fork: false,
                checks: Checks::default(),
                updated_at: updated_at(),
                url: format!("https://{WIDGETS}/pull/{NUMBER}"),
            }],
        };
        Self {
            local_changes: MemoryLocalChanges::new([LocalChange {
                checkout: checkout.id(),
                state,
            }]),
            forges: BTreeMap::from([(FORGE.to_owned(), MemoryFeed::new([delivery]))]),
        }
    }
}

/// Review on a control server of its own, on a Unix socket in a directory of the test's own.
struct Served {
    server: ControlServer,
    review: ReviewServer,
    events: ReviewEvents,
    client: ReviewClient,
    _dir: TempDir,
}

impl Served {
    async fn start(memory: Memory) -> Self {
        let dir = TempDir::new().unwrap();
        let socket = dir.path().join("daemon.sock");
        let (review, events) = ReviewServer::start(memory, RUN.parse::<RunId>().unwrap());
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(review.clone()).unwrap();
        let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
        let control = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();
        Self {
            server,
            review,
            events,
            client: ReviewClient::new(control),
            _dir: dir,
        }
    }
}

/// A follower of review, with the inbox and the revision that its stream brought so far.
struct Follower {
    stream: InboxStream,
    inbox: wire::Inbox,
    revision: Revision,
}

impl Follower {
    /// Follows review, and takes the snapshot.
    async fn follow(client: &ReviewClient) -> Self {
        let mut stream = client.follow().await.unwrap();
        let StreamMessage::Snapshot(snapshot) = stream.next().await.unwrap() else {
            panic!("the stream starts with a snapshot");
        };
        assert_eq!(snapshot.run, RUN.parse::<RunId>().unwrap());
        Self {
            stream,
            inbox: snapshot.state,
            revision: snapshot.revision,
        }
    }

    /// Applies what the stream brings until the inbox is `done`, each change at a later revision.
    async fn until(&mut self, done: impl Fn(&wire::Inbox) -> bool) {
        while !done(&self.inbox) {
            match self.stream.next().await.unwrap() {
                StreamMessage::Change(change) => {
                    assert!(change.revision > self.revision);
                    self.revision = change.revision;
                    self.inbox.apply(change.change);
                }
                message => panic!("only changes follow the snapshot: {message:?}"),
            }
        }
    }
}

fn widgets() -> Repository {
    WIDGETS.parse().unwrap()
}

fn updated_at() -> Timestamp {
    chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
}

fn checkout() -> Checkout {
    Checkout {
        machine: MachineName::new(MACHINE).unwrap(),
        worktree: WORKTREE.into(),
        repository: widgets(),
        branch: BranchName::new(BRANCH).unwrap(),
        project: None,
        session: None,
        started_from: None,
    }
}

/// Whether the forge of the repository answered, and its change has both sides.
fn both_sides_known(inbox: &wire::Inbox) -> bool {
    inbox.repositories.iter().any(|part| {
        matches!(part.status, wire::ForgeStatus::Current { .. })
            && part
                .stacks
                .iter()
                .any(|entry| entry.local.is_some() && entry.pull_request.is_some())
    })
}

#[tokio::test]
async fn a_follower_gets_the_change_of_a_checkout_with_what_git_and_the_forge_know() {
    let served = Served::start(Memory::one_change()).await;
    let mut follower = Follower::follow(&served.client).await;
    assert_eq!(follower.inbox, wire::Inbox::default());
    assert_eq!(follower.revision, Revision::INITIAL);

    served.review.checkouts_changed(vec![checkout()]);
    follower.until(both_sides_known).await;

    let part = follower.inbox.part(&widgets()).unwrap();
    assert_eq!(
        part.stacks,
        vec![wire::Entry {
            branch: BRANCH.into(),
            reason: wire::Reason::Mine,
            base: BASE.into(),
            local: Some(wire::LocalState {
                head_commit: HEAD.into(),
                ahead: 1,
                unpushed: 0,
                uncommitted: false,
                diff: DIFF.into(),
            }),
            pull_request: Some(wire::PullRequest {
                number: NUMBER,
                title: "the first change".into(),
                author: "someone".into(),
                draft: false,
                head_commit: HEAD.into(),
                checks: wire::Checks::default(),
                updated_at: updated_at(),
                url: format!("https://{WIDGETS}/pull/{NUMBER}"),
            }),
            checkouts: vec![wire::Checkout {
                machine: MachineName::new(MACHINE).unwrap(),
                worktree: WORKTREE.into(),
                project: None,
                session: None,
                started_from: None,
            }],
            children: Vec::new(),
        }]
    );
    served.server.stop().await;
}

#[tokio::test]
async fn a_follower_that_comes_later_gets_the_inbox_and_its_revision_in_the_snapshot() {
    let served = Served::start(Memory::one_change()).await;
    let mut first = Follower::follow(&served.client).await;
    served.review.checkouts_changed(vec![checkout()]);
    first.until(both_sides_known).await;

    let later = Follower::follow(&served.client).await;

    assert_eq!(later.inbox, first.inbox);
    assert_eq!(later.revision, first.revision);
    served.server.stop().await;
}

#[tokio::test]
async fn review_tells_that_a_change_appeared() {
    let mut served = Served::start(Memory::one_change()).await;

    served.review.checkouts_changed(vec![checkout()]);

    assert_eq!(
        served.events.next().await,
        Some(ReviewEvent::ChangeAppeared {
            change: checkout().change()
        })
    );
    served.server.stop().await;
}

#[tokio::test]
async fn refresh_answers_for_a_repository_of_a_checkout_and_refuses_another() {
    let served = Served::start(Memory::one_change()).await;
    served.review.checkouts_changed(vec![checkout()]);
    let gadgets: Repository = GADGETS.parse().unwrap();

    let known = served
        .client
        .refresh(wire::Refresh {
            repository: Some(widgets()),
        })
        .await
        .unwrap();
    let unknown = served
        .client
        .refresh(wire::Refresh {
            repository: Some(gadgets.clone()),
        })
        .await
        .unwrap();

    assert_eq!(known, Ok(()));
    assert_eq!(
        unknown,
        Err(wire::RefreshError::UnknownRepository {
            repository: gadgets
        })
    );
    served.server.stop().await;
}
