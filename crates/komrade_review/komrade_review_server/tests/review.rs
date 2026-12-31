//! Review mounted on a control server, over a source of rows and a forge in memory,
//! as the desktop app sees it through its client.

use std::collections::BTreeMap;

use chrono::{TimeDelta, TimeZone};
use komrade_control_api::{Actor, Revision, RunId, StreamMessage, Token};
use komrade_control_client::{ControlClient, ControlClientConfiguration, SendError};
use komrade_control_server::{
    ControlPlane, ControlServer, ControlServerConfiguration, FeatureServer, NotProven, Proofs,
    Reply, SubjectServer,
};
use komrade_kernel::{ItemNumber, Repository, SessionId};
use komrade_review::{
    AskForge, AskedBecause, BranchName, ChangeDiff, ChangeId, Checks, Clones, Commit, CommitId,
    CommitRange, Concern, Extent, FeedError, FetchSource, FileAtHead, ForgeAsked, ForgeChecks,
    ForgeContent, ForgeHost, ForgeItem, ForgeQuestion, ForgeSwitch, IssueState, ItemKind,
    KnownSince, LongText, Looked, LookedUp, MergedAt, MergedBranch, MergedPullRequest, Opened,
    PullRequestNumber, PullRequestSummary, ReviewConfig, ReviewEvent, SourceId, Timeline,
    Timestamp, TitleWords,
};
use komrade_review_client::{self as wire, InboxStream, ReviewClient};
use komrade_review_inbox::{Attachment, GroupId, RowId, RowsStated, StatedGroup, StatedRow};
use komrade_review_memory::{
    AnotherFetch, MemoryClones, MemoryFeed, MemoryHead, MemoryRows, MemoryStores,
};
use komrade_review_server::{ReviewContext, ReviewEvents, ReviewServer, Titled, Upkeep};
use tempfile::TempDir;
use tokio::net::UnixListener;

/// As many bytes as one message to an agent has here.
const LONGEST_MESSAGE: usize = 64 * 1024;
const WIDGETS: &str = "example.com/acme/widgets";
const GADGETS: &str = "example.com/acme/gadgets";
const SESSIONS: &str = "sessions";
const PROJECT: &str = "project:acme/widgets";
const ROW: &str = "worktree:/work/widgets/one";
const BRANCH: &str = "feature/one";
const BASE: &str = "main";
const WORKTREE: &str = "/work/widgets/one";
const SESSION: &str = "a1b2c3d4";
const HEAD: &str = "1111111111111111111111111111111111111111";
const NEXT_HEAD: &str = "2222222222222222222222222222222222222222";
const NUMBER: u64 = 1;
const RUN: &str = "9f86d081884c7d65";

/// Review's parts in memory: the source of rows [`SESSIONS`], and the forge of `example.com`.
struct Memory {
    row_sources: BTreeMap<SourceId, Titled<MemoryRows>>,
    forges: BTreeMap<ForgeHost, Titled<MemoryFeed>>,
    clones: MemoryClones,
    stores: MemoryStores,
}

impl ReviewContext for Memory {
    type Rows = MemoryRows;
    type Forge = MemoryFeed;
    type Merging = MemoryFeed;
    type Clones = MemoryClones;
    type Stores = MemoryStores;

    fn clones(&self) -> &MemoryClones {
        &self.clones
    }

