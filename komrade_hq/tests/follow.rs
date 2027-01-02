//! The app following review on a daemon's socket: the state and the tasks of `follow` together, as the window
//! joins them, against review mounted on a control server over parts in memory.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::TimeZone;
use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use komrade_control_api::{Actor, Feature, Revision, RunId, Snapshot, StreamMessage, Token};
use komrade_control_client::{ControlClient, ControlClientConfiguration};
use komrade_control_server::{
    AttachError, ControlPlane, ControlServer, ControlServerConfiguration, FeatureServer, MayFollow,
    NotProven, Output, Proofs, Publisher, Reply, SnapshotResult, SubjectPublisher, SubjectServer,
    SubjectSnapshotError,
};
use komrade_fleet_client::{Directory, DirectoryChange, Factory, Fleet, Mesh, Project};
use komrade_hq::follow::{self, Arrived, Effects, FollowConfiguration};
use komrade_hq::hq::{Command, Effect, Hq, Input, View, fixtures};
use komrade_hq_change::{
    ChangeCommand, ChangeView, Extent, FetchFailure, MarksNote, Shows, TreeRow,
};
use komrade_hq_inbox::{InboxCommand, WorkspaceEnd};
use komrade_hq_mail::replies::{RepliesInput, ReplyCommand};
use komrade_hq_mail::{MailCommand, MailInput, NoAnswer, ScopeSaid};
use komrade_hq_questions::{AnswerOutcome, LogSaid, QuestionsInput};
use komrade_hq_shell::{
    ChangeRef, Connection, Focus, NewSession, Refusal, Screen, ShellCommand, Tab, TabCommand,
    Toast, ToastButton, ToastTone, UnreadCounts,
};
use komrade_hq_start::{ButtonView, Field, FormView, StartCommand, StartView};
use komrade_hq_terminal::{End, Stand, TerminalCommand, TerminalInput};
use komrade_journal_client::{Entry, Journal, JournalChange, Tail};
use komrade_kernel::{AskedBy, ItemNumber, ItemReference, MessageId, Repository, SafehouseId};
use komrade_questions_api::{
    LogPage, QuestionsOperation, ReadLog, ReadQuestion, ReadQuestionError,
};
use komrade_questions_client::{
    Answer, AnswerError, AnsweredWhere, Asked, Asker, OpenQuestion, OpenQuestions, PartGiven,
    Question, Questions, QuestionsChange,
};
use komrade_review::{
    BranchName, ChangeDiff, ChangeId, Checks, Commit, CommitId, CommitRange, Concern, FeedError,
    FetchSource, FileAtHead, ForgeHost, Looked, PullRequestNumber, PullRequestSummary, SourceId,
    Timestamp,
};
use komrade_review_client::{
    Inbox, InboxChange, MarkMoves, MarkRead, Review, ReviewClient, SourceStatus,
};
use komrade_review_inbox::{Attachment, GroupId, RowId, RowsStated, StatedGroup, StatedRow};
use komrade_review_memory::{MemoryClones, MemoryFeed, MemoryHead, MemoryRows, MemoryStores};
use komrade_review_server::{ReviewContext, ReviewServer, Titled};
use komrade_sessions_client::{
    AgentCli, AgentToStart, EndSession, EndSessionError, Lasts, OpenTerminal, OpenTerminalError,
    Opened, SessionId, Sizing, StartSession, StartSessionWithAgent, TerminalEnd, TerminalOf,
    TerminalSize, TerminalView,
};
use komrade_sessions_server::{AttachedTerminal, SessionsContext, SessionsServer};
use komrade_start_api::{
    Runs, Start, StartOperation, StartWithSessionError, StartWorkspaceWithSession,
    StartedWithSession,
};
use komrade_walkie_talkie_api::WalkieTalkieOperation;
use komrade_walkie_talkie_client::{
    Address, ListedSafehouse, MailText, MessageReference, Messages, MyMail, MyMailChange, Newest,
    Opener, Reply as ReplyToMail, Scope, SendError as MailSendError, WalkieTalkie, Writer,
};
use komrade_workspaces_api::{
    AddRepository, AddRepositoryError, AdoptWorktree, AdoptWorktreeError, BranchesToStartFrom,
    CloseTab, Consent, EndWorkspaceError, EveryWorkspace, FileList, FileListChange, FilesIn,
    ForgeItem, IssueState, ItemKind, LaidOut, LayoutChange, LayoutList, ListBranches, Pane, PaneId,
    PaneTab, PaneTree, Placement, Proposal, Proposals, ProposeWorkspace, RemoveWorkspace,
    StartWorkspace, StartWorkspaceError, Tree, TreeChange, Workspace, WorkspaceLayout,
    WorkspaceLayouts, Workspaces, WorkspacesOperation, WorktreeFiles,
};
use tempfile::TempDir;
use tokio::net::UnixListener;
use tokio::sync::Notify;

#[path = "follow/stamps.rs"]
mod stamps;

/// No agent runs the app.
struct NoAgentAsks;

impl Proofs for NoAgentAsks {
    async fn prove(&self, _: Token) -> Result<Actor, NotProven> {
        Err(NotProven::DoesNotHold {
            reason: "this daemon gives out no tokens".to_owned(),
        })
    }

    async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
        Ok(None)
    }
}

/// No agent runs the app, which cannot be found out the first two times. It holds how often that was asked.
#[derive(Default)]
struct NotKnownAtFirst(AtomicUsize);

impl Proofs for NotKnownAtFirst {
    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        NoAgentAsks.prove(token).await
    }

    async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
        match self.0.fetch_add(1, Ordering::SeqCst) {
            0 | 1 => Err(NotProven::NotKnown {
                reason: "`ps` did not answer in time".to_owned(),
            }),
            _ => Ok(None),
        }
    }
}

/// As many bytes as one message to an agent has here.
const LONGEST_MESSAGE: usize = 64 * 1024;
const WIDGETS: &str = "example.com/acme/widgets";
const PROJECT: &str = "repository:example.com/acme/widgets";
const BRANCH: &str = "feature/one";
const NUMBER: u64 = 1;
const FIRST_RUN: u64 = 1;
const SECOND_RUN: u64 = 2;

/// How long a test waits for what it expects before it fails, so a broken stream ends a test and does not hang it.
const PATIENCE: Duration = Duration::from_secs(30);

/// Review's parts in memory: one source of rows, and the forge of `example.com`.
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

fn widgets() -> Repository {
    WIDGETS.parse().unwrap()
}

fn forge() -> ForgeHost {
    ForgeHost::of(&widgets())
}

fn nine() -> Timestamp {
    chrono::Utc.with_ymd_and_hms(2026, 1, 1, 9, 0, 0).unwrap()
}

/// A row of the project that is called `title`, with nothing attached.
fn row(title: &str) -> StatedRow {
    StatedRow {
        group: Some(StatedGroup {
            id: GroupId::new(PROJECT),
            title: Some("acme/widgets".to_owned()),
        }),
        ..StatedRow::new(RowId::new(&format!("row:{title}")), title)
    }
}

/// A row of the project that is called `title` and names the branch [`BRANCH`] of `widgets`.
fn row_on_the_branch(title: &str) -> StatedRow {
    StatedRow {
        attachments: vec![Attachment::Branch {
            change: ChangeId {
                repository: widgets(),
                branch: BranchName::new(BRANCH).unwrap(),
            },
            base: None,
        }],
        ..row(title)
    }
}

fn stated(rows: Vec<StatedRow>) -> RowsStated {
    RowsStated {
        as_of: nine(),
        looked: Looked::Everywhere,
        groups: Vec::new(),
        rows,
    }
}

/// The open pull request [`NUMBER`] of `widgets`, from [`BRANCH`].
fn pull_request() -> PullRequestSummary {
    PullRequestSummary {
        repository: widgets(),
        number: PullRequestNumber::new(NUMBER).unwrap(),
        title: "A change".to_owned(),
        author: "someone".to_owned(),
        draft: false,
        head: BranchName::new(BRANCH).unwrap(),
        head_commit: CommitId::new(&"1".repeat(40)).unwrap(),
        base: BranchName::new("main").unwrap(),
        from_fork: false,
        checks: Checks::default(),
        updated_at: nine(),
        url: format!("https://{WIDGETS}/pull/{NUMBER}"),
        concern: Some(Concern::OpenedByMe),
        fetch: FetchSource {
            address: format!("https://{WIDGETS}.git"),
            head_ref: format!("refs/pull/{NUMBER}/head"),
        },
        stack: None,
    }
}

/// Serves review over `rows` and `feed` on `socket`, as the run `run` of a daemon, with clones that hold nothing.
fn serve(socket: &Path, run: u64, rows: &MemoryRows, feed: &MemoryFeed) -> ControlServer {
    serve_with_clones(socket, run, rows, feed, &MemoryClones::default())
}

/// Serves review over `rows`, `feed` and `clones` on `socket`, as the run `run` of a daemon.
fn serve_with_clones(
    socket: &Path,
    run: u64,
    rows: &MemoryRows,
    feed: &MemoryFeed,
    clones: &MemoryClones,
) -> ControlServer {
    let review = review_over(run, rows, feed, clones);
    serve_review(socket, review.clone(), &review)
}

/// Review over `rows`, `feed` and `clones`, as the run `run` of a daemon has it.
fn review_over(
    run: u64,
    rows: &MemoryRows,
    feed: &MemoryFeed,
    clones: &MemoryClones,
) -> ReviewServer {
    let memory = Memory {
        row_sources: BTreeMap::from([(SourceId::new("rows"), Titled::new("Rows", rows.clone()))]),
        forges: BTreeMap::from([(forge(), Titled::new("Example", feed.clone()))]),
        clones: clones.clone(),
        stores: MemoryStores::new(),
    };
    let (review, _events) =
        ReviewServer::start(memory, RunId::from_random_bits(run), LONGEST_MESSAGE);
    review
}

/// Serves the inboxes and the changes of `review` on `socket`, with `operations` as who carries out what I ask of it.
fn serve_review(
    socket: &Path,
    operations: impl FeatureServer<Feature = Review>,
    review: &ReviewServer,
) -> ControlServer {
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    plane.prove_with(NoAgentAsks);
    plane.mount(operations).unwrap();
    plane.mount_subject(review.inboxes()).unwrap();
    plane.mount_subject(review.clone()).unwrap();
    ControlServer::start(plane, UnixListener::bind(socket).unwrap())
}

type ReviewOperation = <Review as Feature>::Operation;

/// Review, which tells the test of each read mark that it answered.
struct TellsOfReadMarks {
    review: ReviewServer,
    answered: tokio::sync::mpsc::UnboundedSender<()>,
}

impl FeatureServer for TellsOfReadMarks {
    type Feature = Review;

    async fn carry_out(&self, actor: Actor, operation: ReviewOperation) -> Reply {
        let is_read_mark = matches!(operation, ReviewOperation::MarkRead(_));
        let reply = self.review.carry_out(actor, operation).await;
        if is_read_mark {
            let _ = self.answered.send(());
        }
        reply
    }

    fn may_follow(&self, actor: &Actor) -> MayFollow {
        FeatureServer::may_follow(&self.review, actor)
    }

    async fn snapshot(&self) -> SnapshotResult<Inbox> {
        FeatureServer::snapshot(&self.review).await
    }

    fn publisher(&self) -> &Publisher<InboxChange> {
        FeatureServer::publisher(&self.review)
    }

    fn followers_changed(&self, followers: usize) {
        FeatureServer::followers_changed(&self.review, followers);
    }
}

/// The head of the pull request as the clones hold it: one commit, which adds one file.
fn held_head() -> MemoryHead {
    let head = pull_request().head_commit;
    MemoryHead {
        repository: widgets(),
        range: CommitRange {
            base: CommitId::new(&"0".repeat(40)).unwrap(),
            head: head.clone(),
        },
        diff: ChangeDiff {
            commits: vec![Commit {
                id: head,
                title: "add the notes".to_owned(),
                author: "Ada".to_owned(),
                authored_at: nine(),
            }],
            patch: "diff --git a/NOTES.md b/NOTES.md\nnew file mode 100644\n--- /dev/null\n+++ b/NOTES.md\n@@ -0,0 +1,2 @@\n+notes\n+and more\n"
                .to_owned(),
        },
    }
}

/// Follows the daemon that listens on `socket`, and tries again at once.
fn at_once(socket: &Path) -> FollowConfiguration {
    FollowConfiguration {
        first_wait: Duration::from_millis(1),
        longest_wait: Duration::from_millis(1),
        ..FollowConfiguration::new(socket)
    }
}

/// The same, for which a daemon hangs that says nothing for a moment: the one of a test pings every 15 seconds.
fn soon_silent(socket: &Path) -> FollowConfiguration {
    FollowConfiguration {
        silence_limit: Duration::from_millis(500),
        ..at_once(socket)
    }
}

/// The state of a window with the tasks that reach review for it, joined as the window joins them.
struct App {
    hq: Hq,
    effects: Effects,
    inputs: UnboundedReceiver<Arrived>,
}

impl App {
    /// An app whose window just opened, for the daemon that listens on `socket`. It tries again at once.
    fn open(socket: &Path) -> Self {
        Self::follow(at_once(socket))
    }

    fn follow(configuration: FollowConfiguration) -> Self {
        let (effects, inputs) = follow::start(configuration).unwrap();
        let mut app = Self {
            hq: Hq::new(),
            effects,
            inputs,
        };
        app.take(Input::WindowOpened, nine());
        app
    }

    fn take(&mut self, input: Input, at: Timestamp) {
        for effect in self.hq.handle(input, at) {
            self.effects.run(effect);
        }
    }

    /// Takes what the tasks bring until the window shows what `shown` waits for, and returns that view.
    async fn until(&mut self, shown: impl Fn(&View<'_>) -> bool) -> View<'_> {
        let waiting = async {
            while !shown(&self.hq.view()) {
                let arrived = self.inputs.next().await.expect("the tasks run");
                self.take(arrived.input, arrived.at);
            }
        };
        tokio::time::timeout(PATIENCE, waiting)
            .await
            .expect("the window shows what the test waits for");
        self.hq.view()
    }
}

fn titles<'a>(view: &View<'a>) -> Vec<&'a str> {
    view.inbox
        .groups
        .iter()
        .flat_map(|group| group.tiles())
        .map(|row| row.title.as_str())
        .collect()
}

fn selected<'a>(view: &View<'a>) -> Option<&'a str> {
    view.inbox
        .groups
        .iter()
        .flat_map(|group| group.tiles())
        .find(|row| row.selected)
        .map(|row| row.title.as_str())
}

#[tokio::test]
async fn the_app_says_that_no_daemon_answers_and_goes_live_when_one_starts() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let mut app = App::open(&socket);

    let view = app
        .until(|view| view.connection == Connection::NoDaemon)
        .await;
    assert_eq!(titles(&view), [] as [&str; 0]);

    let rows = MemoryRows::new(stated(vec![row("one")]));
    let server = serve(&socket, FIRST_RUN, &rows, &MemoryFeed::silent(forge()));
    let view = app.until(|view| titles(view) == ["one"]).await;
    assert_eq!(view.connection, Connection::Live);
    assert_eq!(selected(&view), Some("one"));

    server.stop().await;
}

#[tokio::test]
async fn a_daemon_that_says_nothing_with_its_socket_open_is_not_live_and_is_followed_again() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let rows = MemoryRows::new(stated(vec![row("one")]));
    let server = serve(&socket, FIRST_RUN, &rows, &MemoryFeed::silent(forge()));
    let mut app = App::follow(soon_silent(&socket));
    app.until(|view| view.connection == Connection::Live).await;

    let view = app.until(|view| view.connection != Connection::Live).await;
    assert_eq!(titles(&view), ["one"], "it keeps what it held");
    app.until(|view| view.connection == Connection::Live).await;
    server.stop().await;
}

