//! A daemon with one session, which answers what a test tells it to, and says what it was asked.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use komrade_control_api::{Actor, Feature, OperationRequest, Revision, RunId, Snapshot, Token};
use komrade_control_server::{
    ControlPlane as Served, ControlServer, ControlServerConfiguration, FeatureServer, MayFollow,
    NotProven, Proofs, Publisher, Reply, SnapshotError,
};
use komrade_fleet_client::{Directory, DirectoryChange, Fleet, Mesh, Project};
use komrade_kernel::SessionAddress;
use komrade_review_api::{
    DraftError, Inbox, InboxChange, ItemText, ReadItemText, ReadItemTextError, ReplyToThread,
    ResolveThread, Review, ReviewOperation,
};
use komrade_sessions_api::{
    EndSession, EndSessionError, EndSessionWithWorktree, OpenTerminal, Opened, Place, ReadTerminal,
    RenameSession, RenameSessionError, ReportAgent, Reported, Running, Screen, Session, SessionId,
    SessionList, SessionListChange, SessionRole, SessionToken, Sessions, SessionsOperation,
    SetMainSession, StartSession, StartSessionError, StartSessionInWorktree, StartSessionWithAgent,
    StartTerminal, StartedTerminal, TakeAgentStart, TakeAgentStartError, TakeSessionToken,
    TerminalOf, TerminalOutcome, TerminalState, Timestamp, WhatRuns, WhoAmI, WorkToLose,
};
use komrade_start_api::{
    Start, StartOperation, StartWithSessionError, StartWorkspaceWithSession, StartedWithSession,
};
use komrade_walkie_talkie_api::{
    Check, CheckError, Checked, Delivery, DeliveryError, DeliveryPrinted, ListError,
    ListSafehouses, ListedSafehouses, MyMail, MyMailChange, Reply as ReplyToMessage, Send,
    SendError, Sent, TakeDelivery, WaitToWake, Wake, WalkieTalkie, WalkieTalkieOperation,
};
use komrade_workspaces_api::{
    ArchiveWorkspace, Consent, Contents, EndWorkspaceError, Ended, ProjectStatus, Proposals,
    ProposeWorkspace, RemoveWorkspace, RenameWorkspace, RenameWorkspaceError, StartWorkspaceError,
    Tree, TreeChange, Workspace, WorkspaceAddress, Workspaces, WorkspacesOperation,
};
use tokio::net::UnixListener;

use crate::cmd::workspace::named::workspaces_of;
use crate::local_daemon::tests::at;
use crate::local_daemon::{ControlPlane, SocketArgs};

/// What the session of the daemon proves with who it is. No other token holds.
pub const TOKEN_OF_THE_SESSION: &str = "a1b2c3d4.5f0c";
/// A token of which the fake daemon cannot say whether it holds.
pub const TOKEN_NOT_CHECKED: &str = "a1b2c3d4.60";
/// A token whose check never ends.
pub const TOKEN_THAT_HANGS: &str = "a1b2c3d4.61";

/// The session of the daemon, which lives in `place`, in a worktree that was made for it.
pub fn session_in(place: Place) -> Session {
    Session {
        id: "a1b2c3d4".into(),
        place,
        name: "login".to_owned(),
        terminal: "login".to_owned(),
        state: TerminalState::Live,
        directory: "/git/login".into(),
        branch: Some("login".to_owned()),
        prompt: None,
        started_at: Timestamp::UNIX_EPOCH,
        agent: None,
        conversation: None,
        role: komrade_sessions_api::SessionRole::Other,
    }
}

/// That the worktree of the session holds `uncommitted` files.
pub fn holding(uncommitted: usize) -> EndSessionError {
    EndSessionError::WorkWouldBeLost {
        directory: "/git/login".into(),
        lose: Box::new(WorkToLose {
            uncommitted,
            ..WorkToLose::default()
        }),
    }
}

