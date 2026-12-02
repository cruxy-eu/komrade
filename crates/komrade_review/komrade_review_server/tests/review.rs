//! Review mounted on a control server, over a forge in memory, as the desktop app sees it through its client.

use std::collections::BTreeMap;

use chrono::TimeZone;
use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_kernel::Repository;
use komrade_review::{
    BranchName, ChangeId, Checks, CommitId, Concern, FeedError, FetchSource, ForgeHost,
    PullRequestNumber, PullRequestSummary, ReviewEvent, Timestamp,
};
use komrade_review_client::{self as wire, InboxStream, ReviewClient};
use komrade_review_memory::MemoryFeed;
use komrade_review_server::{ReviewContext, ReviewEvents, ReviewServer};
use tempfile::TempDir;
use tokio::net::UnixListener;

const WIDGETS: &str = "example.com/acme/widgets";
const GADGETS: &str = "example.com/acme/gadgets";
const BRANCH: &str = "feature/one";
const BASE: &str = "main";
const HEAD: &str = "1111111111111111111111111111111111111111";
const NUMBER: u64 = 1;
const RUN: &str = "9f86d081884c7d65";

/// Review's parts in memory: the forge of `example.com`.
#[derive(Clone)]
struct Memory {
    forges: BTreeMap<ForgeHost, MemoryFeed>,
}

impl ReviewContext for Memory {
    type Forge = MemoryFeed;

    fn forges(&self) -> &BTreeMap<ForgeHost, MemoryFeed> {
        &self.forges
    }
}

impl Memory {
    /// The forge with one open pull request, which I opened: [`NUMBER`] of `widgets`, from [`BRANCH`] into [`BASE`].
    fn one_pull_request() -> Self {
        let feed = MemoryFeed::new(forge(), [pull_request(NUMBER, BRANCH)]);
        Self {
            forges: BTreeMap::from([(forge(), feed)]),
        }
    }

    fn forge(&self) -> &MemoryFeed {
        &self.forges[&forge()]
    }
}