#[tokio::test]
async fn the_app_shows_each_change_that_the_stream_brings() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let rows = MemoryRows::new(stated(vec![row("one")]));
    let server = serve(&socket, FIRST_RUN, &rows, &MemoryFeed::silent(forge()));
    let mut app = App::open(&socket);
    app.until(|view| titles(view) == ["one"]).await;

    rows.state(stated(vec![row("one"), row("two")]));

    let view = app.until(|view| titles(view) == ["one", "two"]).await;
    assert_eq!(view.connection, Connection::Live);
    server.stop().await;
}

/// How current the forge of the inbox is, when the window names it: over an inbox with a row, one that is current is
/// not named.
fn forge_named<'a>(view: &View<'a>) -> Option<&'a SourceStatus> {
    let forge = forge().to_string();
    let mut sources = view.inbox.sources.iter();
    sources
        .find(|source| source.id == forge)
        .map(|source| &source.status)
}

#[tokio::test]
async fn a_window_that_comes_to_the_front_makes_review_ask_its_forge_again() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let rows = MemoryRows::new(stated(vec![row_on_the_branch("one")]));
    let feed = MemoryFeed::new(forge(), [pull_request()]);
    let server = serve(&socket, FIRST_RUN, &rows, &feed);
    let mut app = App::open(&socket);
    let shows_the_pull_request = |view: &View| {
        let mut tiles = view.inbox.groups.iter().flat_map(|it| it.tiles());
        let number = tiles.find_map(|tile| tile.lines.first()?.number.clone());
        number == Some(format!("#{NUMBER}"))
    };
    app.until(|view| shows_the_pull_request(view) && forge_named(view).is_none())
        .await;
    // The forge is asked once more when the change of the selected row is looked at. From then on only the window has
    // it asked, so nothing else can answer after it failed.
    until_the_forge_looks_at(&feed, 1).await;
    feed.fail(FeedError::Unreachable {
        reason: "the network is down".to_owned(),
    });
    app.until(|view| matches!(forge_named(view), Some(SourceStatus::Old { .. })))
        .await;

    app.take(Input::WindowActivated, nine());

    app.until(|view| shows_the_pull_request(view) && forge_named(view).is_none())
        .await;
    server.stop().await;
}

#[tokio::test]
async fn the_app_keeps_its_inbox_and_its_selection_while_the_daemon_is_gone_and_follows_the_next_one()
 {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let rows = MemoryRows::new(stated(vec![row("one"), row("two")]));
    let server = serve(&socket, FIRST_RUN, &rows, &MemoryFeed::silent(forge()));
    let mut app = App::open(&socket);
    app.until(|view| titles(view) == ["one", "two"]).await;
    app.take(
        Input::Command(Command::Inbox(InboxCommand::NextRow)),
        nine(),
    );

    server.stop().await;
    std::fs::remove_file(&socket).unwrap();

    let view = app
        .until(|view| view.connection == Connection::NoDaemon)
        .await;
    assert_eq!(titles(&view), ["one", "two"]);
    assert_eq!(selected(&view), Some("two"));

    let rows = MemoryRows::new(stated(vec![row("zero"), row("one"), row("two")]));
    let server = serve(&socket, SECOND_RUN, &rows, &MemoryFeed::silent(forge()));

    // Items of which nothing is known are listed by their title.
    let view = app
        .until(|view| titles(view) == ["one", "two", "zero"])
        .await;
    assert_eq!(view.connection, Connection::Live);
    assert_eq!(selected(&view), Some("two"));
    server.stop().await;
}

#[tokio::test]
async fn the_app_says_so_when_the_daemon_does_not_serve_review() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let plane = ControlPlane::new(ControlServerConfiguration::default());
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let mut app = App::open(&socket);

    app.until(|view| view.connection == Connection::NotServed)
        .await;

    server.stop().await;
}

/// Waits until the forge was told to look at `pull_requests` pull requests.
/// Nothing tells the app when review hears that a stream ended, so the test looks at the forge itself.
async fn until_the_forge_looks_at(feed: &MemoryFeed, pull_requests: usize) {
    let looked = async {
        while feed.looked_at().len() != pull_requests {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    tokio::time::timeout(PATIENCE, looked)
        .await
        .expect("the forge is told in time");
}

#[tokio::test]
async fn the_app_follows_the_change_of_the_selected_row_and_lets_go_of_it_when_the_selection_leaves()
 {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let rows = MemoryRows::new(stated(vec![row_on_the_branch("one"), row("two")]));
    let feed = MemoryFeed::new(forge(), [pull_request()]);
    let clones = MemoryClones::new([held_head()]);
    let server = serve_with_clones(&socket, FIRST_RUN, &rows, &feed, &clones);
    let mut app = App::open(&socket);

    // The first row is selected when the inbox arrives, and its change is followed without a word of the app.
    let view = app
        .until(|view| matches!(view.change, ChangeView::Files(_)))
        .await;

    let ChangeView::Files(files) = view.change else {
        unreachable!();
    };
    assert_eq!((files.count, files.added, files.removed), (1, 2, 0));
    assert_eq!(
        files.code.file().map(|diff| diff.head.path.as_str()),
        Some("NOTES.md")
    );
    let streams: Vec<Connection> = view.streams.iter().map(|(_, it)| *it).collect();
    assert_eq!(streams, [Connection::Live]);
    assert_eq!(selected(&view), Some("one"));
    until_the_forge_looks_at(&feed, 1).await;

    // The selection leaves the row: its stream ends, which is how review hears that nobody looks.
    app.take(
        Input::Command(Command::Inbox(InboxCommand::NextRow)),
        nine(),
    );
    assert_eq!(app.hq.view().change, &ChangeView::NoBranch);
    until_the_forge_looks_at(&feed, 0).await;

    // Back on the row, the app holds what the change held, and follows it again.
    app.take(
        Input::Command(Command::Inbox(InboxCommand::PreviousRow)),
        nine(),
    );
    assert!(matches!(app.hq.view().change, ChangeView::Files(_)));
    until_the_forge_looks_at(&feed, 1).await;
    server.stop().await;
}

#[tokio::test]
async fn the_app_says_why_the_selected_row_has_no_files_to_show() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let rows = MemoryRows::new(stated(vec![row_on_the_branch("one")]));
    let feed = MemoryFeed::new(forge(), []);
    let server = serve(&socket, FIRST_RUN, &rows, &feed);
    let mut app = App::open(&socket);

    // No forge delivered a pull request of the branch.
    app.until(|view| view.change == &ChangeView::NoPullRequest)
        .await;

    // Its forge delivers one, and the clones hold nothing and have nothing to fetch from.
    feed.set([pull_request()]);
    let unreachable = ChangeView::Unavailable(FetchFailure::Unreachable);
    app.until(|view| view.change == &unreachable).await;
    server.stop().await;
}

#[tokio::test]
async fn a_file_that_i_open_whole_is_read_in_the_clone_of_review() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let rows = MemoryRows::new(stated(vec![row_on_the_branch("one")]));
    let feed = MemoryFeed::new(forge(), [pull_request()]);
    let patch = "diff --git a/NOTES.md b/NOTES.md\n--- a/NOTES.md\n+++ b/NOTES.md\n@@ -2 +2 @@\n-old\n+new\n";
    let mut head = held_head();
    head.diff.patch = patch.to_owned();
    let clones = MemoryClones::new([head]);
    let commit = pull_request().head_commit;
    let text = FileAtHead::Text("first\nnew\nlast\n".to_owned());
    clones.hold_file(&widgets(), &commit, "NOTES.md", text);
    let server = serve_with_clones(&socket, FIRST_RUN, &rows, &feed, &clones);
    let mut app = App::open(&socket);
    app.until(|view| matches!(view.change, ChangeView::Files(_)))
        .await;

    let whole = Command::Change(ChangeCommand::ToggleWhole);
    app.take(Input::Command(whole), nine());

    let is_whole = |view: &View| match view.change {
        ChangeView::Files(files) => {
            let diff = files.code.file().expect("one file");
            diff.head.extent == Extent::Whole && diff.lines().flatten().count() == 4
        }
        _ => false,
    };
    app.until(is_whole).await;
    server.stop().await;
}

#[tokio::test]
async fn after_i_have_seen_a_change_only_what_a_push_made_new_is_listed_and_a_viewed_file_stays_so()
{
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let rows = MemoryRows::new(stated(vec![row_on_the_branch("one")]));
    let feed = MemoryFeed::new(forge(), [pull_request()]);
    let pushed = CommitId::new(&"2".repeat(40)).unwrap();
    // As git writes it: the names of the contents say that both heads are compared with the same base.
    let mode = "new file mode 100644\n";
    let mut seen = held_head();
    let named = format!("{mode}index 0000000..1234567\n");
    seen.diff.patch = seen.diff.patch.replace(mode, &named);
    let mut next = seen.clone();
    next.range.head = pushed.clone();
    next.diff.commits.push(Commit {
        id: pushed.clone(),
        ..next.diff.commits[0].clone()
    });
    let more = seen.diff.patch.replace("NOTES.md", "MORE.md");
    next.diff.patch.push_str(&more);
    let clones = MemoryClones::new([seen, next]);
    let server = serve_with_clones(&socket, FIRST_RUN, &rows, &feed, &clones);
    let mut app = App::open(&socket);
    let marks = |view: &View| view.side.marks.clone();
    app.until(|view| marks(view).is_some()).await;

    let viewed = Command::Change(ChangeCommand::ToggleViewed);
    app.take(Input::Command(viewed), nine());
    app.until(|view| marks(view).is_some_and(|it| it.viewed == 1))
        .await;
    let seen = Command::Change(ChangeCommand::MarkSeen);
    app.take(Input::Command(seen), nine());
    let nothing_new = Some(MarksNote::NothingNew);
    app.until(|view| marks(view).is_some_and(|it| it.note == nothing_new))
        .await;

    feed.set([PullRequestSummary {
        head_commit: pushed,
        ..pull_request()
    }]);
    let view = app
        .until(|view| marks(view).is_some_and(|it| it.new == Some(1)))
        .await;

    let marks = marks(&view).expect("files that changed");
    assert_eq!((marks.viewed, marks.files), (1, 2));
    assert_eq!(marks.shows, Shows::All, "I am at a file that is not new");

    let new = ChangeCommand::Show { shows: Shows::New };
    app.take(Input::Command(Command::Change(new)), nine());
    let ChangeView::Files(files) = app.hq.view().change else {
        panic!("the files of the change");
    };
    let [TreeRow::File(only)] = &files.tree.rows[..] else {
        panic!("one file is listed, and not {:?}", files.tree.rows);
    };
    assert_eq!(only.path.as_str(), "MORE.md");

    // The push made a commit new as well, which the card of the change counts.
    let is_unread = |view: &View| {
        let groups = view.inbox.groups.iter();
        let mut tiles = groups.flat_map(|group| group.tiles());
        tiles.any(|tile| tile.dot.is_some())
    };
    app.until(is_unread).await;
    let seen = Command::Change(ChangeCommand::MarkSeen);
    app.take(Input::Command(seen), nine());
    app.until(|view| !is_unread(view)).await;
    server.stop().await;
}

#[tokio::test]
async fn a_window_that_is_late_with_an_earlier_head_leaves_what_i_read_since() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let earlier = held_head();
    let mut later = earlier.clone();
    later.range.head = CommitId::new(&"2".repeat(40)).unwrap();
    later.diff.commits.push(Commit {
        id: later.range.head.clone(),
        ..earlier.diff.commits[0].clone()
    });
    let heads = [&earlier, &later].map(|it| it.range.head.to_string());
    let rows = MemoryRows::new(stated(vec![row_on_the_branch("one")]));
    let pushed = PullRequestSummary {
        head_commit: later.range.head.clone(),
        ..pull_request()
    };
    let feed = MemoryFeed::new(forge(), [pushed]);
    let clones = MemoryClones::new([earlier, later]);
    let review = review_over(FIRST_RUN, &rows, &feed, &clones);
    let (answered, mut marks) = tokio::sync::mpsc::unbounded_channel();
    let operations = TellsOfReadMarks {
        review: review.clone(),
        answered,
    };
    let server = serve_review(&socket, operations, &review);
    let change = ChangeRef {
        repository: widgets(),
        branch: BRANCH.to_owned(),
    };
    let mut app = App::open(&socket);
    app.until(|view| view.connection == Connection::Live).await;

    let [earlier, later] = heads;
    for head in [&later, &earlier] {
        let read = Effect::MarkRead {
            change: change.clone(),
            head: head.clone(),
        };
        app.effects.run(read);
        let answered = tokio::time::timeout(PATIENCE, marks.recv()).await;
        answered.expect("review answers").expect("it runs");
    }

    let client =
        ReviewClient::new(ControlClient::new(ControlClientConfiguration::new(&socket)).unwrap());
    let nowhere = MarkRead {
        repository: change.repository,
        branch: change.branch,
        head: later.clone(),
        moves: MarkMoves::Forward,
    };
    let marked = client.mark_read(nowhere).await.unwrap().unwrap();
    assert_eq!(marked.was, Some(later), "it did not go back");
    server.stop().await;
}

const GADGETS: &str = "example.com/acme/gadgets";

/// The workspace `links` of `widgets` and `gadgets`, each on the branch [`BRANCH`] in a row of its own.
fn workspace_of_two() -> Vec<StatedRow> {
    let workspace = StatedRow {
        full_title: Some("acme/links".to_owned()),
        ..row("links")
    };
    let repository = |name: &str, repository: &str| StatedRow {
        parent: Some(workspace.id.clone()),
        full_title: Some(format!("acme/links/{name}")),
        attachments: vec![Attachment::Branch {
            change: ChangeId {
                repository: repository.parse().unwrap(),
                branch: BranchName::new(BRANCH).unwrap(),
            },
            base: None,
        }],
        ..row(name)
    };
    let (widgets, gadgets) = (
        repository("widgets", WIDGETS),
        repository("gadgets", GADGETS),
    );
    vec![workspace, widgets, gadgets]
}

#[tokio::test]
async fn the_app_follows_every_repository_of_a_workspace_at_once_and_lets_go_of_them_together() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let gadgets: Repository = GADGETS.parse().unwrap();
    let in_gadgets = |pull_request: PullRequestSummary| PullRequestSummary {
        repository: gadgets.clone(),
        ..pull_request
    };
    let in_the_clone_of_gadgets = MemoryHead {
        repository: gadgets.clone(),
        ..held_head()
    };
    let mut stated_rows = workspace_of_two();
    stated_rows.push(row("then"));
    let rows = MemoryRows::new(stated(stated_rows));
    let feed = MemoryFeed::new(forge(), [pull_request(), in_gadgets(pull_request())]);
    let clones = MemoryClones::new([held_head(), in_the_clone_of_gadgets]);
    let server = serve_with_clones(&socket, FIRST_RUN, &rows, &feed, &clones);
    let mut app = App::open(&socket);

    // Every stream brings the files of its own repository, and is live.
    let has_both = |view: &View<'_>| match view.change {
        ChangeView::Files(files) => files.count == 2,
        _ => false,
    };
    let view = app
        .until(|view| {
            let is_live = |(_, stream): &(_, Connection)| *stream == Connection::Live;
            has_both(view) && view.streams.len() == 2 && view.streams.iter().all(is_live)
        })
        .await;
    assert_eq!(selected(&view), Some("links"));
    until_the_forge_looks_at(&feed, 2).await;

    // Another repository of the same workspace opens no stream again.
    let next = Command::Inbox(InboxCommand::NextRepository);
    app.take(Input::Command(next), nine());
    assert!(has_both(&app.hq.view()));
    let still_live = app
        .hq
        .view()
        .streams
        .iter()
        .all(|(_, it)| *it == Connection::Live);
    assert!(still_live, "no stream started again");

    let away = Command::Inbox(InboxCommand::NextRow);
    app.take(Input::Command(away), nine());
    until_the_forge_looks_at(&feed, 0).await;
    server.stop().await;
}

/// What was done with the terminal of the session.
#[derive(Debug, PartialEq, Eq)]
enum Did {
    Attached(TerminalView),
    Resized(TerminalSize),
    Weighed(Sizing),
    LetGo,
    Started,
    AskedToStart(StartSession),
    AskedToStartAgent(StartSessionWithAgent),
    AskedToEnd(SessionId),
}

