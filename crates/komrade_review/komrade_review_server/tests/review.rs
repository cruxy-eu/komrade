//! Review mounted on a control server, over a forge in memory and the checkouts it is handed,
//! as the desktop app sees it through its client.

use std::collections::BTreeMap;

use chrono::{TimeDelta, TimeZone};
use komrade_control_api::{Revision, RunId, StreamMessage};
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{ControlPlane, ControlServer, ControlServerConfiguration};
use komrade_kernel::{Repository, SessionId};
use komrade_review::{
    BranchName, ChangeId, Checkout, Checks, CommitId, Concern, FeedError, FetchSource, ForgeHost,
    ProjectLabel, PullRequestNumber, PullRequestSummary, ReviewEvent, Timestamp,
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
const WORKTREE: &str = "/work/widgets/one";
const PROJECT: &str = "acme/widgets/one";
const SESSION: &str = "a1b2c3d4";
const HEAD: &str = "1111111111111111111111111111111111111111";
const NEXT_HEAD: &str = "2222222222222222222222222222222222222222";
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
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        Self {
            forges: BTreeMap::from([(forge(), feed)]),
        }
    }

    /// The forge that never answers.
    fn silent() -> Self {
        Self {
            forges: BTreeMap::from([(forge(), MemoryFeed::silent(forge()))]),
        }
    }

    fn forge(&self) -> &MemoryFeed {
        &self.forges[&forge()]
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

/// The forge that `widgets` is on.
fn forge() -> ForgeHost {
    ForgeHost::of(&widgets())
}

/// The moment `minutes` after nine.
fn at(minutes: i64) -> Timestamp {
    chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap() + TimeDelta::minutes(minutes)
}

/// The worktree of the session [`SESSION`], which has [`BRANCH`] of `widgets` checked out and was started from [`BASE`].
fn checkout() -> Checkout {
    Checkout {
        worktree: WORKTREE.into(),
        repository: widgets(),
        branch: BranchName::new(BRANCH).unwrap(),
        project: Some(ProjectLabel::new(PROJECT)),
        sessions: vec![SessionId::from(SESSION)],
        started_from: Some(BranchName::new(BASE).unwrap()),
    }
}

/// The open pull request [`NUMBER`] of `widgets` that I opened, from [`BRANCH`] into [`BASE`], at `head_commit`.
fn pull_request(head_commit: &str) -> PullRequestSummary {
    PullRequestSummary {
        repository: widgets(),
        number: PullRequestNumber::new(NUMBER).unwrap(),
        title: format!("change {NUMBER}"),
        author: "someone".into(),
        draft: false,
        head: BranchName::new(BRANCH).unwrap(),
        head_commit: CommitId::new(head_commit).unwrap(),
        base: BranchName::new(BASE).unwrap(),
        from_fork: false,
        checks: Checks::default(),
        updated_at: at(0),
        url: format!("https://{WIDGETS}/pull/{NUMBER}"),
        concern: Some(Concern::OpenedByMe),
        fetch: FetchSource {
            address: format!("https://{WIDGETS}.git"),
            head_ref: format!("refs/pull/{NUMBER}/head"),
        },
    }
}

/// The row of [`BRANCH`] in `inbox`, when it is there.
fn row(inbox: &wire::Inbox) -> Option<&wire::Entry> {
    let part = inbox.part(&widgets())?;
    part.stacks.iter().find(|entry| entry.branch == BRANCH)
}

/// The commit of the pull request on the row of [`BRANCH`], when the row is there and has one.
fn head_commit(inbox: &wire::Inbox) -> Option<&str> {
    let pull_request = row(inbox)?.pull_request.as_ref()?;
    Some(&pull_request.head_commit)
}

/// The source of the sessions, with `status`.
fn sessions(status: wire::SourceStatus) -> wire::Source {
    wire::Source {
        source: wire::SourceKind::Sessions,
        status,
    }
}

/// The source of the forge, with `status`.
fn the_forge(status: wire::SourceStatus) -> wire::Source {
    wire::Source {
        source: wire::SourceKind::Forge {
            host: forge().to_string(),
        },
        status,
    }
}

#[tokio::test]
async fn a_follower_starts_with_an_empty_inbox_that_names_its_sources() {
    let served = Served::start(Memory::silent()).await;

    let follower = Follower::follow(&served.client).await;

    assert_eq!(
        follower.inbox,
        wire::Inbox {
            sources: vec![
                sessions(wire::SourceStatus::Waiting),
                the_forge(wire::SourceStatus::Waiting),
            ],
            repositories: Vec::new(),
        }
    );
    assert_eq!(follower.revision, Revision::INITIAL);
    served.server.stop().await;
}

#[tokio::test]
async fn a_worktree_makes_a_row_and_following_makes_the_forge_attach_its_pull_request() {
    let served = Served::start(Memory::one_pull_request()).await;
    let mut follower = Follower::follow(&served.client).await;

    served.review.checkouts_changed(at(0), vec![checkout()]);
    follower
        .until(|inbox| head_commit(inbox) == Some(HEAD))
        .await;

    assert_eq!(
        follower.inbox.part(&widgets()).unwrap().stacks,
        vec![wire::Entry {
            branch: BRANCH.into(),
            base: Some(BASE.into()),
            pull_request: Some(wire::PullRequest {
                number: NUMBER,
                title: format!("change {NUMBER}"),
                author: "someone".into(),
                draft: false,
                head_commit: HEAD.into(),
                checks: wire::Checks::default(),
                updated_at: at(0),
                url: format!("https://{WIDGETS}/pull/{NUMBER}"),
                concern: Some(wire::Concern::OpenedByMe),
            }),
            checkouts: vec![wire::Checkout {
                worktree: WORKTREE.into(),
                project: Some(PROJECT.into()),
                sessions: vec![SessionId::from(SESSION)],
                started_from: Some(BASE.into()),
            }],
            children: Vec::new(),
        }]
    );
    served.server.stop().await;
}

#[tokio::test]
async fn a_pull_request_without_a_worktree_of_mine_makes_no_row() {
    let served = Served::start(Memory::one_pull_request()).await;
    let mut follower = Follower::follow(&served.client).await;

    follower
        .until(|inbox| matches!(inbox.sources[1].status, wire::SourceStatus::Current { .. }))
        .await;

    assert_eq!(follower.inbox.repositories, []);
    served.server.stop().await;
}

#[tokio::test]
async fn the_same_checkouts_twice_and_an_older_set_publish_nothing() {
    /// The sources and the repository change when the worktree comes, and both again when it goes.
    const CHANGES: u64 = 4;
    let served = Served::start(Memory::silent()).await;
    let mut follower = Follower::follow(&served.client).await;

    served.review.checkouts_changed(at(1), vec![checkout()]);
    served.review.checkouts_changed(at(1), vec![checkout()]);
    served.review.checkouts_changed(at(0), Vec::new());
    served.review.checkouts_changed(at(2), Vec::new());
    follower
        .until(|inbox| {
            inbox.sources[0] == sessions(wire::SourceStatus::Current { at: at(2) })
                && inbox.repositories.is_empty()
        })
        .await;

    assert_eq!(
        follower.revision,
        Revision::new(Revision::INITIAL.number() + CHANGES)
    );
    served.server.stop().await;
}

#[tokio::test]
async fn what_the_forge_tells_while_someone_follows_reaches_the_follower() {
    let memory = Memory::one_pull_request();
    let served = Served::start(memory.clone()).await;
    served.review.checkouts_changed(at(0), vec![checkout()]);
    let mut follower = Follower::follow(&served.client).await;
    follower
        .until(|inbox| head_commit(inbox) == Some(HEAD))
        .await;

    memory.forge().set([pull_request(NEXT_HEAD)]);
    follower
        .until(|inbox| head_commit(inbox) == Some(NEXT_HEAD))
        .await;

    assert_eq!(
        follower.inbox.part(&widgets()).unwrap().stacks.len(),
        1,
        "the push moved the row, and made no second one"
    );
    served.server.stop().await;
}

#[tokio::test]
async fn a_follower_that_comes_later_gets_the_inbox_and_its_revision_in_the_snapshot() {
    let served = Served::start(Memory::one_pull_request()).await;
    served.review.checkouts_changed(at(0), vec![checkout()]);
    let mut first = Follower::follow(&served.client).await;
    first.until(|inbox| head_commit(inbox) == Some(HEAD)).await;

    let later = Follower::follow(&served.client).await;

    assert_eq!(later.inbox, first.inbox);
    assert_eq!(later.revision, first.revision);
    served.server.stop().await;
}

#[tokio::test]
async fn a_forge_that_fails_keeps_its_pull_requests_and_the_inbox_says_why_it_is_old() {
    let memory = Memory::one_pull_request();
    let served = Served::start(memory.clone()).await;
    served.review.checkouts_changed(at(0), vec![checkout()]);
    let mut follower = Follower::follow(&served.client).await;
    follower
        .until(|inbox| head_commit(inbox) == Some(HEAD))
        .await;

    memory.forge().fail(FeedError::NotSignedIn);
    follower
        .until(|inbox| {
            matches!(
                inbox.sources[1].status,
                wire::SourceStatus::Old {
                    error: wire::ForgeError::NotSignedIn,
                    ..
                }
            )
        })
        .await;

    assert_eq!(head_commit(&follower.inbox), Some(HEAD));
    served.server.stop().await;
}

#[tokio::test]
async fn review_tells_that_a_change_appeared() {
    let mut served = Served::start(Memory::silent()).await;

    served.review.checkouts_changed(at(0), vec![checkout()]);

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
    served.review.checkouts_changed(at(0), vec![checkout()]);
    let mut follower = Follower::follow(&served.client).await;
    follower.until(|inbox| row(inbox).is_some()).await;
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