/// A machine with no factory and no project.
pub fn empty_fleet() -> Directory {
    Directory {
        this_machine: "laptop".parse().unwrap(),
        me: "tom".parse().unwrap(),
        machines: Vec::new(),
        factories: Vec::new(),
        projects: Vec::new(),
        mesh: Mesh::Local,
    }
}

/// A machine with the project `name`, which is also called `alias`.
pub fn fleet_with(name: &str, alias: &str) -> Directory {
    Directory {
        projects: vec![Project {
            name: name.parse().unwrap(),
            factory: "acme".parse().unwrap(),
            aliases: vec![alias.parse().unwrap()],
            repositories: vec![],
            default_repositories: vec![],
            codes: Default::default(),
            directory: None,
        }],
        ..empty_fleet()
    }
}

/// What a daemon has, and what it answers to whoever starts a workspace.
pub struct Answers {
    pub session: Session,
    /// The sessions next to that one.
    pub others: Vec<Session>,
    /// Why no session is renamed. None when each one is.
    pub not_renamed: Option<RenameSessionError>,
    /// None when the daemon does not say its projects.
    pub fleet: Option<Directory>,
    pub tree: Tree,
    /// How many times the tree is read while the workspaces of its projects are not known yet.
    pub reads_for: usize,
    /// The fleet until the tree was read once more than that: it has the repositories of no clone yet.
    pub fleet_at_first: Option<Directory>,
    pub proposed: Result<Proposals, StartWorkspaceError>,
    /// None when no workspace is to be started.
    pub started: Option<Result<Workspace, StartWorkspaceError>>,
    pub terminals: Terminals,
    /// What review answers to whoever reads the text of a number. None when the daemon serves no review.
    pub text: Option<Result<ItemText, ReadItemTextError>>,
    /// Why review resolves no comment and takes no reply. None when nobody is to ask for that.
    pub unresolved: Option<DraftError>,
    /// What the Walkie Talkie answers. None when the daemon serves none.
    pub mail: Option<Mail>,
}

/// What the Walkie Talkie answers, each time it is asked.
pub struct Mail {
    pub sent: Result<Sent, SendError>,
    pub checked: Result<Checked, CheckError>,
    pub listed: Result<ListedSafehouses, ListError>,
    pub delivered: Result<Delivery, DeliveryError>,
    /// What whoever waits to wake the agent is answered, one after the other.
    pub wakes: Vec<Result<Wake, DeliveryError>>,
}

impl Default for Mail {
    fn default() -> Self {
        Self {
            sent: Err(SendError::NoAddress),
            checked: Err(CheckError::NoAddress),
            listed: Err(ListError::NoAddress),
            delivered: Err(DeliveryError::NotASession),
            wakes: Vec::new(),
        }
    }
}

/// Whether the daemon starts the session of a workspace that it makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminals {
    Start,
    /// It says that its workspaces or its sessions do not run.
    Unavailable,
    /// It makes the workspace alone.
    NotStarted,
    /// It starts each, and no agent in it.
    WithoutAgent,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            session: session_in(Place::Free),
            others: Vec::new(),
            not_renamed: None,
            fleet: Some(empty_fleet()),
            tree: Tree::default(),
            reads_for: 0,
            fleet_at_first: None,
            proposed: Ok(Proposals::default()),
            started: None,
            terminals: Terminals::Start,
            text: None,
            unresolved: None,
            mail: None,
        }
    }
}

impl Answers {
    fn sessions(&self) -> impl Iterator<Item = &Session> {
        std::iter::once(&self.session).chain(&self.others)
    }
}

/// What it answers, and what it was asked.
struct Exchange {
    answers: Answers,
    with_worktree: Mutex<VecDeque<Result<(), EndSessionError>>>,
    of_workspace: Mutex<VecDeque<Result<Ended, EndWorkspaceError>>>,
    asked: Mutex<Vec<String>>,
    /// How often the tree was read.
    tree_read: AtomicUsize,
    reported_as: Mutex<Vec<&'static str>>,
    wakes: Mutex<VecDeque<Result<Wake, DeliveryError>>>,
}