/// The one session of a test, whose terminal says again what is typed there until that is `exit`. It tells the test what
/// is done with it. A clone is the same one, as a session is for the daemon after this one.
#[derive(Clone)]
struct Echoing {
    runs: Arc<AtomicBool>,
    /// For how long it cannot be shown, for each of the next times that somebody attaches to it.
    not_shown: Arc<Mutex<VecDeque<Lasts>>>,
    did: tokio::sync::mpsc::UnboundedSender<Did>,
}

impl Echoing {
    /// One whose terminal runs, and what is done with it.
    fn start() -> (Self, tokio::sync::mpsc::UnboundedReceiver<Did>) {
        let (did, told) = tokio::sync::mpsc::unbounded_channel();
        let runs = Arc::new(AtomicBool::new(true));
        let not_shown = Arc::default();
        (
            Self {
                runs,
                not_shown,
                did,
            },
            told,
        )
    }

    fn is_not_shown(&self, for_each: impl IntoIterator<Item = Lasts>) {
        self.not_shown.lock().unwrap().extend(for_each);
    }

    fn tell(&self, did: Did) {
        // A test that is over hears nothing more.
        let _ = self.did.send(did);
    }
}

/// The terminal of [`Echoing`] as one client is attached to it.
struct Echo {
    session: Echoing,
    drawn: Mutex<VecDeque<Output<TerminalEnd>>>,
    draws: Notify,
}

impl Echo {
    fn draw(&self, output: Output<TerminalEnd>) {
        self.drawn.lock().unwrap().push_back(output);
        self.draws.notify_one();
    }
}

impl Drop for Echo {
    fn drop(&mut self) {
        self.session.tell(Did::LetGo);
    }
}

impl AttachedTerminal for Echo {
    async fn next(&self) -> Output<TerminalEnd> {
        loop {
            let drawn = self.drawn.lock().unwrap().pop_front();
            match drawn {
                Some(output) => return output,
                None => self.draws.notified().await,
            }
        }
    }

    async fn type_bytes(&self, bytes: Vec<u8>) {
        if bytes == b"exit" {
            self.session.runs.store(false, Ordering::SeqCst);
            self.draw(Output::Ended(TerminalEnd::SessionEnded));
        } else {
            self.draw(Output::Bytes(bytes));
        }
    }

    async fn resize(&self, size: TerminalSize) {
        self.session.tell(Did::Resized(size));
    }

    async fn set_sizing(&self, sizing: Sizing) {
        self.session.tell(Did::Weighed(sizing));
    }
}

/// Sessions that open each one they are asked to, and tell the test which.
struct Opening {
    opened: tokio::sync::mpsc::UnboundedSender<OpenTerminal>,
    seen: komrade_sessions_server::SessionsSeen,
    session: Echoing,
    /// The rows that say which sessions there are, for sessions that start and end. The first one does not end.
    rows: Option<MemoryRows>,
}

const TMUX_HANGS: &str = "tmux did not answer within 5 seconds";

/// The session that [`Opening`] starts.
const ANOTHER: &str = "b2c3d4e5";

/// What the rows of [`Opening`] say `seconds` after the first time, while these sessions are there.
fn stated_with(sessions: &[&str], seconds: i64) -> RowsStated {
    let attached = |id: &&str| Attachment::Session {
        id: SessionId::from(*id),
        name: match *id {
            ANOTHER => "widgets/one-2".to_owned(),
            _ => "widgets/one".to_owned(),
        },
    };
    let path = "/work/one".into();
    let worktree = Attachment::Worktree { path };
    let sessions = sessions.iter().map(attached);
    let row = StatedRow {
        attachments: [worktree].into_iter().chain(sessions).collect(),
        ..row("one")
    };
    RowsStated {
        as_of: nine() + chrono::TimeDelta::seconds(seconds),
        ..stated(vec![row])
    }
}

impl SessionsContext for Opening {
    type Attached = Echo;

    async fn attach(
        &self,
        id: SessionId,
        view: TerminalView,
    ) -> Result<Echo, AttachError<TerminalEnd>> {
        if self.seen.sessions.iter().all(|session| session.id != id) {
            return Err(AttachError::UnknownSubject);
        }
        if !self.session.runs.load(Ordering::SeqCst) {
            let end = TerminalEnd::SessionEnded;
            return Err(AttachError::Ended { end });
        }
        self.session.tell(Did::Attached(view));
        if let Some(lasts) = self.session.not_shown.lock().unwrap().pop_front() {
            let reason = TMUX_HANGS.to_owned();
            let end = TerminalEnd::NotShown { reason, lasts };
            return Err(AttachError::Ended { end });
        }
        Ok(Echo {
            session: self.session.clone(),
            drawn: Mutex::new(VecDeque::from([Output::Bytes(b"$ ".to_vec())])),
            draws: Notify::new(),
        })
    }

    async fn list(
        &self,
    ) -> Result<komrade_sessions_server::SessionsSeen, komrade_sessions_server::ListSessionsError>
    {
        Ok(self.seen.clone())
    }

    async fn addresses(
        &self,
    ) -> Result<komrade_sessions_server::SessionAddresses, komrade_sessions_server::ListSessionsError>
    {
        Ok(komrade_sessions_server::SessionAddresses::default())
    }

    async fn start(
        &self,
        _: AskedBy,
        start: StartSession,
    ) -> Result<komrade_sessions_client::Session, komrade_sessions_client::StartSessionError> {
        self.session.tell(Did::AskedToStart(start));
        if let Some(rows) = &self.rows {
            rows.state(stated_with(&["a1b2c3d4", ANOTHER], 1));
            return Ok(komrade_sessions_client::Session {
                id: SessionId::from(ANOTHER),
                ..self.seen.sessions[0].clone()
            });
        }
        Err(komrade_sessions_client::StartSessionError::NotStarted {
            reason: "these sessions are only opened".to_owned(),
        })
    }

    /// The session starts, and its agent never does.
    async fn start_with_agent(
        &self,
        _: AskedBy,
        start: StartSessionWithAgent,
    ) -> Result<komrade_sessions_client::Session, komrade_sessions_client::StartSessionError> {
        self.session.tell(Did::AskedToStartAgent(start));
        let Some(rows) = &self.rows else {
            return Err(komrade_sessions_client::StartSessionError::NotStarted {
                reason: "these sessions are only opened".to_owned(),
            });
        };
        rows.state(stated_with(&["a1b2c3d4", ANOTHER], 1));
        Err(
            komrade_sessions_client::StartSessionError::AgentNotStarted {
                id: SessionId::from(ANOTHER),
                reason: "`claude` is not on the PATH".to_owned(),
            },
        )
    }

    async fn rename(
        &self,
        _: komrade_sessions_client::RenameSession,
    ) -> Result<komrade_sessions_client::Session, komrade_sessions_client::RenameSessionError> {
        Err(komrade_sessions_client::RenameSessionError::UnknownSession)
    }

    async fn set_main(
        &self,
        _: SessionId,
    ) -> Result<komrade_sessions_client::Session, komrade_sessions_client::SetMainSessionError>
    {
        Err(komrade_sessions_client::SetMainSessionError::UnknownSession)
    }

    async fn end(
        &self,
        _: AskedBy,
        end: EndSession,
    ) -> Result<komrade_sessions_client::Session, EndSessionError> {
        self.session.tell(Did::AskedToEnd(end.id.clone()));
        let first = &self.seen.sessions[0];
        if end.id == first.id {
            let reason = "the disk is full".to_owned();
            return Err(EndSessionError::NotEnded { reason });
        }
        let rows = self.rows.as_ref().ok_or(EndSessionError::UnknownSession)?;
        rows.state(stated_with(&["a1b2c3d4"], 2));
        Ok(first.clone())
    }

    async fn prune(
        &self,
        _: AskedBy,
        _: Vec<komrade_kernel::SessionId>,
    ) -> Result<komrade_sessions_client::Pruned, komrade_sessions_client::PruneSessionsError> {
        Ok(komrade_sessions_client::Pruned {
            sessions: Vec::new(),
        })
    }

    async fn start_terminal(
        &self,
        _: komrade_kernel::SessionId,
    ) -> Result<komrade_sessions_client::StartedTerminal, komrade_sessions_client::StartTerminalError>
    {
        self.session.runs.store(true, Ordering::SeqCst);
        self.session.tell(Did::Started);
        Ok(komrade_sessions_client::StartedTerminal {
            outcome: komrade_sessions_client::TerminalOutcome::Started,
            session: self.seen.sessions[0].clone(),
        })
    }

    async fn start_shell(
        &self,
        _: std::path::PathBuf,
    ) -> Result<komrade_sessions_client::StartedShell, komrade_sessions_client::StartShellError>
    {
        Err(komrade_sessions_client::StartShellError::NotStarted {
            reason: "no tmux".to_owned(),
        })
    }

    async fn what_runs(
        &self,
        id: komrade_kernel::SessionId,
    ) -> Result<komrade_sessions_client::Running, komrade_sessions_client::WhatRunsError> {
        match id.as_str() {
            ANOTHER => Ok(komrade_sessions_client::Running::Nothing),
            _ => Ok(komrade_sessions_client::Running::AProgram),
        }
    }

    async fn read_terminal(
        &self,
        _: komrade_sessions_client::TerminalName,
    ) -> Result<komrade_sessions_client::Screen, komrade_sessions_client::ReadTerminalError> {
        Err(komrade_sessions_client::ReadTerminalError::UnknownTerminal)
    }

    async fn state_places(
        &self,
        _: BTreeMap<std::path::PathBuf, komrade_sessions_client::Place>,
    ) -> Result<(), komrade_sessions_server::KeepPlacesError> {
        Ok(())
    }

    async fn enroll(
        &self,
        _: komrade_kernel::WorkspaceAddress,
        _: &std::path::Path,
    ) -> Result<(), komrade_sessions_server::KeepPlacesError> {
        Ok(())
    }

    async fn keep_places(&self) -> Result<(), komrade_sessions_server::KeepPlacesError> {
        Ok(())
    }

    async fn sessions_of(
        &self,
        _: &komrade_kernel::WorkspaceAddress,
        _: BTreeMap<std::path::PathBuf, komrade_sessions_client::Place>,
    ) -> Result<
        Vec<komrade_sessions_server::SessionOfWorkspace>,
        komrade_sessions_server::ListSessionsError,
    > {
        Ok(Vec::new())
    }

    async fn end_all_of(
        &self,
        _: AskedBy,
        _: komrade_kernel::WorkspaceAddress,
        _: BTreeMap<std::path::PathBuf, komrade_sessions_client::Place>,
        _: Vec<std::path::PathBuf>,
        _: komrade_sessions_server::WhileWorking,
        _: Option<komrade_sessions_client::Caller>,
    ) -> Result<(), komrade_sessions_server::EndAllError> {
        Ok(())
    }

    async fn open(&self, open: OpenTerminal) -> Result<Opened, OpenTerminalError> {
        let _ = self.opened.send(open);
        Ok(Opened::Shown)
    }
}

/// Serves a row with `session` in it on `socket`, as the run `run` of a daemon, and tells `opened` when it is asked to
/// open that in my terminal.
fn serve_a_session(
    socket: &Path,
    run: u64,
    session: Echoing,
    opened: tokio::sync::mpsc::UnboundedSender<OpenTerminal>,
) -> ControlServer {
    serve_sessions(socket, run, &["a1b2c3d4"], session, opened)
}

/// Serves a row with `ids` in it, each of which is as `session` is.
fn serve_sessions(
    socket: &Path,
    run: u64,
    ids: &[&str],
    session: Echoing,
    opened: tokio::sync::mpsc::UnboundedSender<OpenTerminal>,
) -> ControlServer {
    let rows = MemoryRows::new(stated_with(ids, 0));
    let memory = Memory {
        row_sources: BTreeMap::from([(SourceId::new("rows"), Titled::new("Rows", rows.clone()))]),
        forges: BTreeMap::new(),
        clones: MemoryClones::default(),
        stores: MemoryStores::new(),
    };
    let run = RunId::from_random_bits(run);
    let (review, _events) = ReviewServer::start(memory, run, LONGEST_MESSAGE);
    let seen = komrade_sessions_server::SessionsSeen {
        sessions: ids
            .iter()
            .map(|id| komrade_sessions_client::Session {
                id: SessionId::from(*id),
                place: komrade_sessions_client::Place::Free,
                name: "widgets/one".to_owned(),
                terminal: "widgets/one".to_owned(),
                state: komrade_sessions_client::TerminalState::Live,
                directory: "/work/one".into(),
                branch: None,
                prompt: Some("Why the form fails".to_owned()),
                started_at: nine(),
                agent: None,
                conversation: None,
                role: komrade_sessions_client::SessionRole::Other,
            })
            .collect(),
        ..komrade_sessions_server::SessionsSeen::default()
    };
    let context = Opening {
        opened,
        seen,
        session,
        rows: Some(rows),
    };
    let sessions = SessionsServer::new(context, run);
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    plane.prove_with(NoAgentAsks);
    plane.mount(review.clone()).unwrap();
    plane.mount_subject(review.inboxes()).unwrap();
    plane.mount(sessions.clone()).unwrap();
    plane.mount_byte_subject(sessions).unwrap();
    ControlServer::start(plane, UnixListener::bind(socket).unwrap())
}

#[tokio::test]
async fn a_row_says_what_its_session_is_about_and_the_daemon_opens_it_in_my_terminal() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (opened, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let (session, _did) = Echoing::start();
    let server = serve_a_session(&socket, FIRST_RUN, session, opened);
    let mut app = App::open(&socket);
    let named = |view: &View| {
        let front = view.tabs.mine()?.tabs.first();
        front.map(|tab| tab.name.to_owned())
    };
    let view = app.until(|view| named(view).is_some()).await;
    assert_eq!(named(&view).as_deref(), Some("widgets/one"));
    // What the session is about comes from the stream of the sessions.
    let is_said = |view: &View| {
        let mut tiles = view.inbox.groups.iter().flat_map(|it| it.tiles());
        tiles.any(|tile| {
            let about = tile.sessions.first().and_then(|it| it.about.as_deref());
            about == Some("Why the form fails")
        })
    };
    app.until(is_said).await;

    let open = ShellCommand::Tabs(TabCommand::OpenInMyTerminal);
    app.take(Input::Command(Command::Shell(open)), nine());

    let open = tokio::time::timeout(PATIENCE, asked.recv())
        .await
        .expect("the daemon is asked to open a session");
    let in_the_client_i_used_last = OpenTerminal {
        of: TerminalOf::Session {
            id: SessionId::from("a1b2c3d4"),
        },
        client: None,
    };
    assert_eq!(open, Some(in_the_client_i_used_last));
    server.stop().await;
}

#[tokio::test]
async fn a_shell_starts_in_front_and_a_session_that_does_not_end_comes_back_with_why() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (opened, _asked) = tokio::sync::mpsc::unbounded_channel();
    let (session, mut did) = Echoing::start();
    let server = serve_a_session(&socket, FIRST_RUN, session, opened);
    let mut app = App::open(&socket);
    let is_in_front = |id: &str| {
        let tab = Tab::Session(SessionId::from(id));
        move |view: &View| view.tabs.front() == Some(&tab)
    };
    app.until(is_in_front("a1b2c3d4")).await;
    let run = |app: &mut App, command: ShellCommand| {
        app.take(Input::Command(Command::Shell(command)), nine());
    };

    run(
        &mut app,
        ShellCommand::Tabs(TabCommand::Start(NewSession::Shell)),
    );
    app.until(is_in_front(ANOTHER)).await;
    assert_eq!(app.hq.focus(), Focus::Session);
    let start = StartSession {
        directory: "/work/one".into(),
        place: None,
        name: None,
        prompt: None,
        command: None,
    };
    assert_eq!(next(&mut did).await, Did::AskedToStart(start));

    let end = |app: &mut App| {
        run(app, ShellCommand::AskToEnd);
        let command = app.hq.command_for("enter").expect("the key runs a command");
        app.take(Input::Command(command), nine());
    };
    end(&mut app);
    assert!(is_in_front("a1b2c3d4")(&app.hq.view()));
    assert_eq!(
        next(&mut did).await,
        Did::AskedToEnd(SessionId::from(ANOTHER))
    );
    let has_ended = |view: &View| view.tabs.open.is_some_and(|open| open.sessions.len() == 1);
    app.until(has_ended).await;

    end(&mut app);
    assert_eq!(app.hq.view().tabs.front(), None);
    let view = app.until(|view| !view.toasts.is_empty()).await;
    let toast = &view.toasts[0].toast;
    assert!(toast.title.ends_with(" did not end"), "{}", toast.title);
    assert!(
        toast.reason.contains("the disk is full"),
        "{}",
        toast.reason
    );
    assert!(is_in_front("a1b2c3d4")(&view), "it is the only one");
    server.stop().await;
}