/// Review on a control server of its own, on a Unix socket in a directory of the test's own.
struct Served {
    server: ControlServer,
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
        plane.mount(review).unwrap();
        let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
        let control = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();
        Self {
            server,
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

/// The forge that `widgets` is on.
fn forge() -> ForgeHost {
    ForgeHost::of(&widgets())
}

fn updated_at() -> Timestamp {
    chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap()
}

/// An open pull request of `widgets` that I opened, from `branch` into [`BASE`], at [`HEAD`].
fn pull_request(number: u64, branch: &str) -> PullRequestSummary {
    PullRequestSummary {
        repository: widgets(),
        number: PullRequestNumber::new(number).unwrap(),
        title: format!("change {number}"),
        author: "someone".into(),
        draft: false,
        head: BranchName::new(branch).unwrap(),
        head_commit: CommitId::new(HEAD).unwrap(),
        base: BranchName::new(BASE).unwrap(),
        from_fork: false,
        checks: Checks::default(),
        updated_at: updated_at(),
        url: format!("https://{WIDGETS}/pull/{number}"),
        concern: Some(Concern::OpenedByMe),
        fetch: FetchSource {
            address: format!("https://{WIDGETS}.git"),
            head_ref: format!("refs/pull/{number}/head"),
        },
    }
}

/// Whether the forge answered, and `widgets` has as many stacks as `stacks`.
fn delivered(stacks: usize) -> impl Fn(&wire::Inbox) -> bool {
    move |inbox| {
        inbox.part(&widgets()).is_some_and(|part| {
            matches!(part.status, wire::ForgeStatus::Current { .. }) && part.stacks.len() == stacks
        })
    }
}

#[tokio::test]
async fn following_review_makes_its_forge_work_and_brings_the_pull_requests_that_concern_me() {
    let served = Served::start(Memory::one_pull_request()).await;

    let mut follower = Follower::follow(&served.client).await;
    assert_eq!(follower.inbox, wire::Inbox::default());
    assert_eq!(follower.revision, Revision::INITIAL);
    follower.until(delivered(1)).await;

    let part = follower.inbox.part(&widgets()).unwrap();
    assert_eq!(
        part.stacks,
        vec![wire::Entry {
            branch: BRANCH.into(),
            reason: wire::Reason::Mine,
            base: BASE.into(),
            pull_request: wire::PullRequest {
                number: NUMBER,
                title: format!("change {NUMBER}"),
                author: "someone".into(),
                draft: false,
                head_commit: HEAD.into(),
                checks: wire::Checks::default(),
                updated_at: updated_at(),
                url: format!("https://{WIDGETS}/pull/{NUMBER}"),
            },
            children: Vec::new(),
        }]
    );
    served.server.stop().await;
}

#[tokio::test]
async fn what_the_forge_tells_while_someone_follows_reaches_the_follower() {
    const ASKS_MY_REVIEW: u64 = 2;
    let memory = Memory::one_pull_request();
    let served = Served::start(memory.clone()).await;
    let mut follower = Follower::follow(&served.client).await;
    follower.until(delivered(1)).await;

    memory.forge().set([
        pull_request(NUMBER, BRANCH),
        PullRequestSummary {
            concern: Some(Concern::AsksMyReview),
            ..pull_request(ASKS_MY_REVIEW, "feature/theirs")
        },
    ]);
    follower.until(delivered(2)).await;

    let reasons: Vec<(u64, wire::Reason)> = follower
        .inbox
        .part(&widgets())
        .unwrap()
        .stacks
        .iter()
        .map(|entry| (entry.pull_request.number, entry.reason))
        .collect();
    assert_eq!(
        reasons,
        [
            (NUMBER, wire::Reason::Mine),
            (ASKS_MY_REVIEW, wire::Reason::Asked)
        ]
    );
    served.server.stop().await;
}

#[tokio::test]
async fn a_follower_that_comes_later_gets_the_inbox_and_its_revision_in_the_snapshot() {
    let served = Served::start(Memory::one_pull_request()).await;
    let mut first = Follower::follow(&served.client).await;
    first.until(delivered(1)).await;

    let later = Follower::follow(&served.client).await;

    assert_eq!(later.inbox, first.inbox);
    assert_eq!(later.revision, first.revision);
    served.server.stop().await;
}

#[tokio::test]
async fn a_forge_that_fails_keeps_its_pull_requests_and_says_why_it_is_old() {
    let memory = Memory::one_pull_request();
    let served = Served::start(memory.clone()).await;
    let mut follower = Follower::follow(&served.client).await;
    follower.until(delivered(1)).await;

    memory.forge().fail(FeedError::NotSignedIn);
    follower
        .until(|inbox| {
            inbox.part(&widgets()).is_some_and(|part| {
                matches!(
                    part.status,
                    wire::ForgeStatus::Old {
                        error: wire::ForgeError::NotSignedIn,
                        ..
                    }
                )
            })
        })
        .await;

    assert_eq!(follower.inbox.part(&widgets()).unwrap().stacks.len(), 1);
    served.server.stop().await;
}

#[tokio::test]
async fn review_tells_that_a_change_appeared() {
    let mut served = Served::start(Memory::one_pull_request()).await;

    let _follower = Follower::follow(&served.client).await;

    assert_eq!(
        served.events.next().await,
        Some(ReviewEvent::ChangeAppeared {
            change: ChangeId {
                repository: widgets(),
                branch: BranchName::new(BRANCH).unwrap(),
            }
        })
    );
    served.server.stop().await;
}

#[tokio::test]
async fn refresh_answers_for_a_repository_with_a_change_and_refuses_another() {
    let served = Served::start(Memory::one_pull_request()).await;
    let mut follower = Follower::follow(&served.client).await;
    follower.until(delivered(1)).await;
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