impl Exchange {
    fn ask(&self, asked: impl Into<String>) {
        self.asked.lock().unwrap().push(asked.into());
    }
}

struct FakeSessions(Arc<Exchange>, Publisher<SessionListChange>);

/// The address of `session`, when it is in a workspace.
fn address_of(session: &Session) -> Option<SessionAddress> {
    let Place::Workspace { workspace } = &session.place else {
        return None;
    };
    Some(SessionAddress {
        session: session.name.parse().unwrap(),
        workspace: workspace.clone(),
    })
}

struct FakeProofs(Arc<Exchange>);

impl Proofs for FakeProofs {
    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        match token.reveal() {
            TOKEN_OF_THE_SESSION => {}
            TOKEN_NOT_CHECKED => {
                return Err(NotProven::NotKnown {
                    reason: "the fake daemon cannot read its sessions".to_owned(),
                });
            }
            TOKEN_THAT_HANGS => std::future::pending().await,
            _ => {
                return Err(NotProven::DoesNotHold {
                    reason: "the fake daemon knows another token".to_owned(),
                });
            }
        }
        let session = &self.0.answers.session;
        Ok(Actor::Session {
            id: session.id.clone(),
            address: address_of(session),
        })
    }

    async fn who_runs(&self, _: u32) -> Result<Option<Actor>, NotProven> {
        Ok(None)
    }
}

impl FeatureServer for FakeSessions {
    type Feature = Sessions;

    async fn carry_out(&self, actor: Actor, operation: SessionsOperation) -> Reply {
        let session = self.0.answers.session.clone();
        let of = |id: &SessionId| {
            let found = self.0.answers.sessions().find(|it| it.id == *id);
            found.expect("a session of the fake daemon").clone()
        };
        match operation {
            SessionsOperation::StartSession(start) => {
                self.0.ask(serde_json::to_string(&start).unwrap());
                Reply::of::<StartSession>(Ok(session))
            }
            SessionsOperation::StartSessionWithAgent(start) => {
                self.0.ask(serde_json::to_string(&start).unwrap());
                Reply::of::<StartSessionWithAgent>(Ok(session))
            }
            SessionsOperation::StartSessionInWorktree(start) => {
                let prompt = start.prompt.unwrap_or_default();
                self.0.ask(format!("a worktree for `{prompt}`"));
                Reply::of::<StartSessionInWorktree>(Ok(session))
            }
            SessionsOperation::OpenTerminal(open) => {
                let shown = match open.of {
                    TerminalOf::Session { id } => format!("the session `{id}`"),
                    TerminalOf::Terminal { name } => format!("the terminal `{}`", name.as_str()),
                    TerminalOf::Shell { directory } => {
                        format!("the shell in `{}`", directory.display())
                    }
                };
                let at = open.client.map(|it| format!(" at `{}`", it.as_str()));
                let at = at.unwrap_or_default();
                self.0.ask(format!("show {shown}{at}"));
                Reply::of::<OpenTerminal>(Ok(Opened::Shown))
            }
            SessionsOperation::StartTerminal(start) => {
                self.0.ask(format!("start the terminal of `{}`", start.id));
                Reply::of::<StartTerminal>(Ok(StartedTerminal {
                    session: of(&start.id),
                    outcome: TerminalOutcome::Ran,
                }))
            }
            SessionsOperation::RenameSession(rename) => {
                self.0
                    .ask(format!("rename `{}` to `{}`", rename.id, rename.name));
                let renamed = Session {
                    name: rename.name.to_string(),
                    ..of(&rename.id)
                };
                let refused = self.0.answers.not_renamed.clone();
                Reply::of::<RenameSession>(refused.map_or(Ok(renamed), Err))
            }
            SessionsOperation::SetMainSession(set) => {
                self.0.ask(format!("name `{}` the main session", set.id));
                Reply::of::<SetMainSession>(Ok(Session {
                    role: SessionRole::Main,
                    ..of(&set.id)
                }))
            }
            SessionsOperation::ReadTerminal(read) => {
                self.0.ask(format!("read `{}`", read.terminal.as_str()));
                let text = "one\ntwo\nthree\n\n".to_owned();
                Reply::of::<ReadTerminal>(Ok(Screen { text }))
            }
            SessionsOperation::WhatRuns(what) => {
                self.0.ask(format!("what runs in `{}`", what.id));
                Reply::of::<WhatRuns>(Ok(Running::Nothing))
            }
            SessionsOperation::EndSession(end) => {
                self.0.ask(format!("end `{}`", end.id));
                Reply::of::<EndSession>(Ok(of(&end.id)))
            }
            SessionsOperation::EndSessionWithWorktree(end) => {
                let lose = end.lose.map_or(0, |lose| lose.uncommitted);
                self.0
                    .ask(format!("end `{}` and its worktree, losing {lose}", end.id));
                let answer = self.0.with_worktree.lock().unwrap().pop_front();
                Reply::of::<EndSessionWithWorktree>(
                    answer
                        .expect("an answer that the test gave")
                        .map(|()| session),
                )
            }
            SessionsOperation::ReportAgent(report) => {
                self.0.reported_as.lock().unwrap().push(match actor {
                    Actor::Me => "me",
                    Actor::Session { .. } => "session",
                });
                self.0.ask(serde_json::to_string(&report).unwrap());
                Reply::of::<ReportAgent>(Ok(Reported::Changed))
            }
            SessionsOperation::TakeAgentStart(take) => {
                self.0.ask(serde_json::to_string(&take).unwrap());
                Reply::of::<TakeAgentStart>(Err(TakeAgentStartError::NothingAsked))
            }
            SessionsOperation::TakeSessionToken(_) => {
                Reply::of::<TakeSessionToken>(Ok(SessionToken {
                    token: Token::new(TOKEN_OF_THE_SESSION).unwrap(),
                    address: address_of(&session),
                }))
            }
            SessionsOperation::WhoAmI(_) => Reply::of::<WhoAmI>(Ok(actor)),
            other => panic!("the fake daemon has no answer to {other:?}"),
        }
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<SessionList>, SnapshotError> {
        Ok(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::INITIAL,
            state: SessionList {
                sessions: self.0.answers.sessions().cloned().collect(),
                terminals: Vec::new(),
            },
        })
    }