#[tokio::test]
async fn an_agent_that_does_not_start_leaves_its_session_in_front_with_why_in_a_toast() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (opened, _asked) = tokio::sync::mpsc::unbounded_channel();
    let (session, mut did) = Echoing::start();
    let server = serve_a_session(&socket, FIRST_RUN, session, opened);
    let mut app = App::open(&socket);
    app.until(|view| view.tabs.front().is_some()).await;

    let start = ShellCommand::Tabs(TabCommand::Start(NewSession::Claude));
    app.take(Input::Command(Command::Shell(start)), nine());
    let another = Tab::Session(SessionId::from(ANOTHER));
    let is_said = |view: &View| view.tabs.front() == Some(&another) && !view.toasts.is_empty();
    let view = app.until(is_said).await;
    let toast = &view.toasts[0].toast;
    assert!(toast.title.starts_with("Claude did not start in "));
    assert!(toast.reason.starts_with("`claude` is not on the PATH. "));
    let start = StartSessionWithAgent {
        directory: "/work/one".into(),
        place: None,
        name: None,
        agent: AgentToStart {
            cli: AgentCli::Claude,
            model: None,
            message: None,
        },
    };
    assert_eq!(next(&mut did).await, Did::AskedToStartAgent(start));
    server.stop().await;
}

/// The next thing that is done with the terminal.
async fn next(did: &mut tokio::sync::mpsc::UnboundedReceiver<Did>) -> Did {
    tokio::time::timeout(PATIENCE, did.recv())
        .await
        .expect("something is done with the terminal")
        .expect("the test holds the session")
}

/// What the terminal that I am at has in its first row, and how it stands.
fn terminal(view: &View) -> Option<(String, Stand)> {
    let shown = view.terminals.mine()?;
    let first = shown.screen.rows.first()?;
    Some((first.text().trim_end().to_owned(), shown.stand.clone()))
}

fn shows(text: &str, stand: Stand) -> impl Fn(&View<'_>) -> bool {
    let shown = Some((text.to_owned(), stand));
    move |view| terminal(view) == shown
}

/// Has the window draw the terminal that I am at in this size.
fn resize(app: &mut App, columns: u16, rows: u16) -> TerminalSize {
    let size = komrade_hq_terminal::Size::new(columns, rows).unwrap();
    let session = app.hq.view().terminals.mine().map(|it| it.session.clone());
    let session = session.expect("I am at a session");
    let resized = TerminalInput::Resized { session, size };
    app.take(Input::Terminal(resized), nine());
    TerminalSize::new(columns, rows).unwrap()
}

/// Types `text` in the terminal that I am at.
fn types(app: &mut App, text: &str) {
    let text = text.to_owned();
    app.take(Input::Terminal(TerminalInput::Typed { text }), nine());
}

/// An app that is attached to the session of [`serve_a_session`], with the size it is drawn at.
async fn attached(
    socket: &Path,
    did: &mut tokio::sync::mpsc::UnboundedReceiver<Did>,
) -> (App, TerminalSize) {
    let mut app = App::open(socket);
    app.until(|view| view.tabs.front().is_some()).await;
    let size = resize(&mut app, 90, 30);
    // The window attaches once the session was in front for a moment. The inbox waits for one of its own, so the
    // earliest that the window waits for may not be that of the session.
    app.hq.wakes_at().expect("it waits for that moment");
    let after_it = chrono::Utc::now() + chrono::TimeDelta::seconds(1);
    app.take(Input::TimePassed, after_it);
    let sizing = Sizing::Fits;
    assert_eq!(
        next(did).await,
        Did::Attached(TerminalView { size, sizing })
    );
    app.until(shows("$", Stand::Live)).await;
    (app, size)
}

#[tokio::test]
async fn a_session_in_front_is_drawn_takes_what_i_type_and_is_let_go_of_with_its_tab() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (opened, _asked) = tokio::sync::mpsc::unbounded_channel();
    let (session, mut did) = Echoing::start();
    let server = serve_a_session(&socket, FIRST_RUN, session, opened);
    let (mut app, _) = attached(&socket, &mut did).await;

    types(&mut app, "hello");
    app.until(shows("$ hello", Stand::Live)).await;

    app.take(Input::WindowLeft, nine());
    assert_eq!(next(&mut did).await, Did::Weighed(Sizing::GivesWay));
    let size = resize(&mut app, 100, 40);
    assert_eq!(next(&mut did).await, Did::Resized(size));

    let is_komrades = |view: &View| {
        let open = view.tabs.open.expect("its workspace is open");
        open.sessions[0].started_by == komrade_hq_shell::StartedBy::Komrade
    };
    app.until(is_komrades).await;
    let close = app.hq.command_for("cmd-w").expect("⌘W runs a command");
    app.take(Input::Command(close), nine());
    // A program runs in it, so it is asked about.
    app.until(|view| view.session_menu.is_some()).await;
    let end = app.hq.command_for("enter").expect("the key runs a command");
    app.take(Input::Command(end), nine());
    assert_eq!(app.hq.view().tabs.front(), None);
    let done = [next(&mut did).await, next(&mut did).await];
    assert!(done.contains(&Did::LetGo), "{done:?}");
    let asked = Did::AskedToEnd(SessionId::from("a1b2c3d4"));
    assert!(done.contains(&asked), "{done:?}");
    server.stop().await;
}

/// What a terminal writes next. Other streams bring what they like meanwhile.
async fn batch(app: &mut App) -> Arrived {
    loop {
        let arrived = app.inputs.next().await.expect("the tasks run");
        if arrived.batch.is_some() {
            return arrived;
        }
    }
}

#[tokio::test]
async fn a_session_that_the_window_did_not_take_in_holds_back_none_in_another_pane() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (opened, _asked) = tokio::sync::mpsc::unbounded_channel();
    let (session, mut did) = Echoing::start();
    let both = ["a1b2c3d4", ANOTHER];
    let server = serve_sessions(&socket, FIRST_RUN, &both, session, opened);
    let (mut app, _) = attached(&socket, &mut did).await;
    let press = |app: &mut App, key: &str| {
        let command = app.hq.command_for(key).expect("the key runs a command");
        app.take(Input::Command(command), nine());
    };

    press(&mut app, "cmd-shift-right");
    press(&mut app, "alt-cmd-left");
    resize(&mut app, 40, 30);
    let at = app.hq.wakes_at().expect("it waits for the other one");
    app.take(Input::TimePassed, at);
    app.until(shows("$", Stand::Live)).await;

    press(&mut app, "alt-cmd-right");
    types(&mut app, "one");
    let held = tokio::time::timeout(PATIENCE, batch(&mut app)).await;
    let held = held.expect("the session writes");
    press(&mut app, "alt-cmd-left");
    types(&mut app, "two");
    app.until(shows("$ two", Stand::Live)).await;

    press(&mut app, "alt-cmd-right");
    app.take(held.input, held.at);
    drop(held.batch);
    app.until(shows("$ one", Stand::Live)).await;
    server.stop().await;
}

#[tokio::test]
async fn a_terminal_brings_its_next_batch_once_the_window_took_in_the_one_before() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (opened, _asked) = tokio::sync::mpsc::unbounded_channel();
    let (session, mut did) = Echoing::start();
    let server = serve_a_session(&socket, FIRST_RUN, session, opened);
    let (mut app, _) = attached(&socket, &mut did).await;

    types(&mut app, "one");
    let first = tokio::time::timeout(PATIENCE, batch(&mut app)).await;
    let first = first.expect("the session writes");
    types(&mut app, "two");
    let meanwhile = tokio::time::timeout(Duration::from_millis(100), batch(&mut app)).await;
    assert!(meanwhile.is_err(), "the window still holds the first one");
    // What I do does not wait for that.
    let size = resize(&mut app, 100, 40);
    assert_eq!(next(&mut did).await, Did::Resized(size));

    app.take(first.input, first.at);
    drop(first.batch);
    app.until(shows("$ onetwo", Stand::Live)).await;
    server.stop().await;
}

#[tokio::test]
async fn a_terminal_whose_stream_breaks_off_is_opened_again_as_it_was_last_drawn() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (opened, _asked) = tokio::sync::mpsc::unbounded_channel();
    let (session, mut did) = Echoing::start();
    let server = serve_a_session(&socket, FIRST_RUN, session.clone(), opened.clone());
    let (mut app, _) = attached(&socket, &mut did).await;
    types(&mut app, "before");
    app.until(shows("$ before", Stand::Live)).await;

    server.stop().await;
    std::fs::remove_file(&socket).unwrap();
    assert_eq!(next(&mut did).await, Did::LetGo);
    let is_lost = |view: &View| matches!(terminal(view), Some((_, Stand::Lost { .. })));
    let view = app.until(is_lost).await;
    let text = terminal(&view).map(|(text, _)| text);
    assert_eq!(text.as_deref(), Some("$ before"), "what was drawn stays");
    let size = resize(&mut app, 100, 40);
    app.take(Input::WindowLeft, nine());

    let server = serve_a_session(&socket, SECOND_RUN, session, opened);
    // A try that began before I made the window larger is told of that once it is open.
    let mut last = None;
    while last
        != Some(TerminalView {
            size,
            sizing: Sizing::GivesWay,
        })
    {
        last = match (next(&mut did).await, last) {
            (Did::Attached(view), _) => Some(view),
            (Did::Resized(size), Some(view)) => Some(TerminalView { size, ..view }),
            (Did::Weighed(sizing), Some(view)) => Some(TerminalView { sizing, ..view }),
            (other, _) => panic!("the terminal is opened again, and not {other:?}"),
        };
    }
    app.until(shows("$", Stand::Live)).await;
    server.stop().await;
}

/// An app at a session that cannot be shown for as long as each of `not_shown` says, how the window says that it stands
/// once that `is_over`, and how often it was attached to until then.
async fn at_a_session_that_is_not_shown(
    not_shown: impl IntoIterator<Item = Lasts>,
    is_over: impl Fn(&Stand) -> bool,
) -> (Stand, usize) {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (opened, _asked) = tokio::sync::mpsc::unbounded_channel();
    let (session, mut did) = Echoing::start();
    session.is_not_shown(not_shown);
    let server = serve_a_session(&socket, FIRST_RUN, session, opened);
    let mut app = App::open(&socket);
    app.until(|view| view.tabs.front().is_some()).await;
    resize(&mut app, 90, 30);
    let at = app.hq.wakes_at().expect("it waits for a moment");
    app.take(Input::TimePassed, at);

    let stands = |view: &View| view.terminals.mine().map(|it| it.stand.clone());
    let view = app.until(|view| stands(view).is_some_and(|it| is_over(&it)));
    let stand = stands(&view.await).expect("it is shown");
    let mut tries = 0;
    while let Ok(did) = did.try_recv() {
        tries += usize::from(matches!(did, Did::Attached(_)));
    }
    server.stop().await;
    (stand, tries)
}

#[tokio::test]
async fn a_terminal_that_cannot_be_attached_to_for_a_moment_is_tried_again_by_itself() {
    let is_live = |stand: &Stand| *stand == Stand::Live;
    let is_over = |stand: &Stand| matches!(stand, Stand::Ended(_));
    let twice = [Lasts::ForNow; 2];
    let shown = at_a_session_that_is_not_shown(twice, is_live).await;
    assert_eq!(shown, (Stand::Live, 3));

    let reason = TMUX_HANGS.to_owned();
    let not_shown = Stand::Ended(End::NotShown { reason });
    let has_an_end = at_a_session_that_is_not_shown([Lasts::ForNow; 100], is_over).await;
    assert_eq!(
        has_an_end,
        (not_shown.clone(), 6),
        "the first and five more"
    );
    let not_installed = at_a_session_that_is_not_shown([Lasts::ForGood], is_over).await;
    assert_eq!(not_installed, (not_shown, 1), "it is said at once");
}

#[tokio::test]
async fn a_session_that_ended_is_started_again_only_when_i_ask_to_see_it_again() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (opened, _asked) = tokio::sync::mpsc::unbounded_channel();
    let (session, mut did) = Echoing::start();
    let server = serve_a_session(&socket, FIRST_RUN, session, opened);
    let (mut app, size) = attached(&socket, &mut did).await;

    types(&mut app, "exit");
    app.until(shows("$", Stand::Ended(End::SessionEnded))).await;
    assert_eq!(next(&mut did).await, Did::LetGo);

    let again = Command::Terminal(TerminalCommand::ShowAgain);
    app.take(Input::Command(again), nine());
    assert_eq!(next(&mut did).await, Did::Started);
    let sizing = Sizing::Fits;
    let attached = Did::Attached(TerminalView { size, sizing });
    assert_eq!(next(&mut did).await, attached);
    app.until(shows("$", Stand::Live)).await;
    server.stop().await;
}

/// Workspaces that answer every adoption with the refusal they hold, and tell the test which directory it was about.
/// No repository joins a workspace of theirs, and none of them is removed.
struct Refusing {
    refusal: AdoptWorktreeError,
    asked: tokio::sync::mpsc::UnboundedSender<AdoptWorktree>,
    changes: Publisher<TreeChange>,
}

impl FeatureServer for Refusing {
    type Feature = Workspaces;