    fn stores(&self) -> &MemoryStores {
        &self.stores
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

impl Memory {
    /// The same source and the same forge as the test holds, under the titles `Sessions` and `Example`.
    fn of(rows: &MemoryRows, feed: &MemoryFeed) -> Self {
        Self {
            row_sources: BTreeMap::from([(
                SourceId::new(SESSIONS),
                Titled::new("Sessions", rows.clone()),
            )]),
            forges: BTreeMap::from([(forge(), Titled::new("Example", feed.clone()))]),
            clones: MemoryClones::default(),
            stores: MemoryStores::new(),
        }
    }

    /// The same, over the stores that the test holds: a review that is started over them again
    /// starts from what the one before it kept.
    fn with_stores(mut self, stores: &MemoryStores) -> Self {
        self.stores = stores.clone();
        self
    }

    /// The same, over the clones that the test holds.
    fn with_clones(mut self, clones: &MemoryClones) -> Self {
        self.clones = clones.clone();
        self
    }
}

/// Who runs whoever asks: the agent of a session, or none.
struct RunBy(Option<Actor>);

impl Proofs for RunBy {
    async fn prove(&self, _: Token) -> Result<Actor, NotProven> {
        Err(NotProven::DoesNotHold {
            reason: "this daemon gives out no tokens".to_owned(),
        })
    }

    async fn who_runs(&self, process: u32) -> Result<Option<Actor>, NotProven> {
        assert_eq!(process, std::process::id());
        Ok(self.0.clone())
    }
}

/// Review on a control server of its own, on a Unix socket in a directory of the test's own.
struct Served {
    review: ReviewServer,
    server: ControlServer,
    events: ReviewEvents,
    client: ReviewClient,
    _dir: TempDir,
}

impl Served {
    async fn start(memory: impl ReviewContext) -> Self {
        Self::proven_by(RunBy(None), memory).await
    }

    async fn proven_by(proofs: RunBy, memory: impl ReviewContext) -> Self {
        let dir = TempDir::new().unwrap();
        let socket = dir.path().join("daemon.sock");
        let (review, events) =
            ReviewServer::start(memory, RUN.parse::<RunId>().unwrap(), LONGEST_MESSAGE);
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.prove_with(proofs);
        plane.mount(review.clone()).unwrap();
        plane.mount_subject(review.inboxes()).unwrap();
        plane.mount_subject(review.clone()).unwrap();
        let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
        let control = ControlClient::new(ControlClientConfiguration::new(socket)).unwrap();
        Self {
            review,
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

/// The moment `minutes` after nine.
fn at(minutes: i64) -> Timestamp {
    chrono::Utc.with_ymd_and_hms(2026, 11, 30, 9, 0, 0).unwrap() + TimeDelta::minutes(minutes)
}

/// The commit that the checkout has [`BRANCH`] at, which is not pushed.
const LOCAL_HEAD: &str = "3333333333333333333333333333333333333333";

/// The worktree of [`BRANCH`], at [`LOCAL_HEAD`].
fn worktree_at_local_head() -> StatedRow {
    StatedRow {
        head: Some(komrade_review::LocalHead {
            commit: CommitId::new(LOCAL_HEAD).unwrap(),
            at: at(2),
            source: FetchSource {
                address: "/work/widgets/.git".into(),
                head_ref: format!("refs/heads/{BRANCH}"),
            },
        }),
        ..worktree()
    }
}

/// The row [`ROW`] of the group [`PROJECT`]: the worktree of the session [`SESSION`],
/// which has [`BRANCH`] of `widgets` checked out and was started from [`BASE`].
fn worktree() -> StatedRow {
    StatedRow {
        group: Some(StatedGroup {
            id: GroupId::new(PROJECT),
            title: Some("acme/widgets".to_owned()),
        }),
        attachments: vec![
            Attachment::Worktree {
                path: WORKTREE.into(),
            },
            Attachment::Session {
                id: SessionId::from(SESSION),
                name: "widgets/one".to_owned(),
            },
            Attachment::Branch {
                change: ChangeId {
                    repository: widgets(),
                    branch: BranchName::new(BRANCH).unwrap(),
                },
                base: Some(BranchName::new(BASE).unwrap()),
            },
        ],
        ..StatedRow::new(RowId::new(ROW), "one")
    }
}

/// What the source of rows states at `minutes`.
fn stated(minutes: i64, rows: Vec<StatedRow>) -> RowsStated {
    RowsStated {
        as_of: at(minutes),
        looked: Looked::Everywhere,
        groups: Vec::new(),
        rows,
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
        stack: None,
    }
}

/// The row [`ROW`] in `inbox`, when it is there.
fn row(inbox: &wire::Inbox) -> Option<&wire::Row> {
    let group = inbox.group(PROJECT)?;
    group.rows.iter().find(|row| row.id == ROW)
}

/// The commit of the pull request that is attached to the row [`ROW`], when the row is there and has one.
fn head_commit(inbox: &wire::Inbox) -> Option<&str> {
    row(inbox)?
        .attachments
        .iter()
        .find_map(|attachment| match attachment {
            wire::Attachment::PullRequest(pull_request) => Some(pull_request.head_commit.as_str()),
            _ => None,
        })
}

/// The source of rows as the inbox lists it, with `status`, having looked everywhere once it said something.
fn sessions(status: wire::SourceStatus) -> wire::Source {
    wire::Source {
        id: SESSIONS.into(),
        title: "Sessions".into(),
        kind: wire::SourceKind::Rows {
            looked: match status {
                wire::SourceStatus::Waiting => wire::Looked::NotEverywhere,
                wire::SourceStatus::Current { .. } | wire::SourceStatus::Old { .. } => {
                    wire::Looked::Everywhere
                }
            },
        },
        status,
    }
}

/// The forge as the inbox lists it, with `status`.
fn the_forge(status: wire::SourceStatus) -> wire::Source {
    wire::Source {
        id: forge().to_string(),
        title: "Example".into(),
        kind: wire::SourceKind::Forge,
        status,
    }
}

#[tokio::test]
async fn a_follower_starts_with_an_empty_inbox_that_names_its_sources() {
    let served = Served::start(Memory::of(
        &MemoryRows::silent(),
        &MemoryFeed::silent(forge()),
    ))
    .await;

    let follower = Follower::follow(&served.client).await;

    assert_eq!(
        follower.inbox,
        wire::Inbox {
            sources: vec![
                sessions(wire::SourceStatus::Waiting),
                the_forge(wire::SourceStatus::Waiting),
            ],
            groups: Vec::new(),
        }
    );
    assert_eq!(follower.revision, Revision::INITIAL);
    served.server.stop().await;
}

#[tokio::test]
async fn the_sources_of_rows_work_while_someone_follows_the_inbox_and_rest_after() {
    async fn until(rows: &MemoryRows, working: bool) {
        let stands = async {
            while rows.is_working() != working {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(20), stands)
            .await
            .expect("the source is told in time");
    }
    let rows = MemoryRows::silent();
    let served = Served::start(Memory::of(&rows, &MemoryFeed::silent(forge()))).await;
    assert!(!rows.is_working());

    let first = Follower::follow(&served.client).await;
    until(&rows, true).await;
    let second = served
        .client
        .follow_inbox(wire::Unread::Local)
        .await
        .unwrap();
    drop(first);
    // The one that is left still looks.
    until(&rows, true).await;
    drop(second);
    until(&rows, false).await;

    served.server.stop().await;
}

#[tokio::test]
async fn review_is_kept_current_with_nobody_following_and_rests_until_somebody_looks_again() {
    async fn until(what: &str, holds: impl Fn() -> bool) {
        let becomes = async {
            while !holds() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(20), becomes)
            .await
            .unwrap_or_else(|_| panic!("{what}"));
    }
    let rows = MemoryRows::silent();
    let feed = MemoryFeed::silent(forge());
    let served = Served::start(Memory::of(&rows, &feed)).await;
    let works = || rows.is_working() && feed.is_working();
    let rests = || !rows.is_working() && !feed.is_working();

    served.review.keep_up(Upkeep::Always);
    until("it works for nobody", works).await;
    assert_eq!(feed.rounds(), 1);
    let follower = Follower::follow(&served.client).await;
    until("whoever comes has the forge asked", || feed.rounds() == 2).await;
    assert_eq!(served.review.looks().borrow().followers, 1);

    served.review.keep_up(Upkeep::UntilLookedAt);
    until("it rests although it is followed", rests).await;
    let another = Follower::follow(&served.client).await;
    until("somebody began to look", works).await;

    served.review.keep_up(Upkeep::UntilLookedAt);
    until("it rests again", rests).await;
    let refreshed = served.client.refresh(wire::Refresh::default()).await;
    refreshed.unwrap().unwrap();
    until("a refresh is a look", works).await;

    let named = |branch: &str| wire::ChangeName {
        repository: widgets(),
        branch: branch.into(),
        unread: wire::Unread::Pushed,
    };
    let looks_at = |branch: &str, followers| {
        SubjectServer::followers_changed(&served.review, &named(branch), followers);
    };
    looks_at(BRANCH, 1);
    served.review.keep_up(Upkeep::UntilLookedAt);
    until("it rests although a change is followed", rests).await;
    let times = served.review.looks().borrow().times;
    looks_at(BRANCH, 1);
    looks_at(BRANCH, 0);
    // Review takes one thing after the other, so once it answers it took what it was told before.
    let answered = SubjectServer::snapshot(&served.review, &named(BRANCH)).await;
    assert!(answered.is_err(), "it knows no such change");
    assert!(rests(), "nobody began to look");
    assert_eq!(served.review.looks().borrow().times, times);
    looks_at("feature/two", 1);
    until("whoever opens a change looks", works).await;
    drop((follower, another));
    until("nobody looks any more", rests).await;

    served.server.stop().await;
}

#[tokio::test]
async fn a_refresh_has_the_sources_of_rows_read_again() {
    let rows = MemoryRows::silent();
    let served = Served::start(Memory::of(&rows, &MemoryFeed::silent(forge()))).await;

    served
        .client
        .refresh(wire::Refresh::default())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(rows.times_read_again(), 1);
    served.server.stop().await;
}

#[tokio::test]
async fn a_source_states_a_row_and_following_makes_the_forge_attach_its_pull_request() {
    let rows = MemoryRows::silent();
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let served = Served::start(Memory::of(&rows, &feed)).await;
    let mut follower = Follower::follow(&served.client).await;

    rows.state(stated(0, vec![worktree()]));
    // The pull request may arrive first, and then it has an item of its own until the worktree is stated.
    follower
        .until(|inbox| head_commit(inbox) == Some(HEAD) && inbox.groups.len() == 1)
        .await;

    assert_eq!(
        follower.inbox.groups,
        vec![wire::Group {
            id: PROJECT.into(),
            title: Some("acme/widgets".into()),
            rows: vec![wire::Row {
                id: ROW.into(),
                title: "one".into(),
                full_title: None,
                folders: Vec::new(),
                state: None,
                answered: 0,
                last_verdict: None,
                adoption: None,
                can_join: Vec::new(),
                badges: Vec::new(),
                attachments: vec![
                    wire::Attachment::Worktree {
                        path: WORKTREE.into(),
                    },
                    wire::Attachment::Session {
                        id: SessionId::from(SESSION),
                        name: Some("widgets/one".into()),
                    },
                    wire::Attachment::Branch {
                        repository: widgets(),
                        branch: BRANCH.into(),
                        base: Some(BASE.into()),
                    },
                    wire::Attachment::PullRequest(wire::PullRequest {
                        number: NUMBER,
                        code: None,
                        title: format!("change {NUMBER}"),
                        author: "someone".into(),
                        draft: false,
                        head_commit: HEAD.into(),
                        checks: Some(wire::Checks::default()),
                        updated_at: at(0),
                        url: format!("https://{WIDGETS}/pull/{NUMBER}"),
                        concern: Some(wire::Concern::OpenedByMe),
                    }),
                ],
                children: Vec::new(),

                changed_at: Some(at(0)),
            }],
        }]
    );
    served.server.stop().await;
}

#[tokio::test]
async fn a_row_with_nothing_attached_reaches_the_follower_as_it_was_stated() {
    let rows = MemoryRows::new(stated(
        0,
        vec![StatedRow::new(RowId::new("note:1"), "read me")],
    ));
    let served = Served::start(Memory::of(&rows, &MemoryFeed::silent(forge()))).await;
    let mut follower = Follower::follow(&served.client).await;

    follower.until(|inbox| !inbox.groups.is_empty()).await;

    assert_eq!(
        follower.inbox.groups,
        vec![wire::Group {
            id: String::new(),
            title: None,
            rows: vec![wire::Row {
                id: "note:1".into(),
                title: "read me".into(),
                full_title: None,
                folders: Vec::new(),
                state: None,
                answered: 0,
                last_verdict: None,
                adoption: None,
                can_join: Vec::new(),
                badges: Vec::new(),
                attachments: Vec::new(),
                children: Vec::new(),

                changed_at: None,
            }],
        }]
    );
    served.server.stop().await;
}

#[tokio::test]
async fn a_pull_request_with_no_checkout_has_an_item_in_a_group_named_after_its_repository() {
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let mut served = Served::start(Memory::of(&MemoryRows::silent(), &feed)).await;
    let mut follower = Follower::follow(&served.client).await;

    follower.until(|inbox| !inbox.groups.is_empty()).await;

    assert_eq!(
        follower.inbox.groups,
        vec![wire::Group {
            id: format!("repository:{WIDGETS}"),
            title: Some("acme/widgets".into()),
            rows: vec![wire::Row {
                id: format!("change:{WIDGETS}:{BRANCH}"),
                title: format!("change {NUMBER}"),
                full_title: None,
                folders: Vec::new(),
                state: None,
                answered: 0,
                last_verdict: None,
                adoption: None,
                can_join: Vec::new(),
                badges: Vec::new(),
                attachments: vec![
                    wire::Attachment::Branch {
                        repository: widgets(),
                        branch: BRANCH.into(),
                        base: Some(BASE.into()),
                    },
                    wire::Attachment::PullRequest(wire::PullRequest {
                        number: NUMBER,
                        code: None,
                        title: format!("change {NUMBER}"),
                        author: "someone".into(),
                        draft: false,
                        head_commit: HEAD.into(),
                        checks: Some(wire::Checks::default()),
                        updated_at: at(0),
                        url: format!("https://{WIDGETS}/pull/{NUMBER}"),
                        concern: Some(wire::Concern::OpenedByMe),
                    }),
                ],
                children: Vec::new(),

                changed_at: Some(at(0)),
            }],
        }]
    );
    let asked = served.events.next().await;
    assert!(
        matches!(
            &asked,
            Some(ReviewEvent::ForgeAsked(ForgeAsked {
                question: ForgeQuestion::PullRequests,
                because: AskedBecause::BeganToWork,
                ..
            }))
        ),
        "the question comes before what it brought: {asked:?}"
    );
    assert_eq!(
        served.events.next().await,
        Some(ReviewEvent::ChangeAppeared {
            change: ChangeId {
                repository: widgets(),
                branch: BranchName::new(BRANCH).unwrap(),
            },
            known: KnownSince::BeforeTheStart,
        }),
        "its forge made the change known, with no checkout"
    );
    served.server.stop().await;
}

#[tokio::test]
async fn whoever_follows_the_inbox_hears_that_the_first_search_goes_on_and_when_it_ended() {
    let rows = MemoryRows::silent();
    let served = Served::start(Memory::of(&rows, &MemoryFeed::silent(forge()))).await;
    let mut follower = Follower::follow(&served.client).await;
    async fn hears(follower: &mut Follower, looked: wire::Looked) {
        let is_said = follower.until(|inbox| {
            inbox.sources[0].kind == wire::SourceKind::Rows { looked }
                && inbox.sources[0].status == wire::SourceStatus::Current { at: at(1) }
        });
        tokio::time::timeout(std::time::Duration::from_secs(10), is_said)
            .await
            .unwrap_or_else(|_| panic!("the source says that it looked {looked:?}"));
    }

    rows.state(RowsStated {
        looked: Looked::NotEverywhere,
        ..stated(1, vec![worktree()])
    });
    hears(&mut follower, wire::Looked::NotEverywhere).await;

    // The same rows, as of the same moment.
    rows.state(stated(1, vec![worktree()]));
    hears(&mut follower, wire::Looked::Everywhere).await;
    served.server.stop().await;
}

#[tokio::test]
async fn the_same_rows_twice_and_an_older_set_publish_nothing() {
    /// The sources and the group change when the row comes, and both again when it goes.
    const CHANGES: u64 = 4;
    let rows = MemoryRows::silent();
    let served = Served::start(Memory::of(&rows, &MemoryFeed::silent(forge()))).await;
    let mut follower = Follower::follow(&served.client).await;

    rows.state(stated(1, vec![worktree()]));
    rows.state(stated(1, vec![worktree()]));
    rows.state(stated(0, Vec::new()));
    rows.state(stated(2, Vec::new()));
    follower
        .until(|inbox| {
            inbox.sources[0] == sessions(wire::SourceStatus::Current { at: at(2) })
                && inbox.groups.is_empty()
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
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let served = Served::start(Memory::of(&rows, &feed)).await;
    let mut follower = Follower::follow(&served.client).await;
    follower
        .until(|inbox| head_commit(inbox) == Some(HEAD))
        .await;

    feed.set([pull_request(NEXT_HEAD)]);
    follower
        .until(|inbox| head_commit(inbox) == Some(NEXT_HEAD))
        .await;

    assert_eq!(
        follower.inbox.group(PROJECT).unwrap().rows.len(),
        1,
        "the push moved the row, and made no second one"
    );
    served.server.stop().await;
}

#[tokio::test]
async fn a_follower_that_comes_later_gets_the_inbox_and_its_revision_in_the_snapshot() {
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let served = Served::start(Memory::of(&rows, &feed)).await;
    let mut first = Follower::follow(&served.client).await;
    first.until(|inbox| head_commit(inbox) == Some(HEAD)).await;

    let later = Follower::follow(&served.client).await;

    assert_eq!(later.inbox, first.inbox);
    assert_eq!(later.revision, first.revision);
    served.server.stop().await;
}

#[tokio::test]
async fn a_forge_that_fails_keeps_its_pull_requests_and_the_inbox_says_why_it_is_old() {
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let served = Served::start(Memory::of(&rows, &feed)).await;
    let mut follower = Follower::follow(&served.client).await;
    follower
        .until(|inbox| head_commit(inbox) == Some(HEAD))
        .await;

    feed.fail(FeedError::NotSignedIn);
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

/// A run of review over `stores` in which the forge delivered the pull request of the row [`ROW`], at [`HEAD`].
/// It is over when this returns, and the forge is returned as the inbox listed it last.
async fn a_run_that_was_told_of_the_pull_request(stores: &MemoryStores) -> wire::Source {
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let served = Served::start(Memory::of(&rows, &feed).with_stores(stores)).await;
    let mut follower = Follower::follow(&served.client).await;
    follower
        .until(|inbox| head_commit(inbox) == Some(HEAD))
        .await;
    served.server.stop().await;
    follower.inbox.sources[1].clone()
}

#[tokio::test]
async fn review_that_starts_again_opens_with_what_its_forge_last_delivered_as_of_that_moment() {
    let stores = MemoryStores::new();
    let forge_in_the_run_before = a_run_that_was_told_of_the_pull_request(&stores).await;
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let a_forge_that_does_not_answer = MemoryFeed::silent(forge());

    let served =
        Served::start(Memory::of(&rows, &a_forge_that_does_not_answer).with_stores(&stores)).await;
    let mut follower = Follower::follow(&served.client).await;
    follower
        .until(|inbox| head_commit(inbox) == Some(HEAD))
        .await;

    assert!(matches!(
        forge_in_the_run_before.status,
        wire::SourceStatus::Current { .. }
    ));
    assert_eq!(follower.inbox.sources[1], forge_in_the_run_before);
    served.server.stop().await;
}

#[tokio::test]
async fn a_start_sets_the_seen_mark_of_a_finished_review_and_removes_the_diffs_that_none_names() {
    use komrade_kernel::RequestId;
    use komrade_review::{
        ChangeMarksStore, DiffStore, KeptDiff, ReviewLog, ReviewStore, ReviewStores, ReviewedDiff,
        Verdict,
    };

    let change = ChangeId {
        repository: widgets(),
        branch: BranchName::new(BRANCH).unwrap(),
    };
    let named = KeptDiff::new(vec!["+named\n".to_owned()]);
    let other = KeptDiff::new(vec!["+other\n".to_owned()]);
    let on = CommitRange {
        base: CommitId::new(NEXT_HEAD).unwrap(),
        head: CommitId::new(HEAD).unwrap(),
    };
    let mut log = ReviewLog::new(change.clone());
    let diff = ReviewedDiff::Kept(named.state().clone());
    let request = RequestId::new("r-00000001").unwrap();
    log.finish(request, Verdict::Approve, None, (on.clone(), diff), at(1))
        .unwrap();
    let stores = MemoryStores::new();
    stores.review_logs().save(&log).await.unwrap();
    stores.kept_diffs().save(&named).await.unwrap();
    stores.kept_diffs().save(&other).await.unwrap();

    // Nobody looks at the change.
    let (rows, feed) = (MemoryRows::silent(), MemoryFeed::silent(forge()));
    let served = Served::start(Memory::of(&rows, &feed).with_stores(&stores)).await;
    let done = async {
        loop {
            let marks = stores.change_marks().load().await.unwrap().marks;
            let kept = stores.kept_diffs().list().await.unwrap();
            if !marks.is_empty() && kept.len() == 1 {
                return kept;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    };
    let kept = tokio::time::timeout(std::time::Duration::from_secs(20), done).await;
    assert_eq!(kept.expect("both are done"), [named.state().clone()]);
    let marks = stores.change_marks().load().await.unwrap().marks;
    let seen: Vec<_> = marks.iter().map(|it| it.seen()).collect();
    assert_eq!(seen, [Some(&on)]);
    served.server.stop().await;
}

#[tokio::test]
async fn a_merge_that_the_forge_tells_is_an_event_and_is_known_to_the_next_run() {
    let stores = MemoryStores::new();
    let change = ChangeId {
        repository: widgets(),
        branch: BranchName::new(BRANCH).unwrap(),
    };
    let merged = MergedPullRequest {
        number: PullRequestNumber::new(NUMBER).unwrap(),
        head: CommitId::new(HEAD).unwrap(),
        at: at(1),
        details: Some(komrade_review::MergedDetails {
            title: "add login".into(),
            base: BranchName::new("main").unwrap(),
            url: "https://github.com/acme/widgets/pull/5".into(),
        }),
    };
    let feed = MemoryFeed::new(forge(), []);
    feed.merge(change.clone(), merged.clone());
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let mut served = Served::start(Memory::of(&rows, &feed).with_stores(&stores)).await;
    let _follower = Follower::follow(&served.client).await;

    let told = loop {
        let event = served.events.next().await.expect("review runs");
        if matches!(event, ReviewEvent::PullRequestMerged { .. }) {
            break event;
        }
    };
    let known = [MergedBranch {
        change: change.clone(),
        pull_requests: vec![merged.clone()],
        unmerged: None,
    }];
    assert_eq!(
        told,
        ReviewEvent::PullRequestMerged {
            change,
            pull_request: merged.number,
            head: merged.head.clone(),
            at: merged.at,
            known: KnownSince::BeforeTheStart,
        }
    );
    assert_eq!(served.review.merges().await.as_deref(), Some(&known[..]));
    let of_it = served.review.pull_request(known[0].change.clone()).await;
    assert_eq!(of_it, Some(merged.number));
    served.server.stop().await;

    let silent = MemoryFeed::silent(forge());
    let next_run = Served::start(Memory::of(&rows, &silent).with_stores(&stores)).await;
    assert_eq!(next_run.review.merges().await.as_deref(), Some(&known[..]));
    let at_commit = async |commit: &str| {
        let commit = CommitId::new(commit).unwrap();
        next_run
            .review
            .merged_at(known[0].change.clone(), commit)
            .await
    };
    assert_eq!(at_commit(HEAD).await, Some(MergedAt::Merged(merged)));
    let not_known = at_commit(NEXT_HEAD).await;
    assert!(
        matches!(not_known, Some(MergedAt::NotAnswered { .. })),
        "{not_known:?}"
    );
    next_run.server.stop().await;
}

/// The change of [`BRANCH`].
fn the_change() -> ChangeId {
    ChangeId {
        repository: widgets(),
        branch: BranchName::new(BRANCH).unwrap(),
    }
}

/// Pull request [`NUMBER`], merged with its head at [`HEAD`].
fn the_merge() -> MergedPullRequest {
    MergedPullRequest {
        number: PullRequestNumber::new(NUMBER).unwrap(),
        head: CommitId::new(HEAD).unwrap(),
        at: at(1),
        details: Some(komrade_review::MergedDetails {
            title: "add login".into(),
            base: BranchName::new("main").unwrap(),
            url: "https://github.com/acme/widgets/pull/5".into(),
        }),
    }
}

/// Review alone, which nobody follows, over a forge and stores that the test holds.
fn unfollowed(feed: &MemoryFeed, stores: &MemoryStores) -> ReviewServer {
    let memory = Memory::of(&MemoryRows::silent(), feed).with_stores(stores);
    ReviewServer::start(memory, RUN.parse().unwrap(), LONGEST_MESSAGE).0
}

#[tokio::test]
async fn a_client_reads_the_text_of_a_number_as_its_forge_has_it_and_hears_why_there_is_none() {
    let feed = MemoryFeed::new(forge(), []);
    let number = ItemNumber::new(12).unwrap();
    let text = "They stop.\r\n";
    feed.hold_text(widgets(), number, komrade_review::ItemText::new(text));
    let served = Served::start(Memory::of(&MemoryRows::silent(), &feed)).await;
    let read = async |number| {
        let repository = widgets();
        let asked = wire::ReadItemText { repository, number };
        served.client.read_item_text(asked).await.unwrap()
    };

    assert_eq!(read(number).await, Ok(wire::ItemText::new(text)));
    let other = ItemNumber::new(13).unwrap();
    let nothing = wire::ReadItemTextError::NoItem {
        repository: widgets(),
        number: other,
    };
    assert_eq!(read(other).await, Err(nothing));

    served.server.stop().await;
}

/// Review over a forge whose open pull request is known to it, and whose merges it looks for, for whoever `runs`.
async fn served_with_an_open_pull_request(feed: &MemoryFeed, runs: RunBy) -> Served {
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let mut served = Served::proven_by(runs, Memory::of(&rows, feed)).await;
    served.review.carry_out(Actor::Me, refresh_all()).await;
    while !matches!(
        served.events.next().await.expect("review runs"),
        ReviewEvent::ForgeStatusChanged { .. }
    ) {}
    while feed.looked_for().is_empty() {
        tokio::task::yield_now().await;
    }
    served
}

fn refresh_all() -> komrade_review_api::ReviewOperation {
    komrade_review_api::ReviewOperation::Refresh(wire::Refresh::default())
}

fn merge_at(head: &str) -> wire::Merge {
    wire::Merge {
        repository: widgets(),
        branch: BRANCH.to_owned(),
        head: head.to_owned(),
        base: BASE.to_owned(),
        method: wire::MergeMethod::Squash,
        checks: wire::ChecksAtMerge::Passed,
        reviews: wire::ReviewsAtMerge::NoneAgainst,
    }
}

fn can_merge() -> wire::CanMerge {
    wire::CanMerge {
        repository: widgets(),
        branch: BRANCH.to_owned(),
    }
}

#[tokio::test]
async fn i_merge_what_i_saw_and_that_it_is_merged_comes_with_what_the_forge_says_next() {
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let mut served = served_with_an_open_pull_request(&feed, RunBy(None)).await;

    let can = served.client.can_merge(can_merge()).await.unwrap();
    let mergeable = wire::Mergeable {
        head: HEAD.to_owned(),
        base: BASE.to_owned(),
        method: wire::MergeMethod::Squash,
        stands: wire::MergeStands::Ready {
            checks: wire::ChecksAtMerge::Passed,
            reviews: wire::ReviewsAtMerge::NoneAgainst,
        },
    };
    assert_eq!(can, Ok(mergeable));
    let another = served.client.merge(merge_at(NEXT_HEAD)).await.unwrap();
    let error = wire::MergeError::AnotherHead {
        head: NEXT_HEAD.to_owned(),
        now: Some(HEAD.to_owned()),
    };
    assert_eq!(another, Err(error));
    assert_eq!(feed.merges(), []);

    let merged = served.client.merge(merge_at(HEAD)).await.unwrap();
    assert_eq!(merged, Ok(()));
    let head = CommitId::new(HEAD).unwrap();
    assert_eq!(feed.merges(), [(pull_request(HEAD).id(), head)]);
    while !matches!(
        served.events.next().await.expect("review runs"),
        ReviewEvent::PullRequestMerged { .. }
    ) {}
    served.server.stop().await;
}

#[tokio::test]
async fn what_stops_a_merge_is_told_and_nothing_is_sent() {
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let served = served_with_an_open_pull_request(&feed, RunBy(None)).await;
    let by = komrade_review::StopsMerge::Conflicts;
    feed.hold_stands(komrade_review::MergeStands::Stopped { by });

    let stopped = served.client.merge(merge_at(HEAD)).await.unwrap();

    let by = wire::StopsMerge::Conflicts;
    assert_eq!(stopped, Err(wire::MergeError::Stopped { by }));
    assert_eq!(feed.merges(), []);
    let no_commit = served.client.merge(merge_at("main")).await.unwrap();
    let error = wire::MergeError::AnotherHead {
        head: "main".to_owned(),
        now: None,
    };
    assert_eq!(no_commit, Err(error));
    let unknown = wire::Merge {
        method: wire::MergeMethod::Unknown,
        ..merge_at(HEAD)
    };
    let refused = served.client.merge(unknown).await.unwrap();
    assert_eq!(refused, Err(wire::MergeError::UnknownMethod));
    served.server.stop().await;
}

#[tokio::test]
async fn a_merge_that_the_forge_does_not_answer_is_not_known_and_sent_once() {
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let served = served_with_an_open_pull_request(&feed, RunBy(None)).await;
    let reason = "the connection ended".to_owned();
    feed.refuse_merge(komrade_review::NotMerged::NotKnown {
        reason: reason.clone(),
    });

    let merged = served.client.merge(merge_at(HEAD)).await.unwrap();

    assert_eq!(merged, Err(wire::MergeError::NotKnown { reason }));
    assert_eq!(feed.merges().len(), 1);
    served.server.stop().await;
}

/// Waits until `feed` was sent a merge, and review was told by it that the pull request is merged.
async fn is_merged(feed: &MemoryFeed, served: &mut Served) {
    while !matches!(
        served.events.next().await.expect("review runs"),
        ReviewEvent::PullRequestMerged { .. }
    ) {}
    assert_eq!(feed.merges().len(), 1);
}

#[tokio::test]
async fn a_merge_whose_adapter_panics_is_not_known_and_another_one_may_be_sent() {
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let mut served = served_with_an_open_pull_request(&feed, RunBy(None)).await;
    feed.break_merge();

    let broken = served.client.merge(merge_at(HEAD)).await.unwrap();
    let reason = "komrade failed as it merged".to_owned();
    assert_eq!(broken, Err(wire::MergeError::NotKnown { reason }));

    let second = served.client.merge(merge_at(HEAD)).await.unwrap();
    assert_eq!(second, Ok(()));
    is_merged(&feed, &mut served).await;
    served.server.stop().await;
}

#[tokio::test(start_paused = true)]
async fn a_merge_that_takes_longer_than_the_limit_is_not_known_and_goes_on_to_its_end() {
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let mut served = served_with_an_open_pull_request(&feed, RunBy(None)).await;
    feed.hold_answers();
    let merge = || komrade_review_api::ReviewOperation::Merge(merge_at(HEAD));
    let answer = |error| format!("{:?}", Reply::of::<wire::Merge>(Err(error)));

    let late = served.review.carry_out(Actor::Me, merge()).await;
    let limit = ReviewServer::MERGE_LIMIT.as_secs();
    let reason =
        format!("its forge did not answer within {limit} seconds, and the merge may still be sent");
    let not_known = answer(wire::MergeError::NotKnown { reason });
    assert_eq!(format!("{late:?}"), not_known);
    let second = served.review.carry_out(Actor::Me, merge()).await;
    let on_its_way = answer(wire::MergeError::OnItsWay);
    assert_eq!(format!("{second:?}"), on_its_way);

    feed.answer();
    is_merged(&feed, &mut served).await;
    served.server.stop().await;
}

#[tokio::test]
async fn a_merge_ends_when_whoever_asked_for_it_is_gone() {
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let mut served = served_with_an_open_pull_request(&feed, RunBy(None)).await;
    feed.hold_answers();
    let merge = komrade_review_api::ReviewOperation::Merge(merge_at(HEAD));

    let asked = served.review.carry_out(Actor::Me, merge);
    let gone = tokio::time::timeout(std::time::Duration::from_millis(50), asked).await;
    assert!(gone.is_err(), "the forge has not answered");

    feed.answer();
    is_merged(&feed, &mut served).await;
    served.server.stop().await;
}

#[tokio::test]
async fn no_session_merges_or_asks_whether_it_can_with_its_token_or_without() {
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let session = || Actor::Session {
        id: SessionId::from(SESSION),
        address: Some("claude@widgets/one".parse().unwrap()),
    };
    let served = served_with_an_open_pull_request(&feed, RunBy(Some(session()))).await;

    let without_its_token = served.client.merge(merge_at(HEAD)).await.unwrap();
    assert_eq!(without_its_token, Err(wire::MergeError::NotYours));
    let asks = served.client.can_merge(can_merge()).await.unwrap();
    assert_eq!(asks, Err(wire::CanMergeError::NotYours));
    let merge = komrade_review_api::ReviewOperation::Merge(merge_at(HEAD));
    let reply = served.review.carry_out(session(), merge).await;
    let not_yours = Reply::of::<wire::Merge>(Err(wire::MergeError::NotYours));
    assert_eq!(format!("{reply:?}"), format!("{not_yours:?}"));
    assert_eq!(feed.merges(), []);
    served.server.stop().await;
}

/// What `review` says of the change at [`HEAD`].
async fn merged_at_head(review: &ReviewServer) -> MergedAt {
    let head = CommitId::new(HEAD).unwrap();
    let answer = review.merged_at(the_change(), head).await;
    answer.expect("review runs")
}

#[tokio::test(start_paused = true)]
async fn a_forge_that_rests_is_asked_once_whether_a_commit_was_merged_and_the_next_run_needs_no_forge()
 {
    let stores = MemoryStores::new();
    let feed = MemoryFeed::new(forge(), []);
    let review = unfollowed(&feed, &stores);

    assert_eq!(merged_at_head(&review).await, MergedAt::NotMerged);
    feed.merge(the_change(), the_merge());
    let merged = MergedAt::Merged(the_merge());
    assert_eq!(merged_at_head(&review).await, merged);
    assert_eq!(merged_at_head(&review).await, merged);
    assert_eq!(feed.asked_after(), [the_change(), the_change()]);

    let down = MemoryFeed::silent(forge());
    let next_run = unfollowed(&down, &stores);
    assert_eq!(merged_at_head(&next_run).await, merged);
    assert_eq!(down.asked_after(), []);
}

/// What `review` says that has the number 12 in the widgets.
async fn looked_up(review: &ReviewServer, ask: AskForge) -> LookedUp {
    let number = ItemNumber::new(12).unwrap();
    let answer = review.look_up(number, [widgets()].into(), ask).await;
    let mut answer = answer.expect("review runs");
    answer.remove(&widgets()).expect("the widgets")
}

#[tokio::test(start_paused = true)]
async fn a_number_is_looked_up_on_a_forge_that_rests_and_on_one_that_is_off_only_when_told_to() {
    let feed = MemoryFeed::new(forge(), []);
    let item = ForgeItem {
        repository: widgets(),
        number: ItemNumber::new(12).unwrap(),
        title: "the tail stops".into(),
        author: "ada".into(),
        kind: ItemKind::Issue {
            state: IssueState::Open,
        },
    };
    let review = unfollowed(&feed, &MemoryStores::new());

    let if_on = AskForge::IfOn;
    assert_eq!(looked_up(&review, if_on).await, LookedUp::Nothing);
    feed.hold_item(item.clone());
    let found = LookedUp::Item(item);
    assert_eq!(looked_up(&review, if_on).await, found);
    assert_eq!(feed.looked_up().len(), 2, "nothing of it is kept");

    review.switch_forge(forge(), ForgeSwitch::Off);
    let error = FeedError::SwitchedOff;
    let not_answered = LookedUp::NotAnswered { error };
    assert_eq!(looked_up(&review, if_on).await, not_answered);
    assert_eq!(feed.looked_up().len(), 2);

    assert_eq!(looked_up(&review, AskForge::Once).await, found);
    assert_eq!(looked_up(&review, if_on).await, not_answered, "it is off");
    assert_eq!(feed.looked_up().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn titles_are_looked_for_on_a_forge_that_rests_and_only_when_told_to() {
    let feed = MemoryFeed::new(forge(), []);
    let item = ForgeItem {
        repository: widgets(),
        number: ItemNumber::new(12).unwrap(),
        title: "The tail stops".into(),
        author: "ada".into(),
        kind: ItemKind::Issue {
            state: IssueState::Open,
        },
    };
    feed.hold_item(item.clone());
    let review = unfollowed(&feed, &MemoryStores::new());
    let words = TitleWords::of("stops tail").unwrap();
    let titles = |ask| review.titles(words.clone(), [widgets()].into(), ask);

    let known = titles(AskForge::Known).await.expect("review runs");
    assert_eq!((known.items, known.extent), (vec![], None));
    assert_eq!(feed.searched(), []);

    let found = titles(AskForge::IfOn).await.expect("review runs");
    assert_eq!(found.items, [(item, None)]);
    assert_eq!(found.extent, Some(Extent::Everything));
    assert_eq!(feed.searched().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_head_that_cannot_be_fetched_ahead_is_asked_for_ever_less_often_and_not_at_each_delivery()
{
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let clones = MemoryClones::default();
    let memory = Memory::of(&MemoryRows::silent(), &feed).with_clones(&clones);
    let review = ReviewServer::start(memory, RUN.parse().unwrap(), LONGEST_MESSAGE).0;
    FeatureServer::followers_changed(&review, 1);
    let mut asked = tokio::time::Instant::now();

    let mut waited = Vec::new();
    for fetches in 1..=5 {
        while clones.fetches().len() < fetches {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            feed.set([pull_request(HEAD)]);
        }
        waited.push(asked.elapsed().as_secs());
        asked = tokio::time::Instant::now();
    }

    let minutes: Vec<u64> = waited.iter().map(|seconds| (seconds + 5) / 60).collect();
    assert_eq!(minutes, [0, 1, 2, 4, 8], "{waited:?}");
}

#[tokio::test(start_paused = true)]
async fn whoever_looks_a_number_up_waits_no_longer_than_the_limit() {
    let feed = MemoryFeed::new(forge(), []);
    feed.hold_answers();
    let review = unfollowed(&feed, &MemoryStores::new());

    let asked = tokio::time::Instant::now();
    let answer = looked_up(&review, AskForge::IfOn).await;

    let limit = ReviewServer::MERGED_AT_LIMIT;
    assert!(asked.elapsed() < limit * 2, "{:?}", asked.elapsed());
    assert!(
        matches!(
            answer,
            LookedUp::NotAnswered {
                error: FeedError::Unreachable { .. }
            }
        ),
        "{answer:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_forge_is_waited_for_no_longer_than_the_limit_and_its_late_answer_is_kept() {
    let feed = MemoryFeed::new(forge(), []);
    feed.merge(the_change(), the_merge());
    feed.hold_answers();
    let review = unfollowed(&feed, &MemoryStores::new());

    let asked = tokio::time::Instant::now();
    let in_time = merged_at_head(&review).await;
    let waited = asked.elapsed();

    assert!(
        matches!(
            in_time,
            MergedAt::NotAnswered {
                error: FeedError::Unreachable { .. }
            }
        ),
        "{in_time:?}"
    );
    let limit = ReviewServer::MERGED_AT_LIMIT;
    assert!(waited >= limit && waited < limit * 2, "{waited:?}");

    feed.answer();
    while review.merges().await.expect("review runs").is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    assert_eq!(merged_at_head(&review).await, MergedAt::Merged(the_merge()));
    assert_eq!(feed.asked_after().len(), 1);
}

#[tokio::test]
async fn a_check_asks_the_forge_again_and_an_open_pull_request_of_a_merged_branch_wins() {
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let feed = MemoryFeed::new(forge(), []);
    feed.merge(the_change(), the_merge());
    let served = Served::start(Memory::of(&rows, &feed)).await;
    let check = async |branch: &str| {
        let asked = wire::CheckPullRequests {
            branches: vec![wire::BranchToCheck {
                repository: widgets(),
                branch: branch.to_owned(),
            }],
        };
        let answer = served.client.check_pull_requests(asked).await.unwrap();
        answer.map(|checked| checked[0].pull_request.clone())
    };

    let merged = wire::CheckedPullRequest::Merged { number: NUMBER };
    assert_eq!(check(BRANCH).await, Ok(merged));

    let opened_since = NUMBER + 1;
    feed.hold_unmerged(
        the_change(),
        komrade_review::Unmerged {
            number: PullRequestNumber::new(opened_since).unwrap(),
            state: komrade_review::UnmergedState::Open,
            title: "add more".into(),
            base: BranchName::new("main").unwrap(),
            url: "https://github.com/acme/widgets/pull/6".into(),
        },
    );
    let open = wire::CheckedPullRequest::Open {
        number: opened_since,
    };
    assert_eq!(check(BRANCH).await, Ok(open));
    let no_branch = "one two";
    let refused = wire::CheckPullRequestsError::InvalidBranch {
        branch: no_branch.to_owned(),
    };
    assert_eq!(check(no_branch).await, Err(refused));
    served.server.stop().await;
}

#[tokio::test]
async fn with_its_forge_down_review_that_starts_again_shows_what_the_forge_last_said() {
    let stores = MemoryStores::new();
    a_run_that_was_told_of_the_pull_request(&stores).await;
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let a_forge_that_is_down = MemoryFeed::silent(forge());
    let refused = "connection refused";
    a_forge_that_is_down.fail(FeedError::Unreachable {
        reason: refused.to_owned(),
    });

    let served = Served::start(Memory::of(&rows, &a_forge_that_is_down).with_stores(&stores)).await;
    let mut follower = Follower::follow(&served.client).await;
    follower
        .until(|inbox| {
            head_commit(inbox) == Some(HEAD)
                && matches!(
                    &inbox.sources[1].status,
                    wire::SourceStatus::Old {
                        error: wire::ForgeError::Unreachable { reason },
                        ..
                    } if reason == refused
                )
        })
        .await;

    served.server.stop().await;
}

#[tokio::test]
async fn review_whose_stores_cannot_be_used_shows_what_its_forge_says_in_this_run() {
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let stores = MemoryStores::unavailable();

    let served = Served::start(Memory::of(&rows, &feed).with_stores(&stores)).await;
    let mut follower = Follower::follow(&served.client).await;
    follower
        .until(|inbox| head_commit(inbox) == Some(HEAD))
        .await;

    feed.set([pull_request(NEXT_HEAD)]);
    follower
        .until(|inbox| head_commit(inbox) == Some(NEXT_HEAD))
        .await;
    served.server.stop().await;
}

#[tokio::test]
async fn review_tells_that_a_change_appeared() {
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let mut served = Served::start(Memory::of(&rows, &MemoryFeed::silent(forge()))).await;

    assert_eq!(
        served.events.next().await,
        Some(ReviewEvent::ChangeAppeared {
            change: ChangeId {
                repository: widgets(),
                branch: BranchName::new(BRANCH).unwrap(),
            },
            known: KnownSince::BeforeTheStart,
        })
    );
    served.server.stop().await;
}

#[tokio::test]
async fn refresh_answers_for_a_repository_that_review_knows_a_change_of_and_refuses_another() {
    let rows = MemoryRows::new(stated(0, vec![worktree()]));
    let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
    let served = Served::start(Memory::of(&rows, &feed)).await;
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

/// The streams of changes: what a client that looks at one change is told.
mod changes {
    use komrade_control_client::SubjectStreamError;
    use komrade_review::ReviewStores;
    use komrade_review_client::ChangeStream;

    use super::*;

    /// How long a test waits for something that happens at once, before it counts as one that hangs.
    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(20);

    /// The change of [`BRANCH`] of `widgets`, as a client names it.
    fn change() -> wire::ChangeName {
        wire::ChangeName {
            repository: widgets(),
            branch: BRANCH.into(),
            unread: wire::Unread::Pushed,
        }
    }

    /// A follower of one change, with its content and the revision that its stream brought so far.
    struct ChangeFollower {
        stream: ChangeStream,
        content: wire::ChangeContent,
        revision: Revision,
        /// Whether the change said that it left, and nothing came after that.
        left: bool,
    }

    impl ChangeFollower {
        /// Follows `change`, and takes the snapshot.
        async fn follow(client: &ReviewClient, change: &wire::ChangeName) -> Self {
            let mut stream = client.follow_change(change).await.unwrap();
            let StreamMessage::Snapshot(snapshot) = stream.next().await.unwrap() else {
                panic!("the stream starts with a snapshot");
            };
            assert_eq!(snapshot.run, RUN.parse::<RunId>().unwrap());
            Self {
                stream,
                content: snapshot.state,
                revision: snapshot.revision,
                left: false,
            }
        }

        /// Applies what the stream brings until the follower is `done`, each change at a later revision.
        async fn until(&mut self, done: impl Fn(&Self) -> bool) {
            while !done(self) {
                match self.stream.next().await.unwrap() {
                    StreamMessage::Change(change) => {
                        assert!(change.revision > self.revision);
                        self.revision = change.revision;
                        self.left = change.change == wire::ContentChange::Left;
                        self.content.apply(change.change);
                    }
                    message => panic!("only changes follow the snapshot: {message:?}"),
                }
            }
        }

        /// The commit of the pull request of the change, when it has one.
        fn head_commit(&self) -> Option<&str> {
            let pull_request = self.content.summary.pull_request.as_ref()?;
            Some(pull_request.head_commit.as_str())
        }
    }

    /// Review over the worktree of [`BRANCH`] and its pull request at [`HEAD`], with a follower of the inbox
    /// that has seen both, so the forge works and review knows the pull request.
    async fn served_with_a_pull_request(
        rows: &MemoryRows,
        feed: &MemoryFeed,
    ) -> (Served, Follower) {
        let served = Served::start(Memory::of(rows, feed)).await;
        let mut follower = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        follower
            .until(|inbox| head_commit(inbox) == Some(HEAD))
            .await;
        (served, follower)
    }

    #[tokio::test]
    async fn a_follower_of_a_change_gets_what_it_is_and_then_what_becomes_of_it() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let (served, _inbox) = served_with_a_pull_request(&rows, &feed).await;

        let mut follower = ChangeFollower::follow(&served.client, &change()).await;

        let summary = follower.content.summary.clone();
        assert_eq!(summary.base.as_deref(), Some(BASE));
        assert_eq!(follower.head_commit(), Some(HEAD));
        assert_eq!(summary.stack, None);
        let forge = summary.forge.expect("its host has a forge");
        assert_eq!(
            (forge.id.as_str(), forge.title.as_str()),
            ("example.com", "Example")
        );
        assert!(matches!(forge.status, wire::SourceStatus::Current { .. }));

        feed.set([pull_request(NEXT_HEAD)]);
        follower
            .until(|follower| follower.head_commit() == Some(NEXT_HEAD))
            .await;
        served.server.stop().await;
    }

    /// Pull request [`NUMBER`] of `widgets` in full, with `text` as its description.
    fn in_full(text: &str) -> ForgeContent {
        ForgeContent {
            head_commit: CommitId::new(HEAD).unwrap(),
            opened: Opened {
                by: Some("ada".into()),
                at: komrade_review::Timestamp::UNIX_EPOCH,
            },
            description: LongText::whole(text),
            checks: ForgeChecks::NotSaid,
            timeline: Timeline::default(),
        }
    }

    #[tokio::test]
    async fn what_the_forge_says_of_a_followed_pull_request_in_full_arrives_and_again_on_a_refresh()
    {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let id = pull_request(HEAD).id();
        feed.hold_content(id.clone(), in_full("It stops."));
        let (served, _inbox) = served_with_a_pull_request(&rows, &feed).await;
        assert_eq!(feed.contents_read(), [], "nobody looks at it");
        let says = |follower: &ChangeFollower, said: &str| {
            let content = &follower.content.content;
            let last = content.last.as_ref();
            content.state == wire::ContentState::Read
                && last.is_some_and(|it| it.description.text == wire::ItemText::new(said))
        };

        let mut follower = ChangeFollower::follow(&served.client, &change()).await;
        follower.until(|it| says(it, "It stops.")).await;
        assert_eq!(feed.contents_read(), std::slice::from_ref(&id));

        feed.hold_content(id.clone(), in_full("It goes on."));
        let refreshed = served.client.refresh(wire::Refresh::default()).await;
        refreshed.unwrap().unwrap();
        follower.until(|it| says(it, "It goes on.")).await;
        assert_eq!(feed.contents_read(), [id.clone(), id]);
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_run_that_starts_again_shows_what_was_read_before_while_its_forge_says_nothing() {
        let stores = MemoryStores::new();
        let id = pull_request(HEAD).id();
        let says = |follower: &ChangeFollower, state: &wire::ContentState| {
            let content = &follower.content.content;
            let last = content.last.as_ref();
            content.state == *state
                && last.is_some_and(|it| it.description.text == wire::ItemText::new("It stops."))
        };
        for run in ["the first", "the next"] {
            let rows = MemoryRows::new(stated(0, vec![worktree()]));
            let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
            let state = match run {
                "the first" => {
                    feed.hold_content(id.clone(), in_full("It stops."));
                    wire::ContentState::Read
                }
                _ => wire::ContentState::NotRead {
                    why: wire::WhyNotRead::NoPullRequest,
                },
            };
            let served = Served::start(Memory::of(&rows, &feed).with_stores(&stores)).await;
            let mut inbox = Follower::follow(&served.client).await;
            inbox.until(|inbox| head_commit(inbox) == Some(HEAD)).await;

            let mut follower = ChangeFollower::follow(&served.client, &change()).await;
            follower.until(|it| says(it, &state)).await;
            served.server.stop().await;
        }
    }

    #[tokio::test]
    async fn a_change_with_no_pull_request_is_followed_too() {
        let rows = MemoryRows::new(stated(0, vec![worktree()]));
        let served = Served::start(Memory::of(&rows, &MemoryFeed::silent(forge()))).await;
        let mut inbox = Follower::follow(&served.client).await;
        inbox.until(|inbox| row(inbox).is_some()).await;

        let follower = ChangeFollower::follow(&served.client, &change()).await;

        assert_eq!(
            follower.content,
            wire::ChangeContent {
                summary: wire::ChangeSummary {
                    base: Some(BASE.into()),
                    pull_request: None,
                    stack: None,
                    stack_changes: Vec::new(),
                    forge: Some(the_forge(wire::SourceStatus::Waiting)),
                },
                content: wire::PullRequestContent::default(),
                heads: wire::Heads::default(),
                state: None,
                files: wire::ChangeFiles::NoPullRequest,
                last_verdict: None,
                threads: wire::Threads::Loading,
            }
        );
        assert_eq!(follower.revision, Revision::INITIAL);
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_change_that_review_does_not_know_ends_its_stream_and_says_so() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let (served, _inbox) = served_with_a_pull_request(&rows, &feed).await;
        let nobody_has_it = wire::ChangeName {
            repository: widgets(),
            branch: "feature/none".into(),
            unread: wire::Unread::Pushed,
        };
        let no_branch_at_all = wire::ChangeName {
            repository: widgets(),
            branch: "two words".into(),
            unread: wire::Unread::Pushed,
        };

        for unknown in [nobody_has_it, no_branch_at_all] {
            let mut stream = served.client.follow_change(&unknown).await.unwrap();
            let error = stream.next().await.expect_err("the stream ended");
            assert_eq!(*error, SubjectStreamError::NotKnown, "{unknown:?}");
        }
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_pull_request_with_no_checkout_is_a_change_that_can_be_followed() {
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let served = Served::start(Memory::of(&MemoryRows::silent(), &feed)).await;
        let mut inbox = Follower::follow(&served.client).await;
        inbox.until(|inbox| !inbox.groups.is_empty()).await;

        let follower = ChangeFollower::follow(&served.client, &change()).await;

        assert_eq!(follower.head_commit(), Some(HEAD));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn following_a_change_that_review_does_not_know_asks_no_forge() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let served = Served::start(Memory::of(&rows, &feed)).await;
        let mut inbox = Follower::follow(&served.client).await;
        let delivered_at = |inbox: &wire::Inbox| match &inbox.sources[1].status {
            wire::SourceStatus::Current { at } => Some(*at),
            _ => None,
        };
        inbox.until(|inbox| delivered_at(inbox).is_some()).await;
        let first_delivery = delivered_at(&inbox.inbox);
        let nobody_has_it = wire::ChangeName {
            repository: widgets(),
            branch: "feature/none".into(),
            unread: wire::Unread::Pushed,
        };

        // No checkout has the branch, and the forge has no pull request of it: there is no such change.
        let mut stream = served.client.follow_change(&nobody_has_it).await.unwrap();
        let error = stream.next().await.expect_err("the stream ended");
        assert_eq!(*error, SubjectStreamError::NotKnown);

        // Review takes what happens in turn, so once the row is in the inbox, the follower that came and went
        // was taken in too. The forge was told to look at nothing, and delivered nothing more.
        rows.state(stated(0, vec![worktree()]));
        inbox.until(|inbox| head_commit(inbox) == Some(HEAD)).await;
        assert_eq!(feed.looked_at(), []);
        assert_eq!(delivered_at(&inbox.inbox), first_delivery);
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_change_whose_checkout_goes_stays_while_its_forge_has_its_pull_request() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let (served, mut inbox) = served_with_a_pull_request(&rows, &feed).await;
        let mut follower = ChangeFollower::follow(&served.client, &change()).await;

        rows.state(stated(1, Vec::new()));
        inbox.until(|inbox| row(inbox).is_none()).await;
        // What the forge says of it next reaches the follower: the change never left.
        feed.set([pull_request(NEXT_HEAD)]);
        follower
            .until(|follower| follower.head_commit() == Some(NEXT_HEAD))
            .await;

        assert!(!follower.left);
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_change_with_no_checkout_and_no_pull_request_left_and_one_that_comes_back_is_whole_again()
     {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let (served, _inbox) = served_with_a_pull_request(&rows, &feed).await;
        let mut follower = ChangeFollower::follow(&served.client, &change()).await;

        rows.state(stated(1, Vec::new()));
        feed.set([]);
        follower.until(|follower| follower.left).await;
        assert_eq!(follower.content, wire::ChangeContent::default());

        feed.set([pull_request(HEAD)]);
        follower
            .until(|follower| follower.head_commit() == Some(HEAD))
            .await;
        assert!(!follower.left);
        served.server.stop().await;
    }

    /// The commit that every head is compared with.
    const MERGE_BASE: &str = "0000000000000000000000000000000000000000";

    /// What the head `head` changes: one file, whose only line says which head it is.
    fn patch(head: &str) -> String {
        format!(
            "diff --git a/HEAD.txt b/HEAD.txt\nnew file mode 100644\n--- /dev/null\n+++ b/HEAD.txt\n@@ -0,0 +1 @@\n+{head}\n"
        )
    }

    /// The head `head` of `widgets` as the clones hold it: one commit, and its [`patch`].
    fn held(head: &str) -> MemoryHead {
        MemoryHead {
            repository: widgets(),
            range: CommitRange {
                base: CommitId::new(MERGE_BASE).unwrap(),
                head: CommitId::new(head).unwrap(),
            },
            diff: ChangeDiff {
                commits: vec![Commit {
                    id: CommitId::new(head).unwrap(),
                    title: "say which head it is".into(),
                    author: "Ada".into(),
                    authored_at: at(0),
                }],
                patch: patch(head),
            },
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_waits_for_a_head_begin_anew_once_it_was_fetched_ahead() {
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let clones = MemoryClones::default();
        let memory = Memory::of(&MemoryRows::silent(), &feed).with_clones(&clones);
        let review = ReviewServer::start(memory, RUN.parse().unwrap(), LONGEST_MESSAGE).0;
        FeatureServer::followers_changed(&review, 1);
        let asked_for = async |fetches: usize| {
            while clones.fetches().len() < fetches {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
        };
        // It fails twice, and is there after the wait of two minutes.
        asked_for(2).await;
        clones.hold(held(HEAD));
        asked_for(3).await;

        // The branch moves on, and is pushed back when the clone is gone.
        clones.lose(&widgets(), &CommitId::new(HEAD).unwrap());
        feed.set([pull_request(NEXT_HEAD)]);
        asked_for(4).await;
        feed.set([pull_request(HEAD)]);
        asked_for(5).await;
        let failed = tokio::time::Instant::now();
        asked_for(6).await;

        let waited = failed.elapsed().as_secs();
        assert!((55..=65).contains(&waited), "{waited} seconds");
        let heads = clones.fetches();
        let heads: Vec<&str> = heads.iter().map(CommitId::as_str).collect();
        assert_eq!(heads, [HEAD, HEAD, HEAD, NEXT_HEAD, HEAD, HEAD]);
    }

    /// The files of the change at `head`, once they are there.
    fn ready_at<'a>(follower: &'a ChangeFollower, head: &str) -> Option<&'a wire::FilesAtHead> {
        match &follower.content.files {
            wire::ChangeFiles::Ready(files) if files.head == head => Some(files),
            _ => None,
        }
    }

    /// Review over a change at [`HEAD`], whose file the clones hold, with `stores` and a follower that has its files.
    async fn served_with_files(stores: &MemoryStores) -> (Served, ChangeFollower) {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let clones = MemoryClones::new([held(HEAD)]);
        let text = FileAtHead::Text(format!("{HEAD}\n"));
        clones.hold_file(&widgets(), &CommitId::new(HEAD).unwrap(), "HEAD.txt", text);
        let memory = Memory::of(&rows, &feed).with_clones(&clones);
        let served = Served::start(memory.with_stores(stores)).await;
        let mut inbox = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        inbox.until(|inbox| head_commit(inbox) == Some(HEAD)).await;
        let mut follower = ChangeFollower::follow(&served.client, &change()).await;
        let is_ready = |it: &ChangeFollower| ready_at(it, HEAD).is_some();
        follower.until(is_ready).await;
        (served, follower)
    }

    #[tokio::test]
    async fn a_branch_that_no_forge_knows_shows_the_commits_of_its_clone() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), []);
        let clones = MemoryClones::new([held(LOCAL_HEAD)]);
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;
        let mut inbox = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree_at_local_head()]));
        inbox.until(|inbox| !inbox.groups.is_empty()).await;

        let mut follower = ChangeFollower::follow(&served.client, &change()).await;
        follower
            .until(|it| ready_at(it, LOCAL_HEAD).is_some())
            .await;

        let files = ready_at(&follower, LOCAL_HEAD).expect("they are ready");
        assert_eq!(files.base, MERGE_BASE);
        assert_eq!(files.files[0].patch, patch(LOCAL_HEAD));
        assert_eq!(follower.content.summary.pull_request, None);
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_clone_that_a_read_finds_spoiled_is_fetched_anew_before_i_hear_of_it() {
        let feed = MemoryFeed::new(forge(), []);
        let rows = MemoryRows::silent();
        let clones = MemoryClones::new([held(LOCAL_HEAD)]);
        clones.spoil();
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;
        let mut inbox = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree_at_local_head()]));
        inbox.until(|inbox| !inbox.groups.is_empty()).await;

        let mut follower = ChangeFollower::follow(&served.client, &change()).await;
        let is_settled =
            |it: &ChangeFollower| !matches!(it.content.files, wire::ChangeFiles::Fetching { .. });
        follower.until(is_settled).await;

        let files = &follower.content.files;
        assert!(ready_at(&follower, LOCAL_HEAD).is_some(), "{files:?}");
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_local_head_that_is_there_shows_its_files_while_another_fetch_is_on_its_way() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), []);
        let clones = MemoryClones::new([held(LOCAL_HEAD)]);
        clones.fetch_another(AnotherFetch::OnItsWay);
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;
        let mut inbox = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree_at_local_head()]));
        inbox.until(|inbox| !inbox.groups.is_empty()).await;

        let mut follower = ChangeFollower::follow(&served.client, &change()).await;
        let there = |it: &ChangeFollower| ready_at(it, LOCAL_HEAD).is_some();
        follower.until(there).await;
        let files = ready_at(&follower, LOCAL_HEAD).expect("they are ready");
        assert_eq!(files.fetched_at, None, "its base was not read yet");

        clones.fetch_another(AnotherFetch::None);
        let read = |it: &ChangeFollower| {
            ready_at(it, LOCAL_HEAD).is_some_and(|files| files.fetched_at.is_some())
        };
        follower.until(read).await;
        served.server.stop().await;
    }

    fn add_comment(stamp: wire::StampKind) -> wire::AddComment {
        wire::AddComment {
            repository: widgets(),
            branch: BRANCH.into(),
            head: HEAD.into(),
            path: "HEAD.txt".into(),
            place: wire::Place {
                old: None,
                new: Some(wire::Span {
                    start: 1,
                    count: 1,
                    columns: None,
                }),
            },
            says: wire::Says {
                stamp: Some(stamp),
                words: Some(wire::Words {
                    text: wire::WrittenText::new("say it in words"),
                    given: wire::Given::Spoken,
                }),
                suggestion: None,
            },
            saw: wire::OnThePlace::Nothing,
        }
    }

    /// How each thread stands, as `follower` was told.
    fn stand(follower: &ChangeFollower) -> Option<Vec<wire::Stands>> {
        match &follower.content.threads {
            wire::Threads::Ready { threads } => {
                Some(threads.iter().map(|it| it.thread.stands.clone()).collect())
            }
            wire::Threads::Loading | wire::Threads::NotRead => None,
        }
    }

    #[tokio::test]
    async fn a_suggestion_comes_back_as_its_lines_and_not_with_a_stamp_or_without_lines() {
        let stores = MemoryStores::new();
        let (served, _follower) = served_with_files(&stores).await;
        let suggests = |stamp, lines: &[&str]| {
            let mut add = add_comment(wire::StampKind::Bad);
            let lines = lines.iter().map(|&it| it.to_owned()).collect();
            add.says = wire::Says {
                stamp,
                words: None,
                suggestion: Some(wire::CodeLines(lines)),
            };
            served.client.add_comment(add)
        };
        for refused in [
            suggests(Some(wire::StampKind::Bad), &["one"]).await,
            suggests(None, &[]).await,
        ] {
            let refused = refused.unwrap();
            assert!(
                matches!(refused, Err(wire::DraftError::InvalidComment { .. })),
                "{refused:?}"
            );
        }

        let added = suggests(None, &["  one", ""]).await.unwrap().unwrap();
        let lines = wire::CodeLines(vec!["  one".to_owned(), String::new()]);
        assert_eq!(added.thread.comment.suggestion, Some(lines));
        assert_eq!(added.thread.comment.stamp, None);
    }

    #[tokio::test]
    async fn a_comment_goes_and_comes_back_is_sent_and_resolved_and_every_follower_hears_it() {
        let stores = MemoryStores::new();
        let (served, mut follower) = served_with_files(&stores).await;
        let client = &served.client;
        let (repository, branch) = (widgets(), BRANCH.to_owned());

        let added = client.add_comment(add_comment(wire::StampKind::Bad));
        let added = added.await.unwrap().unwrap();
        assert_eq!(added.before, None);
        let thread = added.thread;
        let not_sent = [wire::Stands::NotSent];
        follower
            .until(|it| stand(it).as_deref() == Some(&not_sent))
            .await;
        let wire::Threads::Ready { threads } = &follower.content.threads else {
            panic!("they are there");
        };
        assert_eq!(threads[0].thread, thread);
        let at = wire::Sits::At {
            path: "HEAD.txt".into(),
            place: add_comment(wire::StampKind::Bad).place,
        };
        assert_eq!(threads[0].sits, at);

        let delete = wire::DeleteComment {
            repository: repository.clone(),
            branch: branch.clone(),
            comment: thread.comment.number,
            saw: add_comment(wire::StampKind::Bad).says,
        };
        assert_eq!(
            client.delete_comment(delete).await.unwrap(),
            Ok(thread.clone())
        );
        follower.until(|it| stand(it) == Some(Vec::new())).await;
        let restore = wire::RestoreComment {
            repository: repository.clone(),
            branch: branch.clone(),
            thread: Box::new(thread.clone()),
            saw: wire::OnThePlace::Nothing,
        };
        let restored = client.restore_comment(restore.clone()).await.unwrap();
        assert_eq!(restored.unwrap().thread, thread);
        let number = thread.comment.number;
        let again = client.restore_comment(restore).await.unwrap().unwrap();
        assert_eq!(
            (again.thread, again.before),
            (thread.clone(), Some(thread.clone()))
        );

        let take = wire::TakeCommentsToSend {
            repository: repository.clone(),
            branch: branch.clone(),
            request: "r-00000001".into(),
            address: Some("claude@widgets/one".parse().unwrap()),
        };
        let taken = client.take_comments_to_send(take).await.unwrap().unwrap();
        assert_eq!(taken.comments, [number]);
        assert!(taken.text.as_str().contains("say it in words"));
        let on_its_way = [wire::Stands::OnItsWay];
        follower
            .until(|it| stand(it).as_deref() == Some(&on_its_way))
            .await;

        // The mail says that it was sent, and cannot say in which message.
        let end = wire::EndSending {
            repository: repository.clone(),
            branch: branch.clone(),
            request: taken.request,
            ended: wire::SendingEnded::Sent { message: None },
        };
        let ended = client.end_sending(end.clone()).await.unwrap().unwrap();
        let sent = wire::Stands::Sent { message: None };
        assert_eq!(ended[0].stands, sent);
        assert_eq!(client.end_sending(end).await.unwrap(), Ok(ended));

        let resolve = wire::ResolveThread {
            repository: repository.clone(),
            branch: branch.clone(),
            named: wire::NamedThread::Thread(thread.id),
        };
        let resolved = client.resolve_thread(resolve).await.unwrap().unwrap();
        let is_mine = |stands: &wire::Stands| {
            matches!(
                stands,
                wire::Stands::Resolved {
                    by: wire::ResolvedBy::Me,
                    ..
                }
            )
        };
        assert!(is_mine(&resolved.stands));
        let reopen = wire::ReopenThread {
            repository,
            branch,
            thread: thread.id,
            saw: wire::OnThePlace::Nothing,
        };
        let again = client.reopen_thread(reopen).await.unwrap().unwrap().thread;
        assert_eq!(again.again, Some(number));
        follower
            .until(|it| {
                let stand = stand(it).unwrap_or_default();
                stand.len() == 2 && is_mine(&stand[0]) && stand[1] == wire::Stands::NotSent
            })
            .await;
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_finished_review_is_my_last_verdict_for_everybody_and_reads_as_text() {
        let stores = MemoryStores::new();
        let (served, mut follower) = served_with_files(&stores).await;
        let mut inbox = served.client.follow_inbox(wire::Unread::Pushed).await;
        let inbox = inbox.as_mut().unwrap();
        let client = &served.client;
        let add = add_comment(wire::StampKind::Bad);
        client.add_comment(add).await.unwrap().unwrap();
        let range = match &follower.content.files {
            wire::ChangeFiles::Ready(files) => (files.head.clone(), files.base.clone()),
            other => panic!("the files, and not {other:?}"),
        };
        let finish = wire::FinishReview {
            repository: widgets(),
            branch: BRANCH.into(),
            request: "f-00000001".into(),
            verdict: wire::Verdict::RequestChanges,
            words: Some(wire::Words {
                text: wire::WrittenText::new("Not yet."),
                given: wire::Given::Typed,
            }),
            head: range.0,
            base: range.1,
        };
        let asked = komrade_review_api::ReviewOperation::FinishReview(finish.clone());
        let finished = client.finish_review(finish.clone()).await.unwrap().unwrap();
        let again = client.finish_review(finish).await.unwrap().unwrap();
        assert_eq!(again, finished, "a double click makes no second one");
        assert_eq!((finished.review, finished.head.as_str()), (1, HEAD));
        assert_eq!(finished.diff, wire::ReviewedDiff::Kept);

        let last = Some(wire::LastVerdict {
            verdict: wire::Verdict::RequestChanges,
            head: HEAD.into(),
            at: finished.at,
            since: wire::SinceVerdict::Nothing,
        });
        follower.until(|it| it.content.last_verdict == last).await;
        let on_a_row = async {
            loop {
                let state = match inbox.next().await.unwrap() {
                    StreamMessage::Snapshot(it) | StreamMessage::Resync(it) => it.state.groups,
                    StreamMessage::Change(it) => match it.change {
                        wire::InboxChange::GroupChanged(group) => vec![group],
                        _ => continue,
                    },
                };
                let mut rows = state.iter().flat_map(|it| &it.rows);
                if rows.any(|it| it.last_verdict == last) {
                    break;
                }
            }
        };
        let limit = std::time::Duration::from_secs(10);
        let on_a_row = tokio::time::timeout(limit, on_a_row).await;
        on_a_row.expect("a row says it");

        let read = |review| wire::ReviewAsText {
            repository: widgets(),
            branch: BRANCH.into(),
            review,
        };
        let text = client.review_as_text(read(Some(1))).await.unwrap().unwrap();
        assert!(text.as_str().contains("I request changes."));
        assert!(text.as_str().contains("say it in words"));
        let draft = client.review_as_text(read(None)).await.unwrap();
        assert_eq!(draft, Err(wire::DraftError::NothingWritten));

        let session = Actor::Session {
            id: SessionId::from(SESSION),
            address: None,
        };
        let reply = served.review.carry_out(session, asked).await;
        let not_yours = Reply::of::<wire::FinishReview>(Err(wire::DraftError::NotYours));
        assert_eq!(format!("{reply:?}"), format!("{not_yours:?}"));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_comment_that_cannot_be_kept_or_that_a_session_asks_for_is_refused() {
        let (served, follower) = served_with_files(&MemoryStores::unavailable()).await;
        let add = add_comment(wire::StampKind::Why);
        let refused = served.client.add_comment(add.clone()).await.unwrap();
        assert_eq!(refused, Err(wire::DraftError::NotRead));
        assert_eq!(stand(&follower), None);

        let session = Actor::Session {
            id: SessionId::from(SESSION),
            address: None,
        };
        let asked = komrade_review_api::ReviewOperation::AddComment(add);
        let reply = served.review.carry_out(session, asked).await;
        let not_yours = Reply::of::<wire::AddComment>(Err(wire::DraftError::NotYours));
        assert_eq!(format!("{reply:?}"), format!("{not_yours:?}"));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn an_agent_that_leaves_its_token_out_does_not_write_in_my_name() {
        let session = Actor::Session {
            id: SessionId::from(SESSION),
            address: None,
        };
        let memory = Memory::of(&MemoryRows::silent(), &MemoryFeed::new(forge(), []));
        let served = Served::proven_by(RunBy(Some(session)), memory).await;
        let add = add_comment(wire::StampKind::Why);
        let refused = served.client.add_comment(add).await.unwrap();
        assert_eq!(refused, Err(wire::DraftError::NotYours));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_stamp_that_review_does_not_know_or_whose_sentence_has_no_end_is_refused() {
        let (served, _follower) = served_with_files(&MemoryStores::new()).await;
        let unknown = add_comment(wire::StampKind::Unknown);
        let refused = served.client.add_comment(unknown).await.unwrap();
        let is_invalid =
            |refused: &wire::DraftError| matches!(refused, wire::DraftError::InvalidComment { .. });
        assert!(is_invalid(&refused.unwrap_err()));

        let added = served.client.add_comment(add_comment(wire::StampKind::Bad));
        let thread = added.await.unwrap().unwrap().thread;
        let delete = wire::DeleteComment {
            repository: widgets(),
            branch: BRANCH.into(),
            comment: thread.comment.number,
            saw: add_comment(wire::StampKind::Bad).says,
        };
        let mut gone = served.client.delete_comment(delete).await.unwrap().unwrap();
        gone.comment.stamp.as_mut().unwrap().sentence = "x".repeat(10_000);
        let restore = wire::RestoreComment {
            repository: widgets(),
            branch: BRANCH.into(),
            thread: Box::new(gone),
            saw: wire::OnThePlace::Nothing,
        };
        let refused = served.client.restore_comment(restore).await.unwrap();
        assert!(is_invalid(&refused.unwrap_err()));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn an_undo_in_one_window_leaves_the_words_that_another_one_wrote_there() {
        let (served, _follower) = served_with_files(&MemoryStores::new()).await;
        let client = &served.client;
        let added = client.add_comment(add_comment(wire::StampKind::Bad)).await;
        let stamped = added.unwrap().unwrap().thread;
        let mut words = add_comment(wire::StampKind::Bad);
        words.says = wire::Says {
            words: Some(wire::Words {
                text: wire::WrittenText::new("Is this right?"),
                given: wire::Given::Typed,
            }),
            ..wire::Says::default()
        };
        words.saw = wire::OnThePlace::Comment {
            comment: stamped.comment.number,
            says: add_comment(wire::StampKind::Bad).says,
        };
        let written = client.add_comment(words).await.unwrap().unwrap().thread;
        assert_eq!(written.comment.number, stamped.comment.number);

        let undo = wire::DeleteComment {
            repository: widgets(),
            branch: BRANCH.into(),
            comment: stamped.comment.number,
            saw: wire::Says {
                stamp: Some(wire::StampKind::Bad),
                ..wire::Says::default()
            },
        };
        let comment = stamped.comment.number;
        assert_eq!(
            client.delete_comment(undo.clone()).await.unwrap(),
            Err(wire::DraftError::SaysAnother { comment })
        );
        let saw = wire::Says {
            words: written.comment.words.clone(),
            ..undo.saw.clone()
        };
        let seen = wire::DeleteComment { saw, ..undo };
        assert_eq!(client.delete_comment(seen).await.unwrap(), Ok(written));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_session_resolves_a_comment_by_its_number_when_it_was_sent_to_its_workspace() {
        let (served, mut follower) = served_with_files(&MemoryStores::new()).await;
        let client = &served.client;
        let added = client.add_comment(add_comment(wire::StampKind::Bad)).await;
        let number = added.unwrap().unwrap().thread.comment.number;
        let resolve = async |address: &str| {
            let session = komrade_control_api::Actor::Session {
                id: SessionId::from(SESSION),
                address: Some(address.parse().unwrap()),
            };
            let resolve = komrade_review_api::ReviewOperation::ResolveThread(wire::ResolveThread {
                repository: widgets(),
                branch: BRANCH.to_owned(),
                named: wire::NamedThread::Comment(number),
            });
            format!("{:?}", served.review.carry_out(session, resolve).await)
        };
        let refused = |error| format!("{:?}", Reply::of::<wire::ResolveThread>(Err(error)));
        let not_sent = wire::DraftError::NotSent { comment: number };
        assert_eq!(resolve("claude@widgets/one").await, refused(not_sent));

        let take = wire::TakeCommentsToSend {
            repository: widgets(),
            branch: BRANCH.to_owned(),
            request: "r-00000001".into(),
            address: Some("widgets/one".parse().unwrap()),
        };
        client.take_comments_to_send(take).await.unwrap().unwrap();
        let another = wire::DraftError::SentToAnother { comment: number };
        assert_eq!(resolve("claude@widgets/two").await, refused(another));

        resolve("claude@widgets/one").await;
        let by_the_session = |stands: &wire::Stands| {
            let by = wire::ResolvedBy::Session(SessionId::from(SESSION));
            matches!(stands, wire::Stands::Resolved { by: it, .. } if *it == by)
        };
        follower
            .until(|it| stand(it).is_some_and(|it| it.iter().all(by_the_session)))
            .await;
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_session_and_i_reply_under_a_comment_that_was_sent_and_everybody_who_looks_sees_it() {
        let (served, mut follower) = served_with_files(&MemoryStores::new()).await;
        let client = &served.client;
        let added = client.add_comment(add_comment(wire::StampKind::Why)).await;
        let number = added.unwrap().unwrap().thread.comment.number;
        let reply = |says: &str| wire::ReplyToThread {
            repository: widgets(),
            branch: BRANCH.to_owned(),
            named: wire::NamedThread::Comment(number),
            words: wire::Words {
                text: wire::WrittenText::new(says),
                given: wire::Given::Typed,
            },
        };
        let says = async |address: &str, says: &str| {
            let session = komrade_control_api::Actor::Session {
                id: SessionId::from(SESSION),
                address: Some(address.parse().unwrap()),
            };
            let reply = komrade_review_api::ReviewOperation::ReplyToThread(reply(says));
            format!("{:?}", served.review.carry_out(session, reply).await)
        };
        let refused = |error| format!("{:?}", Reply::of::<wire::ReplyToThread>(Err(error)));
        let not_sent = wire::DraftError::NotSent { comment: number };
        assert_eq!(
            client.reply(reply("Well?")).await.unwrap(),
            Err(not_sent.clone())
        );
        assert_eq!(says("claude@widgets/one", "So.").await, refused(not_sent));

        let take = |request: &str| wire::TakeCommentsToSend {
            repository: widgets(),
            branch: BRANCH.to_owned(),
            request: request.into(),
            address: "widgets/one".parse().ok(),
        };
        let sent = async |request: &str| {
            let taken = client.take_comments_to_send(take(request)).await;
            let end = wire::EndSending {
                repository: widgets(),
                branch: BRANCH.to_owned(),
                request: request.into(),
                ended: wire::SendingEnded::Sent { message: None },
            };
            client.end_sending(end).await.unwrap().unwrap();
            taken.unwrap().unwrap()
        };
        sent("r-00000001").await;
        let another = wire::DraftError::SentToAnother { comment: number };
        assert_eq!(says("claude@widgets/two", "So.").await, refused(another));
        for _ in 0..2 {
            says("claude@widgets/one", "It loads the page again.").await;
        }
        let answered = async || {
            let mut inbox = client.follow_inbox(wire::Unread::Pushed).await.unwrap();
            let StreamMessage::Snapshot(snapshot) = inbox.next().await.unwrap() else {
                panic!("the stream starts with a snapshot");
            };
            row(&snapshot.state).map(|row| row.answered)
        };
        assert_eq!(answered().await, Some(1));
        let empty = client.reply(reply(" ")).await.unwrap().unwrap_err();
        assert!(matches!(empty, wire::DraftError::InvalidComment { .. }));
        client.reply(reply("When?")).await.unwrap().unwrap();
        let changed = client.reply(reply("When is that?")).await.unwrap().unwrap();
        assert_eq!(answered().await, Some(0), "I replied");
        let mine = |thread: &wire::Thread| thread.replies.last().cloned().unwrap();
        assert_eq!(mine(&changed.before.unwrap()).words.text.as_str(), "When?");
        let waits = mine(&changed.thread);
        assert_eq!(waits.by, wire::ReplyBy::Me(wire::ReplyStands::NotSent));

        let taken = sent("r-00000002").await;
        assert_eq!(taken.comments, [waits.number]);
        assert!(taken.text.as_str().contains("When is that?"));
        let by_the_session = wire::ReplyBy::Session {
            session: SessionId::from(SESSION),
        };
        let was_sent = wire::ReplyBy::Me(wire::ReplyStands::Sent { message: None });
        follower
            .until(|it| {
                let wire::Threads::Ready { threads } = &it.content.threads else {
                    return false;
                };
                let replies = threads.iter().flat_map(|it| &it.thread.replies);
                let by: Vec<_> = replies.map(|it| &it.by).collect();
                by == [&by_the_session, &was_sent]
            })
            .await;
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_place_a_branch_and_a_request_that_are_none_are_refused() {
        let (served, _follower) = served_with_files(&MemoryStores::new()).await;
        let nowhere = wire::AddComment {
            place: wire::Place::default(),
            ..add_comment(wire::StampKind::Why)
        };
        let refused = served.client.add_comment(nowhere).await.unwrap();
        assert!(matches!(refused, Err(wire::DraftError::NoPlace { .. })));
        let says_nothing = wire::AddComment {
            says: wire::Says::default(),
            ..add_comment(wire::StampKind::Why)
        };
        let refused = served.client.add_comment(says_nothing).await.unwrap();
        assert!(matches!(
            refused,
            Err(wire::DraftError::InvalidComment { .. })
        ));
        let take = wire::TakeCommentsToSend {
            repository: widgets(),
            branch: "never-was".into(),
            request: "r-00000001".into(),
            address: Some("claude@widgets/one".parse().unwrap()),
        };
        let refused = served.client.take_comments_to_send(take.clone()).await;
        let unknown = wire::DraftError::UnknownChange {
            repository: widgets(),
            branch: "never-was".into(),
        };
        assert_eq!(refused.unwrap(), Err(unknown));
        let short = wire::TakeCommentsToSend {
            request: "r".into(),
            ..take
        };
        let refused = served.client.take_comments_to_send(short).await.unwrap();
        assert_eq!(refused, Err(wire::DraftError::InvalidRequest));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn the_files_of_a_followed_change_arrive_from_the_clones_and_again_when_its_head_moves() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let clones = MemoryClones::new([held(HEAD), held(NEXT_HEAD)]);
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;
        let mut inbox = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        inbox.until(|inbox| head_commit(inbox) == Some(HEAD)).await;

        let mut follower = ChangeFollower::follow(&served.client, &change()).await;
        follower
            .until(|follower| ready_at(follower, HEAD).is_some())
            .await;

        let files = ready_at(&follower, HEAD).unwrap();
        assert_eq!(files.base, MERGE_BASE);
        assert_eq!(files.commits.len(), 1);
        assert_eq!(files.commits[0].title, "say which head it is");
        assert_eq!(
            files.files,
            [wire::ChangedFile {
                path: "HEAD.txt".into(),
                old_path: None,
                status: wire::FileStatus::Added,
                binary: false,
                added: 1,
                removed: 0,
                patch: patch(HEAD),
            }]
        );

        feed.set([pull_request(NEXT_HEAD)]);
        follower
            .until(|follower| ready_at(follower, NEXT_HEAD).is_some())
            .await;
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_file_is_read_whole_at_the_head_it_is_asked_at_also_when_the_branch_moved_on() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(NEXT_HEAD)]);
        let clones = MemoryClones::new([held(HEAD), held(NEXT_HEAD)]);
        for head in [HEAD, NEXT_HEAD] {
            let commit = CommitId::new(head).unwrap();
            let text = FileAtHead::Text(format!("{head}\n"));
            clones.hold_file(&widgets(), &commit, "HEAD.txt", text);
            let film = FileAtHead::TooLarge { bytes: 9_000_000 };
            clones.hold_file(&widgets(), &commit, "film.mov", film);
        }
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;
        let read = async |head: &str, path: &str| {
            let read = wire::ReadFile {
                repository: widgets(),
                head: head.into(),
                path: path.into(),
            };
            served.client.read_file(read).await.unwrap()
        };

        let text = |head: &str| {
            Ok(wire::FileAtHead::Text {
                text: wire::FileText::new(format!("{head}\n")),
            })
        };
        assert_eq!(read(HEAD, "HEAD.txt").await, text(HEAD));
        assert_eq!(read(NEXT_HEAD, "HEAD.txt").await, text(NEXT_HEAD));
        assert_eq!(
            read(HEAD, "film.mov").await,
            Ok(wire::FileAtHead::TooLarge {
                bytes: 9_000_000,
                most: 4 * 1024 * 1024,
            })
        );
        let path = "gone.txt".to_owned();
        assert_eq!(
            read(HEAD, "gone.txt").await,
            Err(wire::ReadFileError::NoSuchFile { path })
        );
        for head in [MERGE_BASE, "main"] {
            let not_held = wire::ReadFileError::NotHeld { head: head.into() };
            assert_eq!(read(head, "HEAD.txt").await, Err(not_held));
        }
        served.server.stop().await;
    }

    #[tokio::test]
    async fn what_is_new_since_i_saw_a_change_is_read_in_the_clones_and_comes_after_its_files() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let clones = MemoryClones::new([held(HEAD), held(NEXT_HEAD)]);
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;
        let mut inbox = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        inbox.until(|inbox| head_commit(inbox) == Some(HEAD)).await;
        let mut follower = ChangeFollower::follow(&served.client, &change()).await;
        let since = |follower: &ChangeFollower, head: &str| {
            ready_at(follower, head).map(|files| files.marks.since.clone())
        };
        follower
            .until(|it| since(it, HEAD) == Some(wire::SinceSeen::NeverSeen))
            .await;

        let mark = wire::MarkSeen {
            repository: widgets(),
            branch: BRANCH.into(),
            head: HEAD.into(),
            base: MERGE_BASE.into(),
        };
        assert_eq!(served.client.mark_seen(mark).await.unwrap(), Ok(None));
        let nothing_new = wire::SinceSeen::Compared {
            files: vec![wire::FileSince::Same],
            left: Vec::new(),
        };
        follower
            .until(|it| since(it, HEAD).as_ref() == Some(&nothing_new))
            .await;

        feed.set([pull_request(NEXT_HEAD)]);
        let is_compared = |follower: &ChangeFollower| {
            let since = since(follower, NEXT_HEAD);
            matches!(since, Some(wire::SinceSeen::Compared { .. }))
        };
        tokio::time::timeout(PATIENCE, follower.until(is_compared))
            .await
            .expect("what is new is worked out");

        let Some(wire::SinceSeen::Compared { files, left }) = since(&follower, NEXT_HEAD) else {
            panic!("it was compared");
        };
        let line = wire::LineRange { start: 1, count: 1 };
        let new_line = wire::FileSince::New {
            added: vec![line],
            removed: Vec::new(),
        };
        assert_eq!((files, left), (vec![new_line], Vec::new()));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn the_clones_let_go_of_heads_that_no_change_is_at_once_everything_is_found() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let clones = MemoryClones::new([held(HEAD), held(NEXT_HEAD)]);
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;
        let mut inbox = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        inbox.until(|inbox| head_commit(inbox) == Some(HEAD)).await;

        let kept = CommitId::new(HEAD).unwrap();
        let only_one_is_kept = async {
            while *clones.heads(&widgets()).await.unwrap() != [kept.clone()] {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(PATIENCE, only_one_is_kept)
            .await
            .expect("the other one goes");
        served.server.stop().await;
    }

    #[tokio::test]
    async fn the_heads_of_unread_changes_are_fetched_with_nobody_looking_also_after_one_that_cannot_be()
     {
        let rows = MemoryRows::silent();
        let not_there = PullRequestSummary {
            number: PullRequestNumber::new(NUMBER + 1).unwrap(),
            head: BranchName::new("feature/two").unwrap(),
            updated_at: at(1),
            ..pull_request(NEXT_HEAD)
        };
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD), not_there]);
        let clones = MemoryClones::new([held(HEAD)]);
        let head = [CommitId::new(HEAD).unwrap()];
        clones.let_go(&widgets(), &head).await.unwrap();
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;

        let _inbox = Follower::follow(&served.client).await;

        let is_fetched = async {
            while *clones.heads(&widgets()).await.unwrap() != head {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(PATIENCE, is_fetched)
            .await
            .expect("the clones have the one that can be fetched");
        served.server.stop().await;
    }

    #[tokio::test]
    async fn what_i_have_seen_and_viewed_is_marked_through_the_client_and_kept() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(NEXT_HEAD)]);
        let clones = MemoryClones::new([held(HEAD), held(NEXT_HEAD)]);
        let stores = MemoryStores::new();
        let memory = Memory::of(&rows, &feed).with_clones(&clones);
        let served = Served::start(memory.with_stores(&stores)).await;
        let mut inbox = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        inbox
            .until(|inbox| head_commit(inbox) == Some(NEXT_HEAD))
            .await;
        let mut follower = ChangeFollower::follow(&served.client, &change()).await;
        follower
            .until(|follower| ready_at(follower, NEXT_HEAD).is_some())
            .await;
        let seen = |head: &str| wire::SeenMark {
            head: head.into(),
            base: MERGE_BASE.into(),
        };
        let mark_seen = async |head: &str| {
            let mark = wire::MarkSeen {
                repository: widgets(),
                branch: BRANCH.into(),
                head: head.into(),
                base: MERGE_BASE.into(),
            };
            served.client.mark_seen(mark).await.unwrap()
        };
        let mark_viewed = async |head: &str| {
            let mark = wire::MarkViewed {
                repository: widgets(),
                branch: BRANCH.into(),
                head: head.into(),
                base: MERGE_BASE.into(),
                path: "HEAD.txt".into(),
            };
            served.client.mark_viewed(mark).await.unwrap()
        };

        assert_eq!(mark_seen(NEXT_HEAD).await, Ok(None));
        // The head of before is in the clones alone.
        assert_eq!(mark_seen(HEAD).await, Ok(Some(seen(NEXT_HEAD))));
        let never_fetched = "4".repeat(40);
        let refused = wire::MarkSeenError::NotHeld {
            head: never_fetched.clone(),
        };
        assert_eq!(mark_seen(&never_fetched).await, Err(refused));
        assert_eq!(mark_viewed(NEXT_HEAD).await, Ok(wire::ViewState::NotViewed));
        assert_eq!(mark_viewed(NEXT_HEAD).await, Ok(wire::ViewState::Viewed));
        let refused = wire::MarkViewedError::AnotherHead {
            head: HEAD.into(),
            now: NEXT_HEAD.into(),
        };
        assert_eq!(mark_viewed(HEAD).await, Err(refused));

        let kept = stores.change_marks().kept();
        let kept: Vec<_> = kept
            .iter()
            .map(|marks| (marks.seen().cloned(), marks.viewed().len()))
            .collect();
        assert_eq!(kept, [(Some(held(HEAD).range), 1)]);
        let unmark_seen = wire::UnmarkSeen {
            repository: widgets(),
            branch: BRANCH.into(),
        };
        let removed = served.client.unmark_seen(unmark_seen).await.unwrap();
        assert_eq!(removed, Ok(Some(seen(HEAD))));
        let unmark_viewed = wire::UnmarkViewed {
            repository: widgets(),
            branch: BRANCH.into(),
            path: "HEAD.txt".into(),
        };
        let removed = served.client.unmark_viewed(unmark_viewed).await.unwrap();
        assert_eq!(removed, Ok(wire::ViewState::Viewed));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn the_largest_text_that_is_read_whole_arrives_whole() {
        let line = "\t\"0123456789ab\"\n";
        let most = usize::try_from(FileAtHead::MOST_BYTES).unwrap();
        let mut text = line.repeat(most / line.len());
        text.push_str(&"a".repeat(most - text.len()));
        let clones = MemoryClones::new([held(HEAD)]);
        let head = CommitId::new(HEAD).unwrap();
        clones.hold_file(
            &widgets(),
            &head,
            "most.txt",
            FileAtHead::Text(text.clone()),
        );
        let (rows, feed) = (MemoryRows::silent(), MemoryFeed::silent(forge()));
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;

        let read = wire::ReadFile {
            repository: widgets(),
            head: HEAD.into(),
            path: "most.txt".into(),
        };
        let read = served.client.read_file(read).await.unwrap();

        let text = wire::FileText::new(text);
        assert_eq!(read, Ok(wire::FileAtHead::Text { text }));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_head_that_the_clones_cannot_fetch_says_why_and_a_refresh_asks_for_it_again() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let clones = MemoryClones::default();
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;
        let mut inbox = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        inbox.until(|inbox| head_commit(inbox) == Some(HEAD)).await;
        let mut follower = ChangeFollower::follow(&served.client, &change()).await;

        let unreachable = wire::ChangeFiles::Unavailable {
            head: HEAD.into(),
            reason: wire::FetchFailure::Unreachable,
        };
        follower
            .until(|follower| follower.content.files == unreachable)
            .await;

        clones.hold(held(HEAD));
        served
            .client
            .refresh(wire::Refresh::default())
            .await
            .unwrap()
            .unwrap();
        follower
            .until(|follower| ready_at(follower, HEAD).is_some())
            .await;
        served.server.stop().await;
    }

    #[tokio::test]
    async fn the_forge_is_told_which_pull_request_someone_looks_at_and_when_nobody_does() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let (served, _inbox) = served_with_a_pull_request(&rows, &feed).await;
        assert_eq!(feed.looked_at(), []);

        let mut follower = ChangeFollower::follow(&served.client, &change()).await;
        // The forge is asked when someone starts to look, and what it delivers reaches the follower.
        let opened_at = follower.revision;
        follower
            .until(|follower| follower.revision > opened_at)
            .await;
        assert_eq!(feed.looked_at(), [pull_request(HEAD).id()]);

        follower.stream.close().await;
        let looked_away = async {
            while !feed.looked_at().is_empty() {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        };
        tokio::time::timeout(PATIENCE, looked_away)
            .await
            .expect("the forge is told in time");
        served.server.stop().await;
    }
}

/// How I stand with each change: the inbox for the head that counts, the read state of a change, and the marks
/// that are kept from one run to the next.
mod read {
    use komrade_review::ReviewStores;
    use komrade_review_client::{CountedInboxStream, MarkMoves, MarkRead, MarkUnread, MarkedRead};

    use super::*;

    /// A follower of the inbox for the pushed head, with the inbox that its stream brought so far.
    struct CountedFollower {
        stream: CountedInboxStream,
        inbox: wire::Inbox,
        revision: Revision,
    }

    impl CountedFollower {
        async fn follow(client: &ReviewClient) -> Self {
            let mut stream = client.follow_inbox(wire::Unread::Pushed).await.unwrap();
            let StreamMessage::Snapshot(snapshot) = stream.next().await.unwrap() else {
                panic!("the stream starts with a snapshot");
            };
            Self {
                stream,
                inbox: snapshot.state,
                revision: snapshot.revision,
            }
        }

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

    /// How I stand with the row [`ROW`], once it has the pull request at [`HEAD`].
    fn read_at_head(inbox: &wire::Inbox) -> Option<Option<wire::ReadState>> {
        (head_commit(inbox) == Some(HEAD)).then(|| row(inbox).and_then(|row| row.state))
    }

    fn went(was: Option<&str>, is: &str) -> Result<MarkedRead, wire::MarkError> {
        let (was, is) = (was.map(str::to_owned), Some(is.to_owned()));
        Ok(MarkedRead { was, is })
    }

    fn mark_read(head: &str) -> MarkRead {
        MarkRead {
            repository: widgets(),
            branch: BRANCH.into(),
            head: head.into(),
            moves: MarkMoves::Forward,
        }
    }

    #[tokio::test]
    async fn a_mark_that_only_goes_forward_stays_when_the_clone_does_not_know_an_earlier_head() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let served = Served::start(Memory::of(&rows, &feed)).await;
        let mut counted = CountedFollower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        counted
            .until(|inbox| head_commit(inbox) == Some(HEAD))
            .await;
        served
            .client
            .mark_read(mark_read(HEAD))
            .await
            .unwrap()
            .unwrap();

        let earlier = MarkRead {
            moves: MarkMoves::Forward,
            ..mark_read(&"9".repeat(40))
        };
        let stays = served.client.mark_read(earlier).await.unwrap();
        let after = served.client.mark_read(mark_read(HEAD)).await.unwrap();

        assert_eq!(stays, went(Some(HEAD), HEAD));
        assert_eq!(after, went(Some(HEAD), HEAD));

        let from_another = MarkRead {
            moves: MarkMoves::From("8".repeat(40)),
            ..mark_read(&"9".repeat(40))
        };
        let stays = served.client.mark_read(from_another).await.unwrap();
        assert_eq!(stays, went(Some(HEAD), HEAD));
        let not_there = MarkUnread {
            repository: widgets(),
            branch: BRANCH.into(),
            from: Some("8".repeat(40)),
        };
        let stays = served.client.mark_unread(not_there).await.unwrap();
        assert_eq!(stays, Ok(None));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn the_inbox_for_the_pushed_head_says_a_row_is_unread_until_it_is_marked_read() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let served = Served::start(Memory::of(&rows, &feed)).await;
        let mut counted = CountedFollower::follow(&served.client).await;
        let mut live = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        counted
            .until(|inbox| read_at_head(inbox) == Some(Some(wire::ReadState::Unread { new: None })))
            .await;

        let first = served.client.mark_read(mark_read(HEAD)).await.unwrap();
        counted
            .until(|inbox| read_at_head(inbox) == Some(Some(wire::ReadState::Read)))
            .await;
        let again = served.client.mark_read(mark_read(HEAD)).await.unwrap();
        live.until(|inbox| head_commit(inbox) == Some(HEAD)).await;

        assert_eq!(first, went(None, HEAD));
        assert_eq!(again, went(Some(HEAD), HEAD));
        assert_eq!(
            row(&live.inbox).expect("the row is there").state,
            None,
            "the live state of review counts no head"
        );
        served.server.stop().await;
    }

    #[tokio::test]
    async fn a_change_that_review_does_not_know_is_not_marked() {
        let served = Served::start(Memory::of(
            &MemoryRows::silent(),
            &MemoryFeed::silent(forge()),
        ))
        .await;
        let refused = wire::MarkError::UnknownChange {
            repository: widgets(),
            branch: BRANCH.into(),
        };

        let read = served.client.mark_read(mark_read(HEAD)).await.unwrap();
        let unread = served
            .client
            .mark_unread(MarkUnread {
                repository: widgets(),
                branch: BRANCH.into(),
                from: None,
            })
            .await
            .unwrap();
        let no_commit = served
            .client
            .mark_read(mark_read("not a commit"))
            .await
            .unwrap();

        assert_eq!(read, Err(refused.clone()));
        assert_eq!(unread, Err(refused.clone()));
        assert_eq!(no_commit, Err(refused));
        served.server.stop().await;
    }

    #[tokio::test]
    async fn the_marks_are_kept_and_a_review_that_starts_again_reads_them() {
        let stores = MemoryStores::new();
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let served = Served::start(Memory::of(&rows, &feed).with_stores(&stores)).await;
        let mut counted = CountedFollower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        counted.until(|inbox| read_at_head(inbox).is_some()).await;
        served
            .client
            .mark_read(mark_read(HEAD))
            .await
            .unwrap()
            .unwrap();
        counted
            .until(|inbox| read_at_head(inbox) == Some(Some(wire::ReadState::Read)))
            .await;
        served.server.stop().await;

        let rows = MemoryRows::silent();
        let again = Served::start(Memory::of(&rows, &feed).with_stores(&stores)).await;
        let mut counted = CountedFollower::follow(&again.client).await;
        rows.state(stated(1, vec![worktree()]));

        counted
            .until(|inbox| read_at_head(inbox) == Some(Some(wire::ReadState::Read)))
            .await;
        assert_eq!(stores.change_marks().kept().len(), 1);
        again.server.stop().await;
    }

    #[tokio::test]
    async fn the_stream_of_a_change_says_its_heads_and_how_i_stand_with_it() {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let served = Served::start(Memory::of(&rows, &feed)).await;
        let mut inbox = Follower::follow(&served.client).await;
        rows.state(stated(0, vec![worktree()]));
        inbox.until(|inbox| head_commit(inbox) == Some(HEAD)).await;
        let name = wire::ChangeName {
            repository: widgets(),
            branch: BRANCH.into(),
            unread: wire::Unread::Pushed,
        };
        let mut stream = served.client.follow_change(&name).await.unwrap();
        let StreamMessage::Snapshot(snapshot) = stream.next().await.unwrap() else {
            panic!("the stream starts with a snapshot");
        };

        served
            .client
            .mark_read(mark_read(HEAD))
            .await
            .unwrap()
            .unwrap();
        let heads_now = loop {
            match stream.next().await.unwrap() {
                StreamMessage::Change(change) => {
                    if let wire::ContentChange::HeadsChanged(now) = change.change {
                        break now;
                    }
                }
                message => panic!("only changes follow the snapshot: {message:?}"),
            }
        };

        let pushed = wire::HeadAt {
            commit: HEAD.into(),
            at: at(0),
        };
        assert_eq!(snapshot.state.heads.pushed, Some(pushed.clone()));
        assert_eq!(snapshot.state.heads.local, None);
        assert_eq!(
            snapshot.state.state,
            Some(wire::ReadState::Unread { new: None })
        );
        assert_eq!(heads_now.heads.pushed, Some(pushed));
        assert_eq!(heads_now.state, Some(wire::ReadState::Read));
        served.server.stop().await;
    }

    /// How many commits [`LOCAL_HEAD`] has past [`HEAD`].
    const LOCAL_COMMITS: u32 = 1;

    #[tokio::test]
    async fn the_inbox_for_the_local_head_counts_the_commits_of_the_checkout_with_nobody_looking_at_its_change()
     {
        let rows = MemoryRows::silent();
        let feed = MemoryFeed::new(forge(), [pull_request(HEAD)]);
        let clones = MemoryClones::new([MemoryHead {
            repository: widgets(),
            range: CommitRange {
                base: CommitId::new(HEAD).unwrap(),
                head: CommitId::new(LOCAL_HEAD).unwrap(),
            },
            diff: ChangeDiff {
                commits: vec![Commit {
                    id: CommitId::new(LOCAL_HEAD).unwrap(),
                    title: "a step that is not pushed".into(),
                    author: "Ada".into(),
                    authored_at: at(2),
                }],
                patch: String::new(),
            },
        }]);
        let served = Served::start(Memory::of(&rows, &feed).with_clones(&clones)).await;
        let mut local = {
            let mut stream = served
                .client
                .follow_inbox(wire::Unread::Local)
                .await
                .unwrap();
            let StreamMessage::Snapshot(snapshot) = stream.next().await.unwrap() else {
                panic!("the stream starts with a snapshot");
            };
            CountedFollower {
                stream,
                inbox: snapshot.state,
                revision: snapshot.revision,
            }
        };
        rows.state(stated(2, vec![worktree_at_local_head()]));
        local.until(|inbox| read_at_head(inbox).is_some()).await;
        served
            .client
            .mark_read(mark_read(HEAD))
            .await
            .unwrap()
            .unwrap();
        local
            .until(|inbox| {
                read_at_head(inbox)
                    == Some(Some(wire::ReadState::Unread {
                        new: Some(LOCAL_COMMITS),
                    }))
            })
            .await;
        served.server.stop().await;
    }
}

/// What of review panics.
#[derive(Clone, Copy)]
enum Panics {
    /// The task that owns review, as it reads what was kept.
    Review,
    /// The task that follows the source of rows.
    Rows,
}

struct Broken {
    memory: Memory,
    rows: BTreeMap<SourceId, Titled<BrokenRows>>,
    panics: Panics,
}

struct BrokenRows(Panics);

impl komrade_review_inbox::RowSource for BrokenRows {
    async fn work(&self) {}

    async fn rest(&self) {}

    async fn read_again(&self) {}

    async fn next(&self) -> RowsStated {
        match self.0 {
            Panics::Rows => panic!("the source of rows panics in this test"),
            Panics::Review => std::future::pending().await,
        }
    }
}

impl ReviewContext for Broken {
    type Rows = BrokenRows;
    type Forge = MemoryFeed;
    type Merging = MemoryFeed;
    type Clones = MemoryClones;
    type Stores = MemoryStores;

    fn clones(&self) -> &MemoryClones {
        &self.memory.clones
    }

    fn stores(&self) -> &MemoryStores {
        match self.panics {
            Panics::Review => panic!("the task of review panics in this test"),
            Panics::Rows => &self.memory.stores,
        }
    }

    fn row_sources(&self) -> &BTreeMap<SourceId, Titled<BrokenRows>> {
        &self.rows
    }

    fn forges(&self) -> &BTreeMap<ForgeHost, Titled<MemoryFeed>> {
        &self.memory.forges
    }

    fn merging(&self, host: &ForgeHost) -> Option<&MemoryFeed> {
        self.memory.forges.get(host).map(|forge| &forge.source)
    }
}

#[tokio::test]
async fn review_that_panicked_ends_every_stream_and_answers_that_it_does_not_run() {
    for panics in [Panics::Review, Panics::Rows] {
        let served = Served::start(Broken {
            memory: Memory::of(&MemoryRows::silent(), &MemoryFeed::silent(forge())),
            rows: BTreeMap::from([(
                SourceId::new(SESSIONS),
                Titled::new("Sessions", BrokenRows(panics)),
            )]),
            panics,
        })
        .await;
        let change = wire::ChangeName {
            repository: widgets(),
            branch: BRANCH.to_owned(),
            unread: wire::Unread::Pushed,
        };

        // A stream that opens before the panic brings its snapshot first.
        let every_stream_ends = async {
            let mut live = served.client.follow().await.unwrap();
            while live.next().await.is_ok() {}
            let mut inbox = served
                .client
                .follow_inbox(wire::Unread::Pushed)
                .await
                .unwrap();
            while inbox.next().await.is_ok() {}
            let mut of_the_change = served.client.follow_change(&change).await.unwrap();
            while of_the_change.next().await.is_ok() {}
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), every_stream_ends)
            .await
            .expect("every stream ends");
        let refreshed = served.client.refresh(wire::Refresh::default()).await;

        assert!(matches!(
            *refreshed.unwrap_err(),
            SendError::Unavailable { .. }
        ));
        served.server.stop().await;
    }
}

#[test]
fn a_client_takes_the_largest_diff_that_review_says() {
    // The form of a message makes a diff longer.
    const { assert!(ControlClientConfiguration::LARGEST_MESSAGE >= 4 * ReviewConfig::LARGEST_SHOWN) }
}