    fn publisher(&self) -> &Publisher<SessionListChange> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

struct FakeWorkspaces(Arc<Exchange>, Publisher<TreeChange>);

/// The end of `workspace`, with what was agreed to for it.
fn ending(does: &str, workspace: &WorkspaceAddress, consent: &Consent) -> String {
    let mut asked = format!("{does} `{workspace}`");
    for session in &consent.end_sessions {
        asked.push_str(&format!(", ending `{session}`"));
    }
    for path in &consent.lose_work {
        asked.push_str(&format!(", losing `{}`", path.display()));
    }
    asked
}

impl FeatureServer for FakeWorkspaces {
    type Feature = Workspaces;

    async fn carry_out(&self, _: Actor, operation: WorkspacesOperation) -> Reply {
        match operation {
            WorkspacesOperation::RemoveWorkspace(remove) => {
                self.0
                    .ask(ending("remove", &remove.workspace, &remove.consent));
                let answer = self.0.of_workspace.lock().unwrap().pop_front();
                Reply::of::<RemoveWorkspace>(answer.expect("an answer that the test gave"))
            }
            WorkspacesOperation::ArchiveWorkspace(archive) => {
                self.0
                    .ask(ending("archive", &archive.workspace, &archive.consent));
                let answer = self.0.of_workspace.lock().unwrap().pop_front();
                Reply::of::<ArchiveWorkspace>(answer.expect("an answer that the test gave"))
            }
            WorkspacesOperation::RenameWorkspace(rename) => {
                let RenameWorkspace { workspace, title } = rename;
                self.0.ask(format!("call `{workspace}` \"{title}\""));
                let found = workspaces_of(&self.0.answers.tree).find(|it| it.address == workspace);
                let renamed = match found {
                    None => Err(RenameWorkspaceError::UnknownWorkspace { workspace }),
                    Some(_) if title.is_empty() => Err(RenameWorkspaceError::NoTitle),
                    Some(found) => Ok(Workspace {
                        title,
                        ..found.clone()
                    }),
                };
                Reply::of::<RenameWorkspace>(renamed)
            }
            WorkspacesOperation::ProposeWorkspace(propose) => {
                self.0.ask(serde_json::to_string(&propose).unwrap());
                let Answers {
                    reads_for,
                    proposed,
                    ..
                } = &self.0.answers;
                // One time longer than the tree says so: the two are asked one after the other.
                let is_reading =
                    *reads_for > 0 && self.0.tree_read.load(Ordering::SeqCst) <= reads_for + 1;
                Reply::of::<ProposeWorkspace>(if is_reading {
                    Err(StartWorkspaceError::NotLoaded {
                        project: propose.project,
                    })
                } else {
                    proposed.clone()
                })
            }
            other => panic!("the fake daemon has no answer to {other:?}"),
        }
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<Tree>, SnapshotError> {
        let mut tree = self.0.answers.tree.clone();
        if self.0.tree_read.fetch_add(1, Ordering::SeqCst) < self.0.answers.reads_for {
            for project in &mut tree.projects {
                project.status = ProjectStatus::Reading;
                project.contents = Contents::default();
            }
        }
        Ok(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::INITIAL,
            state: tree,
        })
    }