    async fn carry_out(&self, _: Actor, operation: WorkspacesOperation) -> Reply {
        match operation {
            WorkspacesOperation::AdoptWorktree(adopt) => {
                let _ = self.asked.send(adopt);
                Reply::of::<AdoptWorktree>(Err(self.refusal.clone()))
            }
            WorkspacesOperation::AddRepository(add) => {
                Reply::of::<AddRepository>(Err(has_ended(&add)))
            }
            WorkspacesOperation::RemoveWorkspace(remove) => {
                Reply::of::<RemoveWorkspace>(Err(is_clone(&remove)))
            }
            other => panic!("the app only adopts, adds and removes: {other:?}"),
        }
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> SnapshotResult<Tree> {
        panic!("the app follows no workspaces: the inbox brings what it shows");
    }

    fn publisher(&self) -> &Publisher<TreeChange> {
        &self.changes
    }

    fn followers_changed(&self, _: usize) {}
}

/// Chooses the one worktree that is not adopted of the inbox that `plane` serves next to its features, and returns
/// what the window says of its adoption.
async fn said_of_an_adoption(plane: ControlPlane) -> Toast {
    let not_adopted = StatedRow {
        adoption: Some(komrade_review_inbox::Adoption::NotAdopted),
        attachments: vec![Attachment::Worktree {
            path: DIRECTORY.into(),
        }],
        ..row("fix_retry")
    };
    let has_a_line = |view: &View| view.inbox.groups.iter().any(|it| it.not_adopted.is_some());
    said_over(plane, not_adopted, has_a_line, |app| {
        for key in ["u", "enter"] {
            let command = app.hq.command_for(key).expect("the key runs a command");
            app.take(Input::Command(command), nine());
        }
    })
    .await
}

/// What the window says over the daemon that serves the one row `stated_row` next to the features of `plane`, once the
/// window `shows` it and `act` did something there.
async fn said_over(
    mut plane: ControlPlane,
    stated_row: StatedRow,
    shows: impl Fn(&View) -> bool,
    act: impl FnOnce(&mut App),
) -> Toast {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let memory = Memory {
        row_sources: BTreeMap::from([(
            SourceId::new("rows"),
            Titled::new("Rows", MemoryRows::new(stated(vec![stated_row]))),
        )]),
        forges: BTreeMap::new(),
        clones: MemoryClones::default(),
        stores: MemoryStores::new(),
    };
    let (review, _events) =
        ReviewServer::start(memory, RunId::from_random_bits(FIRST_RUN), LONGEST_MESSAGE);
    plane.prove_with(NoAgentAsks);
    plane.mount(review.clone()).unwrap();
    plane.mount_subject(review.inboxes()).unwrap();
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let mut app = App::open(&socket);
    app.until(shows).await;
    act(&mut app);
    let view = app.until(|view| !view.toasts.is_empty()).await;
    let toast = view.toasts[0].toast.clone();
    server.stop().await;
    toast
}

const DIRECTORY: &str = "/work/platform/0.19/fix_retry";

fn has_ended(add: &AddRepository) -> AddRepositoryError {
    AddRepositoryError::HasEnded {
        workspace: add.workspace.clone(),
    }
}

#[tokio::test]
async fn a_repository_that_the_daemon_does_not_add_is_said_in_its_words() {
    let add = AddRepository {
        workspace: "platform/login".parse().unwrap(),
        repository: widgets(),
    };
    let login = StatedRow {
        full_title: Some(add.workspace.to_string()),
        can_join: vec![add.repository.clone()],
        ..row("login")
    };
    let (asked, _adoptions) = tokio::sync::mpsc::unbounded_channel();
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    plane
        .mount(Refusing {
            refusal: AdoptWorktreeError::UnknownWorktree {
                path: DIRECTORY.into(),
            },
            asked,
            changes: Publisher::new(),
        })
        .unwrap();
    let command = InboxCommand::AddRepository {
        workspace: add.workspace.clone(),
        repository: add.repository.clone(),
    };

    let lists_it = |view: &View| view.inbox.groups.iter().any(|it| it.tiles().count() > 0);
    let toast = said_over(plane, login, lists_it, |app| {
        app.take(Input::Command(Command::Inbox(command)), nine());
    })
    .await;

    assert_eq!(toast.tone, ToastTone::Failed);
    assert_eq!(toast.reason, has_ended(&add).to_string());
}

fn is_clone(remove: &RemoveWorkspace) -> EndWorkspaceError {
    EndWorkspaceError::IsClone {
        workspace: remove.workspace.clone(),
        path: DIRECTORY.into(),
    }
}

#[tokio::test]
async fn a_workspace_that_the_daemon_does_not_remove_says_why() {
    let login = StatedRow {
        full_title: Some("platform/login".to_owned()),
        ..row("login")
    };
    let (asked, _adoptions) = tokio::sync::mpsc::unbounded_channel();
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    plane
        .mount(Refusing {
            refusal: AdoptWorktreeError::UnknownWorktree {
                path: DIRECTORY.into(),
            },
            asked,
            changes: Publisher::new(),
        })
        .unwrap();

    let lists_it = |view: &View| view.inbox.groups.iter().any(|it| it.tiles().count() > 0);
    let toast = said_over(plane, login, lists_it, |app| {
        let end = InboxCommand::AskToEnd {
            end: WorkspaceEnd::Remove,
        };
        app.take(Input::Command(Command::Inbox(end)), nine());
        for key in ["right", "enter"] {
            let command = app.hq.command_for(key).expect("the question has the key");
            app.take(Input::Command(command), nine());
        }
    })
    .await;

    assert_eq!(toast.title, "platform/login was not removed");
    assert!(toast.reason.contains(DIRECTORY), "{}", toast.reason);
}

#[tokio::test]
async fn a_refused_adoption_says_why_in_the_words_of_the_daemon_and_an_unkept_session_is_a_warning()
{
    let taken = AdoptWorktreeError::NameTaken {
        workspace: "platform/0.19/fix-retry".parse().unwrap(),
    };
    let not_kept = AdoptWorktreeError::SessionsNotKept {
        workspace: "platform/0.19/fix-retry".parse().unwrap(),
        reason: "the disk is full".to_owned(),
    };
    for (refusal, tone, copies) in [
        (
            taken,
            ToastTone::Failed,
            Some(format!("komrade workspace adopt {DIRECTORY} --name ")),
        ),
        (not_kept, ToastTone::Warning, None),
    ] {
        let says = refusal.to_string();
        let (asked, mut adoptions) = tokio::sync::mpsc::unbounded_channel();
        let changes = Publisher::new();
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane
            .mount(Refusing {
                refusal,
                asked,
                changes,
            })
            .unwrap();

        let toast = said_of_an_adoption(plane).await;
        assert_eq!((toast.tone, toast.reason), (tone, says));
        assert_eq!(
            toast.button.map(|button| match button {
                ToastButton::Copies(button) => button.copies,
                ToastButton::Shows { label } => panic!("it copies, and is not {label}"),
            }),
            copies
        );
        let path = DIRECTORY.into();
        assert_eq!(
            adoptions.recv().await,
            Some(AdoptWorktree { path, name: None }),
            "the daemon proposes the name"
        );
    }
}

/// Workspaces whose answers the app cannot read, so it does not know what came of what it asked.
struct Unreadable {
    changes: Publisher<TreeChange>,
}

impl FeatureServer for Unreadable {
    type Feature = Workspaces;

    async fn carry_out(&self, _: Actor, _: WorkspacesOperation) -> Reply {
        let remove = RemoveWorkspace {
            workspace: "platform/login".parse().unwrap(),
            consent: Consent::default(),
            caller: None,
        };
        Reply::of::<RemoveWorkspace>(Err(is_clone(&remove)))
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> SnapshotResult<Tree> {
        panic!("the app follows no workspaces: the inbox brings what it shows");
    }

    fn publisher(&self) -> &Publisher<TreeChange> {
        &self.changes
    }

    fn followers_changed(&self, _: usize) {}
}

fn plane_that_nobody_can_read() -> ControlPlane {
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    let changes = Publisher::new();
    plane.mount(Unreadable { changes }).unwrap();
    plane
}

#[tokio::test]
async fn when_the_answer_is_lost_nobody_knows_whether_a_worktree_was_adopted() {
    let adopting = said_of_an_adoption(plane_that_nobody_can_read()).await;
    assert_eq!(
        adopting.title,
        "It is not known whether fix_retry was adopted"
    );
}

#[tokio::test]
async fn when_the_answer_is_lost_nobody_knows_whether_a_repository_was_added() {
    let command = InboxCommand::AddRepository {
        workspace: "platform/login".parse().unwrap(),
        repository: widgets(),
    };
    let login = StatedRow {
        full_title: Some("platform/login".to_owned()),
        can_join: vec![widgets()],
        ..row("login")
    };
    let lists_it = |view: &View| view.inbox.groups.iter().any(|it| it.tiles().count() > 0);
    let adding = said_over(plane_that_nobody_can_read(), login, lists_it, |app| {
        app.take(Input::Command(Command::Inbox(command)), nine());
    })
    .await;
    assert_eq!(
        adding.title,
        "It is not known whether widgets was added to platform/login"
    );
}

#[tokio::test]
async fn an_older_daemon_that_serves_no_workspaces_is_said_to_be_older() {
    let plane = ControlPlane::new(ControlServerConfiguration::default());
    let Toast { tone, reason, .. } = said_of_an_adoption(plane).await;
    assert_eq!(tone, ToastTone::Failed);
    assert!(reason.starts_with("the daemon is older"), "{reason}");
}

fn first_snapshot<S>(state: S) -> Snapshot<S> {
    Snapshot {
        run: RunId::from_random_bits(FIRST_RUN),
        revision: Revision::new(1),
        state,
    }
}

/// A fleet of one machine with the project `gadgets`, and a second factory that has none.
struct OneProject(Publisher<DirectoryChange>);

impl FeatureServer for OneProject {
    type Feature = Fleet;

    async fn carry_out(&self, _: Actor, operation: <Fleet as Feature>::Operation) -> Reply {
        panic!("the app changes no project: {operation:?}");
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> SnapshotResult<Directory> {
        let project = Project {
            name: "gadgets".parse().unwrap(),
            factory: "acme".parse().unwrap(),
            aliases: Vec::new(),
            repositories: vec![widgets()],
            default_repositories: Vec::new(),
            codes: BTreeMap::new(),
            directory: Some("/work/gadgets".into()),
        };
        let factory = |name: &str| Factory {
            name: name.parse().unwrap(),
            aliases: Vec::new(),
            hub: "here".parse().unwrap(),
        };
        Ok(first_snapshot(Directory {
            this_machine: "here".parse().unwrap(),
            me: "tom".parse().unwrap(),
            machines: Vec::new(),
            factories: vec![factory("acme"), factory("workshop")],
            projects: vec![project],
            mesh: Mesh::Local,
        }))
    }

    fn publisher(&self) -> &Publisher<DirectoryChange> {
        &self.0
    }

    fn followers_changed(&self, _: usize) {}
}

/// My mailbox, with this many safehouses that I did not read.
struct MyMailbox {
    unread: u64,
    changes: Publisher<MyMailChange>,
    /// What I sent. The daemon does not know whether the first one was kept.
    replies: tokio::sync::mpsc::UnboundedSender<ReplyToMail>,
    was_asked: std::sync::atomic::AtomicBool,
}

/// A daemon on `socket` that serves this mailbox alone.
fn serve_my_mailbox(
    socket: &Path,
    unread: u64,
    changes: &Publisher<MyMailChange>,
) -> ControlServer {
    let (replies, _) = tokio::sync::mpsc::unbounded_channel();
    serve_my_mailbox_that_takes(socket, unread, changes, replies)
}

/// The same, which tells the test of each reply.
fn serve_my_mailbox_that_takes(
    socket: &Path,
    unread: u64,
    changes: &Publisher<MyMailChange>,
    replies: tokio::sync::mpsc::UnboundedSender<ReplyToMail>,
) -> ControlServer {
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    let changes = changes.clone();
    let mailbox = MyMailbox {
        unread,
        changes,
        replies,
        was_asked: std::sync::atomic::AtomicBool::new(false),
    };
    plane.mount(mailbox).unwrap();
    ControlServer::start(plane, UnixListener::bind(socket).unwrap())
}

impl FeatureServer for MyMailbox {
    type Feature = WalkieTalkie;

    async fn carry_out(&self, _: Actor, operation: <WalkieTalkie as Feature>::Operation) -> Reply {
        let WalkieTalkieOperation::Reply(reply) = operation else {
            panic!("the app asks nothing else of the mail: {operation:?}");
        };
        let request = reply.request.clone();
        let message = reply.message.clone();
        let _ = self.replies.send(reply);
        let was_asked = &self.was_asked;
        let answer = match was_asked.swap(true, std::sync::atomic::Ordering::SeqCst) {
            true => Err(MailSendError::NoSuchMessage { message }),
            false => Err(MailSendError::NotKept {
                request,
                reason: "the disk is slow".to_owned(),
            }),
        };
        Reply::of::<ReplyToMail>(answer)
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> SnapshotResult<MyMail> {
        let from: Address = "claude@platform/api".parse().unwrap();
        let safehouse = |number| ListedSafehouse {
            id: format!("sh-7f3a9c-{number}").parse().unwrap(),
            subject: MailText::new("The port"),
            opened_by: Opener {
                from: from.clone(),
                written_by: Writer::Agent,
            },
            with: vec![from.clone(), "tom".parse().unwrap()],
            messages: 1,
            unread: 1,
            last_at: nine(),
            last: None,
        };
        Ok(first_snapshot(MyMail {
            me: "tom".parse().unwrap(),
            unread: self.unread.try_into().unwrap(),
            safehouses: (1..=self.unread).map(safehouse).collect(),
            unreadable: Vec::new(),
        }))
    }

    fn publisher(&self) -> &Publisher<MyMailChange> {
        &self.changes
    }

    fn followers_changed(&self, _: usize) {}
}

/// The questions of a daemon that has one, and takes the first answer without a word of its own.
struct AgentsAsk {
    changes: Publisher<QuestionsChange>,
    answers: tokio::sync::mpsc::UnboundedSender<Answer>,
}

impl AgentsAsk {
    fn question() -> OpenQuestion {
        OpenQuestion {
            question: Question {
                id: komrade_hq_questions::fixtures::id_of("a"),
                asker: Asker {
                    session: SessionId::from("elsewhere"),
                    address: None,
                    helper: None,
                },
                refs: Vec::new(),
                standing: komrade_questions_api::Standing::StandsStill,
                facts: komrade_questions_api::Facts::default(),
                code: vec![],
                asked: Asked::Choice { parts: Vec::new() },
                asked_at: nine(),
            },
            sent: None,
            answered: AnsweredWhere::Here,
        }
    }
}

impl FeatureServer for AgentsAsk {
    type Feature = Questions;

    async fn carry_out(&self, _: Actor, operation: QuestionsOperation) -> Reply {
        let answer = match operation {
            QuestionsOperation::Answer(answer) => answer,
            QuestionsOperation::ReadLog(_) => {
                return Reply::of::<ReadLog>(Ok(LogPage::default()));
            }
            QuestionsOperation::ReadQuestion(ReadQuestion { id }) => {
                return Reply::of::<ReadQuestion>(Err(ReadQuestionError::NoSuchQuestion { id }));
            }
            operation => panic!("the app asks nothing else of the questions: {operation:?}"),
        };
        let given = answer.given.clone();
        let id = answer.id.clone();
        let _ = self.answers.send(answer);
        // As when its agent has the same answer already.
        Reply::of::<Answer>(Err(AnswerError::Answered { id, given }))
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> SnapshotResult<OpenQuestions> {
        Ok(first_snapshot(OpenQuestions {
            questions: vec![Self::question()],
            ..OpenQuestions::default()
        }))
    }

    fn publisher(&self) -> &Publisher<QuestionsChange> {
        &self.changes
    }

    fn followers_changed(&self, _: usize) {}
}

#[tokio::test]
async fn what_agents_ask_is_on_the_screen_and_my_answer_reaches_the_daemon() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (answers, mut answered) = tokio::sync::mpsc::unbounded_channel();
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    let asks = AgentsAsk {
        changes: Publisher::new(),
        answers,
    };
    plane.mount(asks).unwrap();
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let mut app = App::open(&socket);
    let view = app.until(|view| view.questions.waits == 1).await;
    assert_eq!(view.inbox.hotline, 1);

    let (question, before) = {
        let question = AgentsAsk::question().question;
        (question.id, question.asked_at)
    };
    let given = vec![PartGiven {
        answers: [1].into(),
        words: None,
    }];
    app.effects.run(Effect::Answer {
        question: question.clone(),
        given: given.clone(),
        instead_of: Some(before),
    });
    let came = async {
        loop {
            let arrived = app.inputs.next().await.expect("the tasks run");
            if let Input::Questions(came) = arrived.input {
                return came;
            }
        }
    };
    let came = tokio::time::timeout(PATIENCE, came).await;
    let outcome = AnswerOutcome::Sent;
    assert_eq!(
        came.expect("something came of it"),
        QuestionsInput::Came {
            question: question.clone(),
            outcome,
        }
    );
    assert_eq!(
        answered.recv().await,
        Some(Answer {
            instead_of: Some(before),
            id: question,
            given
        })
    );

    app.effects.run(Effect::ReadLog(ReadLog::default()));
    let came = async {
        loop {
            let arrived = app.inputs.next().await.expect("the tasks run");
            if let Input::Questions(came) = arrived.input {
                return came;
            }
        }
    };
    let came = tokio::time::timeout(PATIENCE, came).await;
    assert_eq!(
        came.expect("something came of it"),
        QuestionsInput::LogRead {
            read: ReadLog::default(),
            said: LogSaid::Page(LogPage::default()),
        }
    );
    server.stop().await;
}

/// What starts a workspace with its session: it makes each one that it is asked for, which it tells the test, and asks
/// `sessions` for the rest.
struct StartsBoth {
    made: tokio::sync::mpsc::UnboundedSender<StartWorkspace>,
    sessions: SessionsServer<Opening>,
    publisher: Publisher<()>,
}

impl FeatureServer for StartsBoth {
    type Feature = Start;

    async fn carry_out(&self, _: Actor, operation: StartOperation) -> Reply {
        let StartOperation::StartWorkspaceWithSession(start) = operation;
        let StartWorkspaceWithSession { workspace, runs } = start;
        let name = workspace.name.clone();
        let name = name.expect("the name that the dialog showed");
        let directory = PathBuf::from(format!("/work/gadgets/{name}"));
        let made = Workspace {
            address: format!("{}/{name}", workspace.project).parse().unwrap(),
            title: name.to_string(),
            prompt: Some(workspace.prompt.clone()),
            placement: Placement::default(),
            machine: "here".parse().unwrap(),
            directory: Some(directory.clone()),
            parent: None,
            repositories: Vec::new(),
            can_join: Vec::new(),
            worktrees: Vec::new(),
            placed_at: None,
            archived_at: None,
            unfinished: None,
        };
        let _ = self.made.send(workspace);
        let started = match runs {
            Runs::Agent { agent } => {
                let start = StartSessionWithAgent {
                    directory,
                    place: None,
                    name: None,
                    agent,
                };
                self.sessions
                    .start_session_with_agent(AskedBy::Me, start)
                    .await
            }
            other => panic!("the dialog starts with Claude: {other:?}"),
        };
        Reply::of::<StartWorkspaceWithSession>(match started {
            Ok(session) => Ok(StartedWithSession {
                workspace: made,
                session,
            }),
            Err(error) => Err(StartWithSessionError::SessionNotStarted {
                workspace: Box::new(made),
                error,
            }),
        })
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::No
    }

    async fn snapshot(&self) -> SnapshotResult<()> {
        Ok(first_snapshot(()))
    }

    fn publisher(&self) -> &Publisher<()> {
        &self.publisher
    }

    fn followers_changed(&self, _: usize) {}
}

/// Workspaces that propose what I type as a name. The first question finds them still reading.
struct Making {
    /// What each question for proposals was about.
    proposed: tokio::sync::mpsc::UnboundedSender<String>,
    was_asked: std::sync::atomic::AtomicBool,
    changes: Publisher<TreeChange>,
}

impl FeatureServer for Making {
    type Feature = Workspaces;

    async fn carry_out(&self, _: Actor, operation: WorkspacesOperation) -> Reply {
        match operation {
            WorkspacesOperation::ListBranches(list) => {
                let was_asked = &self.was_asked;
                let answer = match was_asked.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    true => Ok(BranchesToStartFrom::default()),
                    false => Err(StartWorkspaceError::NotLoaded {
                        project: list.project,
                    }),
                };
                Reply::of::<ListBranches>(answer)
            }
            WorkspacesOperation::ProposeWorkspace(propose) => {
                let _ = self.proposed.send(propose.input.clone());
                if propose.input == "#88" {
                    let makes = Proposal::New {
                        workspace: format!("{}/retry", propose.project).parse().unwrap(),
                        branch: "88-retry".parse().unwrap(),
                        repositories: vec![widgets()],
                        to_clone: Vec::new(),
                        starts_from: Vec::new(),
                    };
                    let proposal = Proposal::OfItem {
                        item: ForgeItem {
                            repository: widgets(),
                            number: ItemNumber::new(88).unwrap(),
                            title: "retry failed uploads".to_owned(),
                            author: "ada".to_owned(),
                            kind: ItemKind::Issue {
                                state: IssueState::Open,
                            },
                            as_of: None,
                        },
                        makes: Box::new(makes),
                    };
                    return Reply::of::<ProposeWorkspace>(Ok(Proposals {
                        proposals: vec![proposal],
                        refused: None,
                    }));
                }
                if let Ok(ItemReference::Number { number }) = propose.input.parse() {
                    let error = Box::new(StartWorkspaceError::NoItem {
                        number,
                        repositories: vec![widgets()],
                    });
                    return Reply::of::<ProposeWorkspace>(Ok(Proposals {
                        proposals: vec![Proposal::NoneFound { error }],
                        refused: None,
                    }));
                }
                if propose.input == "panic:" {
                    let alike = Proposal::Open {
                        workspace: format!("{}/panic-in-the-parser", propose.project)
                            .parse()
                            .unwrap(),
                        branch: None,
                    };
                    return Reply::of::<ProposeWorkspace>(Ok(Proposals {
                        proposals: vec![alike],
                        refused: Some(Box::new(StartWorkspaceError::NoName)),
                    }));
                }
                let proposal = Proposal::New {
                    workspace: format!("{}/{}", propose.project, propose.input)
                        .parse()
                        .unwrap(),
                    branch: propose.input.parse().unwrap(),
                    repositories: vec![widgets()],
                    to_clone: Vec::new(),
                    starts_from: Vec::new(),
                };
                Reply::of::<ProposeWorkspace>(Ok(Proposals {
                    proposals: vec![proposal],
                    refused: None,
                }))
            }
            other => panic!("the dialog asks for nothing else: {other:?}"),
        }
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> SnapshotResult<Tree> {
        Ok(first_snapshot(Tree::default()))
    }

    fn publisher(&self) -> &Publisher<TreeChange> {
        &self.changes
    }

    fn followers_changed(&self, _: usize) {}
}

/// The files of every worktree, which it does not know until it is asked a second time.
struct Listing {
    was_asked: AtomicBool,
    changes: SubjectPublisher<WorktreeFiles>,
}

impl SubjectServer for Listing {
    type Subject = WorktreeFiles;

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self, _: &FilesIn) -> exn::Result<Snapshot<FileList>, SubjectSnapshotError> {
        match self.was_asked.swap(true, Ordering::SeqCst) {
            false => Err(SubjectSnapshotError::NotKnown.into()),
            true => Ok(Snapshot {
                run: RunId::from_random_bits(FIRST_RUN),
                revision: Revision::new(1),
                state: FileList::Listed {
                    paths: vec!["README.md".to_owned()],
                    left_out: 0,
                },
            }),
        }
    }

    fn publisher(&self) -> &SubjectPublisher<WorktreeFiles> {
        &self.changes
    }

    fn followers_changed(&self, _: &FilesIn, _: usize) {}
}

/// Workspaces that keep one layout, and tell the test which tabs they are asked to close.
#[derive(Clone)]
struct Keeping {
    layout: Arc<Mutex<WorkspaceLayout>>,
    closed: tokio::sync::mpsc::UnboundedSender<CloseTab>,
    changes: Publisher<TreeChange>,
    layouts: SubjectPublisher<WorkspaceLayouts>,
}

impl Keeping {
    /// Has these sessions in its one pane and those closed, and tells those who follow it.
    fn change(&self, revision: u64, tabs: &[&SessionId], closed: &[&SessionId]) -> LaidOut {
        let mut layout = self.layout.lock().unwrap();
        let PaneTree::Pane(pane) = &mut layout.root else {
            panic!("the layout is one pane");
        };
        pane.tabs = tabs.iter().map(|id| tab_of(id)).collect();
        layout.closed = closed.iter().map(|id| (*id).clone()).collect();
        let revision = Revision::new(revision);
        let changed = LayoutChange::LayoutChanged {
            layout: layout.clone(),
        };
        self.layouts.publish(&EveryWorkspace {}, revision, changed);
        LaidOut {
            run: RunId::from_random_bits(FIRST_RUN),
            revision,
            layout: layout.clone(),
        }
    }
}

impl FeatureServer for Keeping {
    type Feature = Workspaces;

    async fn carry_out(&self, _: Actor, operation: WorkspacesOperation) -> Reply {
        let WorkspacesOperation::CloseTab(close) = operation else {
            panic!("the app only closes a tab: {operation:?}");
        };
        let laid_out = self.change(2, &[&one()], &[&another()]);
        let _ = self.closed.send(close);
        Reply::of::<CloseTab>(Ok(laid_out))
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> SnapshotResult<Tree> {
        panic!("the app follows no workspaces: the inbox brings what it shows");
    }

    fn publisher(&self) -> &Publisher<TreeChange> {
        &self.changes
    }

    fn followers_changed(&self, _: usize) {}
}

impl SubjectServer for Keeping {
    type Subject = WorkspaceLayouts;

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(
        &self,
        _: &EveryWorkspace,
    ) -> exn::Result<Snapshot<LayoutList>, SubjectSnapshotError> {
        Ok(first_snapshot(LayoutList {
            layouts: vec![self.layout.lock().unwrap().clone()],
            not_read: None,
        }))
    }

    fn publisher(&self) -> &SubjectPublisher<WorkspaceLayouts> {
        &self.layouts
    }

    fn followers_changed(&self, _: &EveryWorkspace, _: usize) {}
}

fn tab_of(id: &SessionId) -> PaneTab {
    PaneTab::Session { id: id.clone() }
}

fn one() -> SessionId {
    SessionId::from("a1b2c3d4")
}

fn another() -> SessionId {
    SessionId::from(ANOTHER)
}

#[tokio::test]
async fn the_tabs_are_laid_out_as_the_daemon_keeps_them_and_one_that_i_close_is_closed_there() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let workspace: komrade_kernel::WorkspaceAddress = "widgets/one".parse().unwrap();
    // The inbox lists them the other way around.
    let layout = WorkspaceLayout {
        root: PaneTree::Pane(Pane {
            id: PaneId(1),
            tabs: vec![tab_of(&another()), tab_of(&one())],
        }),
        ..WorkspaceLayout::new(workspace.clone())
    };
    let (closed, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let keeping = Keeping {
        layout: Arc::new(Mutex::new(layout)),
        closed,
        changes: Publisher::new(),
        layouts: SubjectPublisher::new(),
    };

    let mut rows = stated_with(&["a1b2c3d4", ANOTHER], 0);
    rows.rows[0].full_title = Some(workspace.to_string());
    let memory = Memory {
        row_sources: BTreeMap::from([(
            SourceId::new("rows"),
            Titled::new("Rows", MemoryRows::new(rows)),
        )]),
        forges: BTreeMap::new(),
        clones: MemoryClones::default(),
        stores: MemoryStores::new(),
    };
    let (review, _events) =
        ReviewServer::start(memory, RunId::from_random_bits(FIRST_RUN), LONGEST_MESSAGE);
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    plane.prove_with(NoAgentAsks);
    plane.mount(review.clone()).unwrap();
    plane.mount_subject(review.inboxes()).unwrap();
    plane.mount(keeping.clone()).unwrap();
    plane.mount_subject(keeping.clone()).unwrap();
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());

    let mut app = App::open(&socket);
    let shows = |ids: &[&SessionId]| {
        let tabs: Vec<Tab> = ids.iter().map(|id| Tab::Session((*id).clone())).collect();
        move |view: &View| {
            let shown = view.tabs.mine().map(|pane| pane.tabs.iter());
            shown.is_some_and(|shown| shown.map(|it| it.tab).eq(tabs.iter()))
        }
    };
    app.until(shows(&[&another(), &one()])).await;

    let close = ShellCommand::Tabs(TabCommand::CloseFront);
    app.take(Input::Command(Command::Shell(close)), nine());
    assert!(shows(&[&one()])(&app.hq.view()), "it does not wait");
    let close = tokio::time::timeout(PATIENCE, asked.recv()).await;
    let close = close.expect("in time").expect("the daemon is asked");
    assert_eq!(
        (close.workspace, close.tab),
        (workspace, tab_of(&another()))
    );

    // Another window opens it again, at the other end.
    keeping.change(3, &[&one(), &another()], &[]);
    app.until(shows(&[&one(), &another()])).await;
    server.stop().await;
}

#[tokio::test]
async fn the_files_of_a_worktree_are_asked_for_again_until_the_daemon_knows_it() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (proposed, _) = tokio::sync::mpsc::unbounded_channel();
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    let workspaces = Making {
        proposed,
        was_asked: false.into(),
        changes: Publisher::new(),
    };
    plane.mount(workspaces).unwrap();
    let files = Listing {
        was_asked: false.into(),
        changes: SubjectPublisher::new(),
    };
    plane.mount_subject(files).unwrap();
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let configuration = FollowConfiguration {
        first_wait: Duration::from_millis(1),
        longest_wait: Duration::from_millis(1),
        ..FollowConfiguration::new(&socket)
    };
    let (effects, mut inputs) = follow::start(configuration).unwrap();

    let worktree = "/work/one".to_owned();
    let worktrees = vec![worktree.clone()];
    effects.run(Effect::FollowFiles { worktrees });

    let mut next = async || {
        let arrived = tokio::time::timeout(PATIENCE, inputs.next()).await;
        arrived.expect("in time").expect("the tasks run").input
    };
    let refusal = Refusal::NotKnown;
    let refused = Input::FilesRefused { worktree, refusal };
    assert_eq!(next().await, refused);
    let Input::Files { message, .. } = next().await else {
        panic!("the files of the worktree");
    };
    let StreamMessage::Snapshot(snapshot) = *message else {
        panic!("a stream starts with a snapshot");
    };
    assert!(matches!(snapshot.state, FileList::Listed { .. }));
    server.stop().await;
}

/// The files travel over the client that waits long for an answer, as the layouts do.
#[tokio::test]
async fn the_files_of_a_worktree_are_followed_again_when_the_daemon_says_nothing() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (proposed, _) = tokio::sync::mpsc::unbounded_channel();
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    let workspaces = Making {
        proposed,
        was_asked: false.into(),
        changes: Publisher::new(),
    };
    plane.mount(workspaces).unwrap();
    let files = Listing {
        was_asked: true.into(),
        changes: SubjectPublisher::new(),
    };
    plane.mount_subject(files).unwrap();
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let (effects, mut inputs) = follow::start(soon_silent(&socket)).unwrap();
    let worktrees = vec!["/work/one".to_owned()];
    effects.run(Effect::FollowFiles { worktrees });

    let twice = async {
        for _ in 0..2 {
            while !matches!(
                inputs.next().await.expect("the tasks run").input,
                Input::Files { .. }
            ) {}
        }
    };
    let twice = tokio::time::timeout(PATIENCE, twice).await;
    twice.expect("it is opened a second time");
    server.stop().await;
}

#[tokio::test]
async fn a_daemon_that_does_not_list_the_files_is_asked_again_after_a_newer_one_took_its_place() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let plane = ControlPlane::new(ControlServerConfiguration::default());
    let older = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let configuration = FollowConfiguration {
        first_wait: Duration::from_millis(1),
        longest_wait: Duration::from_millis(1),
        ..FollowConfiguration::new(&socket)
    };
    let (effects, mut inputs) = follow::start(configuration).unwrap();
    let worktrees = vec!["/work/one".to_owned()];
    effects.run(Effect::FollowFiles { worktrees });
    let mut next = async || {
        let arrived = tokio::time::timeout(PATIENCE, inputs.next()).await;
        arrived.expect("in time").expect("the tasks run").input
    };
    let first = next().await;
    assert!(
        matches!(
            first,
            Input::FilesRefused {
                refusal: Refusal::NotServed,
                ..
            }
        ),
        "{first:?}"
    );

    older.stop().await;
    let _ = std::fs::remove_file(&socket);
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    let files = Listing {
        was_asked: true.into(),
        changes: SubjectPublisher::new(),
    };
    let (proposed, _) = tokio::sync::mpsc::unbounded_channel();
    let workspaces = Making {
        proposed,
        was_asked: false.into(),
        changes: Publisher::new(),
    };
    plane.mount(workspaces).unwrap();
    plane.mount_subject(files).unwrap();
    let newer = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());

    while !matches!(next().await, Input::Files { .. }) {}
    newer.stop().await;
}

/// What the dialog of `view` shows, once it can be filled in.
fn dialog<'a>(view: &View<'a>) -> Option<&'a FormView> {
    match view.start {
        Some(StartView::Form(form)) => Some(form),
        _ => None,
    }
}