    fn publisher(&self) -> &Publisher<TreeChange> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

/// What starts a workspace with its session.
struct FakeStart(Arc<Exchange>, Publisher<()>);

impl FeatureServer for FakeStart {
    type Feature = Start;

    async fn carry_out(&self, _: Actor, operation: StartOperation) -> Reply {
        let StartOperation::StartWorkspaceWithSession(start) = operation;
        self.0.ask(serde_json::to_string(&start).unwrap());
        let answers = &self.0.answers;
        let session = answers.session.clone();
        let made = answers.started.clone();
        let error = match answers.terminals {
            Terminals::Start => None,
            Terminals::Unavailable => return Reply::unavailable(),
            Terminals::NotStarted => Some(StartSessionError::NotStarted {
                reason: "no tmux".to_owned(),
            }),
            Terminals::WithoutAgent => Some(StartSessionError::AgentNotStarted {
                id: session.id.clone(),
                reason: "no claude".to_owned(),
            }),
        };
        let answer = match (made.expect("an answer that the test gave"), error) {
            (Err(error), _) => Err(StartWithSessionError::NotMade {
                error: Box::new(error),
            }),
            (Ok(workspace), _) if workspace.directory.is_none() => {
                Err(StartWithSessionError::NoDirectory {
                    workspace: Box::new(workspace),
                })
            }
            (Ok(workspace), Some(error)) => Err(StartWithSessionError::SessionNotStarted {
                workspace: Box::new(workspace),
                error,
            }),
            (Ok(workspace), None) => Ok(StartedWithSession { workspace, session }),
        };
        Reply::of::<StartWorkspaceWithSession>(answer)
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::No
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<()>, SnapshotError> {
        Err(SnapshotError::Unavailable.into())
    }

    fn publisher(&self) -> &Publisher<()> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

/// The fleet, which only says what is declared.
struct FakeFleet(Arc<Exchange>, Directory, Publisher<DirectoryChange>);

impl FeatureServer for FakeFleet {
    type Feature = Fleet;

    async fn carry_out(&self, _: Actor, operation: <Fleet as Feature>::Operation) -> Reply {
        panic!("the fake daemon has no answer to {operation:?}")
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<Directory>, SnapshotError> {
        let Answers {
            reads_for,
            fleet_at_first,
            ..
        } = &self.0.answers;
        let is_searched = self.0.tree_read.load(Ordering::SeqCst) > *reads_for;
        let at_first = fleet_at_first.as_ref().filter(|_| !is_searched);
        Ok(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::INITIAL,
            state: at_first.unwrap_or(&self.1).clone(),
        })
    }

    fn publisher(&self) -> &Publisher<DirectoryChange> {
        &self.2
    }

    fn followers_changed(&self, _: usize) {}
}

/// Review, which only says the text of a number.
struct FakeReview(Arc<Exchange>, Publisher<InboxChange>);

impl FeatureServer for FakeReview {
    type Feature = Review;

    async fn carry_out(&self, _: Actor, operation: ReviewOperation) -> Reply {
        match operation {
            ReviewOperation::ReadItemText(read) => {
                self.0
                    .ask(serde_json::to_string(&OperationRequest::new(&read)).unwrap());
                let answer = self.0.answers.text.clone();
                Reply::of::<ReadItemText>(answer.expect("an answer that the test gave"))
            }
            ReviewOperation::ReplyToThread(reply) => {
                self.0
                    .ask(serde_json::to_string(&OperationRequest::new(&reply)).unwrap());
                let refused = self.0.answers.unresolved.clone();
                Reply::of::<ReplyToThread>(Err(refused.expect("an answer that the test gave")))
            }
            ReviewOperation::ResolveThread(resolve) => {
                self.0
                    .ask(serde_json::to_string(&OperationRequest::new(&resolve)).unwrap());
                let refused = self.0.answers.unresolved.clone();
                Reply::of::<ResolveThread>(Err(refused.expect("an answer that the test gave")))
            }
            other => panic!("the fake daemon has no answer to {other:?}"),
        }
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<Inbox>, SnapshotError> {
        Ok(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::INITIAL,
            state: Inbox::default(),
        })
    }

    fn publisher(&self) -> &Publisher<InboxChange> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

/// The Walkie Talkie, which says who asked what.
struct FakeMail(Arc<Exchange>, Publisher<MyMailChange>);

impl FeatureServer for FakeMail {
    type Feature = WalkieTalkie;

    async fn carry_out(&self, actor: Actor, operation: WalkieTalkieOperation) -> Reply {
        let mail = self.0.answers.mail.as_ref().expect("the test gave it mail");
        let who = match actor {
            Actor::Me => "me".to_owned(),
            Actor::Session { address, .. } => address.expect("an address").to_string(),
        };
        let ask = |request: String| self.0.ask(format!("{who}: {request}"));
        match operation {
            WalkieTalkieOperation::Send(send) => {
                ask(serde_json::to_string(&send).unwrap());
                Reply::of::<Send>(mail.sent.clone())
            }
            WalkieTalkieOperation::Reply(reply) => {
                ask(serde_json::to_string(&reply).unwrap());
                Reply::of::<ReplyToMessage>(mail.sent.clone())
            }
            WalkieTalkieOperation::Check(check) => {
                ask(serde_json::to_string(&check).unwrap());
                Reply::of::<Check>(mail.checked.clone())
            }
            WalkieTalkieOperation::Safehouses(list) => {
                ask(serde_json::to_string(&list).unwrap());
                Reply::of::<ListSafehouses>(mail.listed.clone())
            }
            WalkieTalkieOperation::TakeDelivery(take) => {
                ask(serde_json::to_string(&take).unwrap());
                Reply::of::<TakeDelivery>(mail.delivered.clone())
            }
            WalkieTalkieOperation::DeliveryPrinted(printed) => {
                ask(serde_json::to_string(&printed).unwrap());
                Reply::of::<DeliveryPrinted>(Ok(()))
            }
            WalkieTalkieOperation::WaitToWake(wait) => {
                ask(serde_json::to_string(&wait).unwrap());
                let mut wakes = self.0.wakes.lock().unwrap();
                let wake = wakes
                    .pop_front()
                    .expect("another answer to who waits to wake");
                Reply::of::<WaitToWake>(wake)
            }
            other @ (WalkieTalkieOperation::Read(_)
            | WalkieTalkieOperation::WaitForMail(_)
            | WalkieTalkieOperation::Messages(_)
            | WalkieTalkieOperation::Mark(_)) => {
                panic!("the fake daemon has no answer to {other:?}")
            }
        }
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::No
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<MyMail>, SnapshotError> {
        panic!("nobody follows the mail of the fake daemon")
    }

    fn publisher(&self) -> &Publisher<MyMailChange> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

/// The daemon, for as long as it is held.
pub struct FakeDaemon {
    pub plane: ControlPlane,
    exchange: Arc<Exchange>,
    _server: ControlServer,
    directory: tempfile::TempDir,
}

impl FakeDaemon {
    /// It has `session`, and gives these answers, in order, to whoever ends it with its worktree, and to whoever
    /// archives or removes a workspace.
    pub fn start(
        session: Session,
        with_worktree: impl IntoIterator<Item = Result<(), EndSessionError>>,
        of_workspace: impl IntoIterator<Item = Result<Ended, EndWorkspaceError>>,
    ) -> Self {
        let answers = Answers {
            session,
            ..Answers::default()
        };
        Self::serving(answers, with_worktree, of_workspace)
    }

    /// It has what `answers` say, and nobody ends anything there.
    pub fn with(answers: Answers) -> Self {
        Self::serving(answers, [], [])
    }

    /// It has what `answers` say, and gives these answers, as [`start`](Self::start) does.
    pub fn serving(
        answers: Answers,
        with_worktree: impl IntoIterator<Item = Result<(), EndSessionError>>,
        of_workspace: impl IntoIterator<Item = Result<Ended, EndWorkspaceError>>,
    ) -> Self {
        let wakes = answers.mail.as_ref().map(|it| it.wakes.clone());
        let exchange = Arc::new(Exchange {
            wakes: Mutex::new(wakes.unwrap_or_default().into()),
            answers,
            with_worktree: Mutex::new(with_worktree.into_iter().collect()),
            of_workspace: Mutex::new(of_workspace.into_iter().collect()),
            asked: Mutex::default(),
            tree_read: AtomicUsize::new(0),
            reported_as: Mutex::default(),
        });
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("daemon.sock");
        let mut served = Served::new(ControlServerConfiguration::default());
        let sessions = FakeSessions(Arc::clone(&exchange), Publisher::new());
        let workspaces = FakeWorkspaces(Arc::clone(&exchange), Publisher::new());
        served.mount(sessions).unwrap();
        served.prove_with(FakeProofs(Arc::clone(&exchange)));
        served.mount(workspaces).unwrap();
        if let Some(fleet) = &exchange.answers.fleet {
            let fleet = FakeFleet(Arc::clone(&exchange), fleet.clone(), Publisher::new());
            served.mount(fleet).unwrap();
        }
        let start = FakeStart(Arc::clone(&exchange), Publisher::new());
        served.mount(start).unwrap();
        if exchange.answers.text.is_some() || exchange.answers.unresolved.is_some() {
            let review = FakeReview(Arc::clone(&exchange), Publisher::new());
            served.mount(review).unwrap();
        }
        if exchange.answers.mail.is_some() {
            let mail = FakeMail(Arc::clone(&exchange), Publisher::new());
            served.mount(mail).unwrap();
        }
        Self {
            plane: ControlPlane::at(at(&socket)).unwrap(),
            exchange,
            _server: ControlServer::start(served, UnixListener::bind(&socket).unwrap()),
            directory,
        }
    }

    /// Where it listens, for a command that is run whole.
    pub fn socket(&self) -> SocketArgs {
        at(&self.directory.path().join("daemon.sock"))
    }

    /// Who reported of an agent, in order.
    pub fn reported_as(&self) -> Vec<&'static str> {
        self.exchange.reported_as.lock().unwrap().clone()
    }

    /// What it was asked to do, in order.
    pub fn asked(&self) -> Vec<String> {
        self.exchange.asked.lock().unwrap().clone()
    }
}