#[tokio::test]
async fn a_number_that_i_type_on_from_is_never_asked_about_and_why_words_give_no_name_is_said() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (proposed, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    plane.mount(OneProject(Publisher::new())).unwrap();
    plane
        .mount(Making {
            proposed,
            was_asked: false.into(),
            changes: Publisher::new(),
        })
        .unwrap();
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let mut app = App::open(&socket);
    let command = app.hq.command_for("n").expect("N runs a command");
    app.take(Input::Command(command), nine());
    app.until(|view| dialog(view).is_some()).await;

    // All of it is typed before anything of it is asked, however slow this machine is.
    let mut effects = Vec::new();
    for text in ["#1", "#12", "#123"] {
        let typed = StartCommand::Type {
            field: Field::StartFrom,
            text: text.to_owned(),
        };
        effects.extend(app.hq.handle(Input::Command(Command::Start(typed)), nine()));
    }
    for effect in effects {
        app.effects.run(effect);
    }
    let is_answered = |view: &View| {
        let line = dialog(view).and_then(|it| it.results.lines.first());
        line.is_some_and(|it| it.title.starts_with("No #123 "))
    };
    app.until(is_answered).await;

    let mut numbers = Vec::new();
    while let Ok(input) = asked.try_recv() {
        numbers.extend(input.starts_with('#').then_some(input));
    }
    assert_eq!(numbers, ["#123"]);

    // Words that give no name come with why, and what is only like them is not chosen.
    let typed = StartCommand::Type {
        field: Field::StartFrom,
        text: "panic:".to_owned(),
    };
    app.take(Input::Command(Command::Start(typed)), nine());
    let is_refused = |view: &View| {
        dialog(view).is_some_and(|it| {
            let why = "The prompt gives no name of a workspace: choose one.";
            it.results.note.as_deref() == Some(why) && !it.results.lines[0].is_chosen
        })
    };
    app.until(is_refused).await;
    server.stop().await;
}

#[tokio::test]
async fn a_workspace_is_made_once_and_a_session_that_does_not_start_in_it_is_said() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (made, mut asked) = tokio::sync::mpsc::unbounded_channel();
    let (opened, _) = tokio::sync::mpsc::unbounded_channel();
    let context = Opening {
        opened,
        seen: komrade_sessions_server::SessionsSeen::default(),
        session: Echoing::start().0,
        rows: None,
    };
    let run = RunId::from_random_bits(FIRST_RUN);
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    plane.mount(OneProject(Publisher::new())).unwrap();
    plane
        .mount(Making {
            proposed: tokio::sync::mpsc::unbounded_channel().0,
            was_asked: false.into(),
            changes: Publisher::new(),
        })
        .unwrap();
    let sessions = SessionsServer::new(context, run);
    let both = StartsBoth {
        made,
        sessions: sessions.clone(),
        publisher: Publisher::new(),
    };
    plane.mount(sessions).unwrap();
    plane.mount(both).unwrap();
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let mut app = App::open(&socket);

    let command = app.hq.command_for("n").expect("N runs a command");
    app.take(Input::Command(command), nine());
    app.until(|view| dialog(view).is_some()).await;
    let typed = StartCommand::Type {
        field: Field::StartFrom,
        text: "login".to_owned(),
    };
    app.take(Input::Command(Command::Start(typed)), nine());
    let is_proposed = |view: &View| dialog(view).is_some_and(|it| it.makes.is_some());
    app.until(is_proposed).await;

    // The second time finds it being made.
    for _ in 0..2 {
        let command = app.hq.command_for("cmd-enter").expect("it creates");
        app.take(Input::Command(command), nine());
    }
    let is_half_way = |view: &View| dialog(view).is_some_and(|it| it.half_way.is_some());
    let view = app.until(is_half_way).await;
    let form = dialog(&view).unwrap();
    let half_way = form.half_way.as_ref().unwrap();
    assert!(half_way.title.starts_with("gadgets/login is made"));
    assert!(half_way.reason.contains("these sessions are only opened"));
    assert_eq!(form.button, ButtonView::On("Start the session again"));

    let start = asked.recv().await.expect("a workspace is asked for");
    assert_eq!(start.name, Some("login".parse().unwrap()));
    assert!(asked.try_recv().is_err(), "it is asked for once");
    server.stop().await;
}

#[tokio::test]
async fn claude_is_told_the_text_of_an_issue_and_starts_without_it_on_a_daemon_that_reads_none() {
    for reads in [true, false] {
        let dir = TempDir::new().unwrap();
        let socket = dir.path().join("daemon.sock");
        let (opened, _) = tokio::sync::mpsc::unbounded_channel();
        let (session, mut did) = Echoing::start();
        let context = Opening {
            opened,
            seen: komrade_sessions_server::SessionsSeen::default(),
            session,
            rows: None,
        };
        let run = RunId::from_random_bits(FIRST_RUN);
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.mount(OneProject(Publisher::new())).unwrap();
        plane
            .mount(Making {
                proposed: tokio::sync::mpsc::unbounded_channel().0,
                was_asked: false.into(),
                changes: Publisher::new(),
            })
            .unwrap();
        let sessions = SessionsServer::new(context, run);
        let both = StartsBoth {
            made: tokio::sync::mpsc::unbounded_channel().0,
            sessions: sessions.clone(),
            publisher: Publisher::new(),
        };
        plane.mount(sessions).unwrap();
        plane.mount(both).unwrap();
        if reads {
            let feed = MemoryFeed::new(forge(), []);
            let text = komrade_review::ItemText::new("They stop.");
            feed.hold_text(widgets(), ItemNumber::new(88).unwrap(), text);
            let memory = Memory {
                row_sources: BTreeMap::new(),
                forges: BTreeMap::from([(forge(), Titled::new("Example", feed))]),
                clones: MemoryClones::default(),
                stores: MemoryStores::new(),
            };
            let (review, _events) = ReviewServer::start(memory, run, LONGEST_MESSAGE);
            plane.prove_with(NoAgentAsks);
            plane.mount(review).unwrap();
        }
        let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
        let mut app = App::open(&socket);

        let command = app.hq.command_for("n").expect("N runs a command");
        app.take(Input::Command(command), nine());
        app.until(|view| dialog(view).is_some()).await;
        let typed = StartCommand::Type {
            field: Field::StartFrom,
            text: "#88".to_owned(),
        };
        app.take(Input::Command(Command::Start(typed)), nine());
        app.until(|view| dialog(view).is_some_and(|it| it.makes.is_some()))
            .await;
        let command = app.hq.command_for("cmd-enter").expect("it creates");
        app.take(Input::Command(command), nine());
        app.until(|view| dialog(view).is_some_and(|it| it.half_way.is_some()))
            .await;

        let Did::AskedToStartAgent(start) = next(&mut did).await else {
            panic!("Claude is asked for first");
        };
        let message = start.agent.message.expect("it starts on an issue");
        let named = "example.com/acme/widgets#88: retry failed uploads";
        assert!(message.as_str().starts_with(named));
        assert_eq!(message.as_str().ends_with("\n\nThey stop."), reads);
        assert_eq!(message.as_str() == named, !reads);
        server.stop().await;
    }
}

#[tokio::test]
async fn the_switch_of_factories_follows_the_fleet() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let changes = Publisher::new();
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    plane.mount(OneProject(changes.clone())).unwrap();
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let mut app = App::open(&socket);

    let view = app.until(|view| view.switch.is_some()).await;
    let lines = view.switch.map(|it| it.lines.len());
    assert_eq!(lines, Some(3), "all of them, and each");

    let name = "workshop".parse().unwrap();
    changes.publish(Revision::new(2), DirectoryChange::FactoryRemoved { name });
    app.until(|view| view.switch.is_none()).await;
    server.stop().await;
}

#[tokio::test]
async fn my_mail_stays_in_the_list_while_my_mailbox_cannot_be_read_and_the_stream_opens_again() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let changes = Publisher::new();
    let server = serve_my_mailbox(&socket, 1, &changes);
    let mut app = App::open(&socket);
    let place = Command::Shell(ShellCommand::Show(Screen::WalkieTalkie));
    app.take(Input::Command(place), nine());
    let messages = |view: &View<'_>| {
        let list = view.mail.list.as_ref();
        list.map(|it| it.rows.len()).filter(|it| *it > 0)
    };
    app.until(|view| messages(view) == Some(1)).await;

    changes.close();
    let refused = async {
        loop {
            let arrived = app.inputs.next().await.expect("the tasks run");
            let is_refused = matches!(arrived.input, Input::MailRefused(_));
            app.take(arrived.input, arrived.at);
            if is_refused {
                return;
            }
        }
    };
    let refused = tokio::time::timeout(PATIENCE, refused).await;
    refused.expect("the stream does not open again");
    assert_eq!(messages(&app.hq.view()), Some(1), "it is there still");

    server.stop().await;
    std::fs::remove_file(&socket).unwrap();
    let server = serve_my_mailbox(&socket, 2, &Publisher::new());
    app.until(|view| messages(view) == Some(2)).await;
    server.stop().await;
}

/// A journal of one entry. It tells the test how many follow it.
struct MyJournal {
    changes: Publisher<JournalChange>,
    followers: tokio::sync::watch::Sender<usize>,
}

fn happened(number: u64) -> Entry {
    Entry {
        number: number.try_into().unwrap(),
        at: nine(),
        actor: None,
        subject: None,
        class: komrade_journal_client::Class::Fact,
        kind: komrade_journal_client::Kind::EventsMissed { events: number },
    }
}

impl FeatureServer for MyJournal {
    type Feature = Journal;

    async fn carry_out(&self, _: Actor, operation: <Journal as Feature>::Operation) -> Reply {
        panic!("the app asks nothing of the journal: {operation:?}");
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> SnapshotResult<Tail> {
        Ok(first_snapshot(Tail {
            journal: "7f3a9c".parse().unwrap(),
            started: 1.try_into().unwrap(),
            keeping: komrade_journal_client::Keeping::Kept,
            most: 2000,
            entries: [happened(1)].into(),
            budgets: vec![],
            refusals: vec![],
        }))
    }

    fn publisher(&self) -> &Publisher<JournalChange> {
        &self.changes
    }

    fn followers_changed(&self, followers: usize) {
        self.followers.send_replace(followers);
    }
}

#[tokio::test]
async fn the_journal_is_followed_live_until_its_place_is_left() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let changes = Publisher::new();
    let (followers, mut followed_by) = tokio::sync::watch::channel(0);
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    let journal = MyJournal {
        changes: changes.clone(),
        followers,
    };
    plane.mount(journal).unwrap();
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let mut app = App::open(&socket);
    let runs = |command| Input::Command(Command::Shell(command));
    app.take(runs(ShellCommand::Show(Screen::Journal)), nine());
    let listed = |view: &View<'_>| view.journal.entries.as_ref().map(|it| it.len());
    app.until(|view| listed(view) == Some(1)).await;

    let entry = Box::new(happened(2));
    changes.publish(Revision::new(2), JournalChange::EntryAdded { entry });
    app.until(|view| listed(view) == Some(2)).await;
    assert_eq!(*followed_by.borrow(), 1);

    app.take(runs(ShellCommand::LeavePlace), nine());
    let nobody = followed_by.wait_for(|followers| *followers == 0);
    let nobody = tokio::time::timeout(PATIENCE, nobody).await;
    nobody.expect("the app let go of it").unwrap();
    server.stop().await;
}

/// Takes in `input`, and returns what it asks of the tasks before they do it.
fn asks(app: &mut App, input: Input) -> Vec<Effect> {
    let effects = app.hq.handle(input, nine());
    for effect in &effects {
        app.effects.run(effect.clone());
    }
    effects
}

/// The first thing that the tasks say of the mail and that `wanted` takes, whatever they say of others.
async fn said_of_the_mail<T>(app: &mut App, wanted: impl Fn(&MailInput) -> Option<T>) -> T {
    let waiting = async {
        loop {
            let arrived = app.inputs.next().await.expect("the tasks run");
            if let Input::Messages(input) = &arrived.input
                && let Some(it) = wanted(input)
            {
                return it;
            }
        }
    };
    let said = tokio::time::timeout(PATIENCE, waiting).await;
    said.expect("the question is answered")
}

/// Every scope of the mail, whose newest message is the first one.
struct OneMessage(SubjectPublisher<Messages>);

impl SubjectServer for OneMessage {
    type Subject = Messages;

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self, _: &Scope) -> exn::Result<Snapshot<Newest>, SubjectSnapshotError> {
        Ok(Snapshot {
            run: RunId::from_random_bits(FIRST_RUN),
            revision: Revision::new(1),
            state: Newest { position: Some(1) },
        })
    }

    fn publisher(&self) -> &SubjectPublisher<Messages> {
        &self.0
    }

    fn followers_changed(&self, _: &Scope, _: usize) {}
}

#[tokio::test]
async fn messages_that_one_daemon_does_not_serve_are_asked_for_again_when_my_mailbox_is_back() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let changes = Publisher::new();
    let server = serve_my_mailbox(&socket, 1, &changes);
    let mut app = App::open(&socket);
    // The inbox has a card for it only once review said its rows, and nothing serves those here.
    let is_there = async {
        loop {
            let arrived = app.inputs.next().await.expect("the tasks run");
            if matches!(arrived.input, Input::Mail(_)) {
                return;
            }
        }
    };
    let is_there = tokio::time::timeout(PATIENCE, is_there).await;
    is_there.expect("my mailbox is followed");
    let safehouse: SafehouseId = "sh-7f3a9c-1".parse().unwrap();
    let scopes = [Scope::Safehouse { id: safehouse }];
    app.effects.run(Effect::FollowMessages {
        scopes: scopes.into(),
    });
    let refused = said_of_the_mail(&mut app, |input| match input {
        MailInput::Scope { said, .. } => Some(matches!(said, ScopeSaid::Ended { .. })),
        _ => None,
    });
    assert!(refused.await);

    server.stop().await;
    std::fs::remove_file(&socket).unwrap();
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    let (replies, _) = tokio::sync::mpsc::unbounded_channel();
    let mailbox = MyMailbox {
        unread: 1,
        changes: Publisher::new(),
        replies,
        was_asked: AtomicBool::new(false),
    };
    plane.mount(mailbox).unwrap();
    plane
        .mount_subject(OneMessage(SubjectPublisher::new()))
        .unwrap();
    let _server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());

    let opened = async {
        loop {
            let arrived = app.inputs.next().await.expect("the tasks run");
            if let Input::Messages(MailInput::Scope {
                said: ScopeSaid::Message(_),
                ..
            }) = arrived.input
            {
                return;
            }
            app.take(arrived.input, arrived.at);
        }
    };
    let opened = tokio::time::timeout(PATIENCE, opened).await;
    opened.expect("the messages are followed again");
}

#[tokio::test]
async fn a_reply_that_may_be_sent_goes_out_again_with_the_same_id() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let (told, mut replies) = tokio::sync::mpsc::unbounded_channel();
    let changes = Publisher::new();
    let _server = serve_my_mailbox_that_takes(&socket, 1, &changes, told);
    let mut app = App::open(&socket);
    let message: MessageId = "msg-7f3a9c-1".parse().unwrap();
    let write = ReplyCommand::Write {
        message: message.clone(),
        words: MailText::new("Yes"),
    };
    app.take(Input::Replies(RepliesInput::Command(write)), nine());
    let send = ReplyCommand::Send {
        message: message.clone(),
    };
    app.take(Input::Replies(RepliesInput::Command(send)), nine());

    let first = next_of(&mut replies).await;
    assert_eq!(first.message, MessageReference::Id(message));
    assert_eq!(first.body.as_str(), "Yes");
    let id = first.request.as_str();
    let is_known = |it: u8| it.is_ascii_lowercase() || it.is_ascii_digit() || it == b'-';
    assert!(
        (8..=64).contains(&id.len()) && id.bytes().all(is_known),
        "{id}"
    );
    comes_back(&mut app).await;
    app.take(
        Input::TimePassed,
        chrono::Utc::now() + chrono::TimeDelta::hours(1),
    );

    let second = next_of(&mut replies).await;
    assert_eq!(second, first);
}

/// The next reply that reaches the daemon. What the tasks bring meanwhile stays where it is: the answer may be there
/// already, and [`comes_back`] waits for it.
async fn next_of(replies: &mut tokio::sync::mpsc::UnboundedReceiver<ReplyToMail>) -> ReplyToMail {
    let next = tokio::time::timeout(PATIENCE, replies.recv()).await;
    next.expect("a reply").expect("the daemon runs")
}

/// Takes what the tasks bring until something came of a reply.
async fn comes_back(app: &mut App) {
    let waiting = async {
        loop {
            let arrived = app.inputs.next().await.expect("the tasks run");
            let is_it = matches!(arrived.input, Input::Replies(_));
            app.take(arrived.input, arrived.at);
            if is_it {
                return;
            }
        }
    };
    let came = tokio::time::timeout(PATIENCE, waiting).await;
    came.expect("the reply is answered");
}

/// Until each is answered, the mail asks nothing more of that safehouse.
#[tokio::test]
async fn what_the_mail_asks_is_answered_when_no_daemon_does_and_i_went_elsewhere() {
    let dir = TempDir::new().unwrap();
    let mut app = App::open(&dir.path().join("daemon.sock"));
    let mail = |command| Input::Command(Command::Mail(command));
    let show = |screen| Input::Command(Command::Shell(ShellCommand::Show(screen)));
    let is_not_now = |answer: Option<&NoAnswer>| matches!(answer, Some(NoAnswer::NotNow { .. }));

    asks(&mut app, Input::Mail(fixtures::mail_at(nine())));
    asks(&mut app, show(Screen::WalkieTalkie));
    let open = app.hq.view().mail.open.as_ref().expect("one is open");
    let safehouse = open.id.clone();
    let messages = komrade_hq_mail::fixtures::messages_at(&safehouse, nine()).unwrap();
    let state = Newest {
        position: messages.newest,
    };
    let opened = Input::Messages(MailInput::Scope {
        scope: Scope::Safehouse {
            id: safehouse.clone(),
        },
        said: ScopeSaid::Message(StreamMessage::Snapshot(Snapshot {
            run: RunId::from_random_bits(FIRST_RUN),
            revision: Revision::new(1),
            state,
        })),
    });
    let asked = asks(&mut app, opened);
    let asked = asked.iter().find_map(|effect| match effect {
        Effect::AskMessages { question, .. } => Some(*question),
        _ => None,
    });
    let asked = asked.expect("the messages are asked for");
    asks(&mut app, show(Screen::Workspace));
    let answer = said_of_the_mail(&mut app, |input| match input {
        MailInput::Messages {
            question, answer, ..
        } if *question == asked => Some(answer.clone()),
        _ => None,
    });
    assert!(is_not_now(answer.await.as_ref().err()));

    let up_to = messages.newest;
    asks(&mut app, show(Screen::WalkieTalkie));
    // They came after all.
    asks(
        &mut app,
        Input::Messages(MailInput::Messages {
            question: asked,
            safehouse: safehouse.clone(),
            answer: Ok(messages),
        }),
    );
    asks(&mut app, mail(MailCommand::OpenSelected));
    let in_view = MailCommand::InView {
        safehouse,
        up_to,
        whole: std::collections::BTreeSet::new(),
    };
    let read = asks(&mut app, mail(in_view));
    let marked = read.iter().find_map(|effect| match effect {
        Effect::MarkMail { question, .. } => Some(*question),
        _ => None,
    });
    let marked = marked.expect("it is marked as read");
    asks(&mut app, show(Screen::Workspace));
    let answer = said_of_the_mail(&mut app, |input| match input {
        MailInput::Marked {
            question, answer, ..
        } if *question == marked => Some(answer.clone()),
        _ => None,
    });
    assert!(is_not_now(answer.await.as_ref().err()));
}

/// Why a stream did not open or did not go on, when `input` says that.
fn refused(input: &Input) -> Option<Refusal> {
    match input {
        Input::StreamRefused(refusal)
        | Input::FleetRefused(refusal)
        | Input::LayoutsRefused(refusal)
        | Input::FilesRefused { refusal, .. } => Some(*refusal),
        _ => None,
    }
}

/// A daemon whose streams say as much as a test has them say.
struct Talking {
    server: ControlServer,
    rows: MemoryRows,
    fleet: Publisher<DirectoryChange>,
    keeping: Keeping,
    files: SubjectPublisher<WorktreeFiles>,
    socket: std::path::PathBuf,
    _dir: TempDir,
}

const LISTED: &str = "/work/one";

impl Talking {
    fn start() -> Self {
        let dir = TempDir::new().unwrap();
        let socket = dir.path().join("daemon.sock");
        let rows = MemoryRows::new(stated(vec![row("one")]));
        let memory = Memory {
            row_sources: BTreeMap::from([(
                SourceId::new("rows"),
                Titled::new("Rows", rows.clone()),
            )]),
            forges: BTreeMap::new(),
            clones: MemoryClones::default(),
            stores: MemoryStores::new(),
        };
        let run = RunId::from_random_bits(FIRST_RUN);
        let (review, _events) = ReviewServer::start(memory, run, LONGEST_MESSAGE);
        let (closed, _) = tokio::sync::mpsc::unbounded_channel();
        let layout = WorkspaceLayout {
            root: PaneTree::Pane(Pane {
                id: PaneId(1),
                tabs: vec![tab_of(&one())],
            }),
            ..WorkspaceLayout::new("widgets/one".parse().unwrap())
        };
        let keeping = Keeping {
            layout: Arc::new(Mutex::new(layout)),
            closed,
            changes: Publisher::new(),
            layouts: SubjectPublisher::new(),
        };
        let fleet = Publisher::new();
        let files = SubjectPublisher::new();
        let mut plane = ControlPlane::new(ControlServerConfiguration::default());
        plane.prove_with(NoAgentAsks);
        plane.mount(review.clone()).unwrap();
        plane.mount_subject(review.inboxes()).unwrap();
        plane.mount(OneProject(fleet.clone())).unwrap();
        plane.mount(keeping.clone()).unwrap();
        plane.mount_subject(keeping.clone()).unwrap();
        let listing = Listing {
            was_asked: true.into(),
            changes: files.clone(),
        };
        plane.mount_subject(listing).unwrap();
        Self {
            server: ControlServer::start(plane, UnixListener::bind(&socket).unwrap()),
            rows,
            fleet,
            keeping,
            files,
            socket,
            _dir: dir,
        }
    }

    /// Follows the stream of `effect`, for an app that takes messages of this many bytes.
    fn follow(
        &self,
        effect: Effect,
        largest_message: usize,
    ) -> (Effects, UnboundedReceiver<Arrived>) {
        let configuration = FollowConfiguration {
            largest_message,
            ..at_once(&self.socket)
        };
        let (effects, inputs) = follow::start(configuration).unwrap();
        effects.run(effect);
        (effects, inputs)
    }

    /// Says more than 4 KiB at once on the stream of `effect`.
    fn says_too_much(&self, effect: &Effect) {
        let long = "x".repeat(5000);
        let revision = Revision::new(2);
        match effect {
            Effect::Follow { .. } => self.rows.state(stated(vec![row("one"), row(&long)])),
            Effect::FollowFleet => {
                let project = Project {
                    name: "gadgets".parse().unwrap(),
                    factory: "acme".parse().unwrap(),
                    aliases: Vec::new(),
                    repositories: vec![widgets()],
                    default_repositories: Vec::new(),
                    codes: BTreeMap::new(),
                    directory: Some(format!("/work/{long}").into()),
                };
                let changed = DirectoryChange::ProjectChanged { project };
                self.fleet.publish(revision, changed);
            }
            Effect::FollowLayouts => {
                let closed = (0..1000).map(|at| SessionId::from(format!("{at:08x}").as_str()));
                let closed: Vec<SessionId> = closed.collect();
                let closed: Vec<&SessionId> = closed.iter().collect();
                self.keeping.change(2, &[&one()], &closed);
            }
            Effect::FollowFiles { .. } => {
                let changed = FileListChange::Moved {
                    added: vec![long],
                    gone: Vec::new(),
                    left_out: 0,
                };
                let path = LISTED.into();
                self.files.publish(&FilesIn { path }, revision, changed);
            }
            other => panic!("no stream of a test: {other:?}"),
        }
    }
}

fn streams() -> [Effect; 4] {
    [
        Effect::Follow {
            unread: UnreadCounts::default(),
        },
        Effect::FollowFleet,
        Effect::FollowLayouts,
        Effect::FollowFiles {
            worktrees: vec![LISTED.to_owned()],
        },
    ]
}

async fn next_input(inputs: &mut UnboundedReceiver<Arrived>) -> Input {
    let arrived = tokio::time::timeout(PATIENCE, inputs.next()).await;
    match arrived.expect("in time").expect("the tasks run").input {
        Input::With { said, .. } => *said,
        said => said,
    }
}

#[tokio::test]
async fn a_change_is_asked_for_again_until_the_daemon_knows_who_asks() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let rows = MemoryRows::new(stated(vec![row_on_the_branch("one")]));
    let feed = MemoryFeed::new(forge(), [pull_request()]);
    let review = review_over(FIRST_RUN, &rows, &feed, &MemoryClones::default());
    let mut plane = ControlPlane::new(ControlServerConfiguration::default());
    plane.prove_with(NotKnownAtFirst::default());
    plane.mount(review.clone()).unwrap();
    plane.mount_subject(review.inboxes()).unwrap();
    plane.mount_subject(review).unwrap();
    let server = ControlServer::start(plane, UnixListener::bind(&socket).unwrap());
    let (effects, mut inputs) = follow::start(at_once(&socket)).unwrap();

    effects.run(Effect::LookAt {
        changes: vec![ChangeRef {
            repository: widgets(),
            branch: BRANCH.to_owned(),
        }],
        unread: UnreadCounts::default(),
    });

    for _ in 0..2 {
        let said = next_input(&mut inputs).await;
        let Input::ChangeRefused { refusal, .. } = said else {
            panic!("the daemon does not know who asks: {said:?}");
        };
        assert_eq!(refusal, Refusal::Closed, "it is tried again");
    }
    let said = next_input(&mut inputs).await;
    assert!(matches!(said, Input::Change { .. }), "{said:?}");
    server.stop().await;
}

/// The app would try again after a millisecond.
async fn is_not_opened_again(inputs: &mut UnboundedReceiver<Arrived>) {
    let again = tokio::time::timeout(Duration::from_millis(200), inputs.next()).await;
    assert!(again.is_err(), "it would say as much again: {again:?}");
}

#[tokio::test]
async fn a_stream_that_opens_with_too_much_is_said_and_not_opened_again() {
    let daemon = Talking::start();
    for effect in streams() {
        let (_effects, mut inputs) = daemon.follow(effect.clone(), 16);
        let first = next_input(&mut inputs).await;
        assert_eq!(refused(&first), Some(Refusal::TooLarge), "{effect:?}");
        is_not_opened_again(&mut inputs).await;
    }
    daemon.server.stop().await;
}

#[tokio::test]
async fn an_open_stream_that_says_too_much_is_said_and_not_opened_again() {
    let daemon = Talking::start();
    for effect in streams() {
        let (_effects, mut inputs) = daemon.follow(effect.clone(), 4096);
        let first = next_input(&mut inputs).await;
        assert_eq!(refused(&first), None, "it opened: {effect:?}");
        daemon.says_too_much(&effect);
        let refusal = loop {
            match next_input(&mut inputs).await {
                Input::StreamEnded | Input::FleetEnded | Input::LayoutsEnded => {
                    panic!("the window would follow it again: {effect:?}")
                }
                said => {
                    if let Some(refusal) = refused(&said) {
                        break refusal;
                    }
                }
            }
        };
        assert_eq!(refusal, Refusal::TooLarge, "{effect:?}");
        is_not_opened_again(&mut inputs).await;
    }
    daemon.server.stop().await;
}

/// Has `server` stop once the stream of `effect` opened, and checks when that is said to have ended.
async fn ends_after_the_first_wait(server: ControlServer, socket: &Path, effect: Effect) {
    let first_wait = Duration::from_millis(300);
    let configuration = FollowConfiguration {
        first_wait,
        ..at_once(socket)
    };
    let (effects, mut inputs) = follow::start(configuration).unwrap();
    effects.run(effect.clone());
    let mut next = async || {
        let arrived = tokio::time::timeout(PATIENCE, inputs.next()).await;
        let arrived = arrived.expect("in time").expect("the tasks run");
        match arrived.input {
            Input::With { said, .. } => (*said, arrived.at),
            said => (said, arrived.at),
        }
    };
    let (first, opened) = next().await;
    let is_open = matches!(
        first,
        Input::Review(_) | Input::Fleet(_) | Input::Layouts(_) | Input::Change { .. }
    );
    assert!(is_open, "{first:?}");
    server.stop().await;
    let ended = loop {
        let (said, at) = next().await;
        if let Input::StreamEnded
        | Input::FleetEnded
        | Input::LayoutsEnded
        | Input::ChangeEnded { .. } = said
        {
            break at;
        }
    };
    let after = (ended - opened).to_std().unwrap();
    assert!(after >= first_wait, "{after:?}: {effect:?}");
}

/// The window opens one that ended again at once, and a daemon that stops brings each its whole state before it ends it.
#[tokio::test]
async fn a_stream_that_ends_as_soon_as_it_is_open_is_not_opened_over_and_over() {
    let [inbox, fleet, layouts, _] = streams();
    for effect in [inbox, fleet, layouts] {
        let daemon = Talking::start();
        ends_after_the_first_wait(daemon.server, &daemon.socket, effect).await;
    }
}

#[tokio::test]
async fn the_stream_of_a_change_that_ends_as_soon_as_it_is_open_is_not_opened_over_and_over() {
    let dir = TempDir::new().unwrap();
    let socket = dir.path().join("daemon.sock");
    let rows = MemoryRows::new(stated(vec![row_on_the_branch("one")]));
    let feed = MemoryFeed::new(forge(), [pull_request()]);
    let clones = MemoryClones::new([held_head()]);
    let server = serve_with_clones(&socket, FIRST_RUN, &rows, &feed, &clones);
    // Once it is on the screen, review knows it.
    let mut app = App::open(&socket);
    app.until(|view| matches!(view.change, ChangeView::Files(_)))
        .await;

    let looks = Effect::LookAt {
        changes: vec![ChangeRef {
            repository: widgets(),
            branch: BRANCH.to_owned(),
        }],
        unread: UnreadCounts::default(),
    };
    ends_after_the_first_wait(server, &socket, looks).await;
}

/// An app whose inbox said too much, and would say little now.
async fn app_that_heard_too_much(daemon: &Talking) -> App {
    let mut app = App::follow(FollowConfiguration {
        largest_message: 4096,
        ..at_once(&daemon.socket)
    });
    app.until(|view| view.connection == Connection::Live).await;
    let follows = Effect::Follow {
        unread: UnreadCounts::default(),
    };
    daemon.says_too_much(&follows);
    app.until(|view| view.connection == Connection::TooLarge)
        .await;
    daemon.rows.state(stated(vec![row("two")]));
    app
}

#[tokio::test]
async fn an_inbox_that_said_too_much_is_followed_again_when_i_choose_the_other_head() {
    let daemon = Talking::start();
    let mut app = app_that_heard_too_much(&daemon).await;
    let counts = UnreadCounts::Here;
    let chooses = InboxCommand::CountUnread { counts };
    app.take(Input::Command(Command::Inbox(chooses)), nine());
    let view = app.until(|view| titles(view) == ["two"]).await;
    assert_eq!(view.connection, Connection::Live);
    daemon.server.stop().await;
}

#[tokio::test]
async fn an_inbox_that_said_too_much_is_followed_again_when_i_refresh() {
    let daemon = Talking::start();
    let mut app = app_that_heard_too_much(&daemon).await;
    app.take(
        Input::Command(Command::Shell(ShellCommand::Refresh)),
        nine(),
    );
    let view = app.until(|view| titles(view) == ["two"]).await;
    assert_eq!(view.connection, Connection::Live);
    daemon.server.stop().await;
}
