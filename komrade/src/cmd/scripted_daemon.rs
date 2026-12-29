//! A daemon with one session, which answers what a test tells it to, and says what it was asked.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use komrade_control_api::{Actor, Feature, OperationRequest, Revision, RunId, Snapshot, Token};
use komrade_control_server::{
    ControlPlane as Served, ControlServer, ControlServerConfiguration, FeatureServer, MayFollow,
    NotProven, Proofs, Publisher, Reply, SnapshotError,
};
use komrade_fleet_client::{Directory, DirectoryChange, Fleet, Mesh};
use komrade_kernel::SessionAddress;
use komrade_review_api::{
    Inbox, InboxChange, ItemText, ReadItemText, ReadItemTextError, Review, ReviewOperation,
};
use komrade_sessions_api::{
    EndSession, EndSessionError, EndSessionWithWorktree, OpenTerminal, Opened, Place, ReadTerminal,
    RenameSession, ReportAgent, Reported, Screen, Session, SessionId, SessionList,
    SessionListChange, SessionToken, Sessions, SessionsOperation, StartSession, StartSessionError,
    StartSessionInWorktree, StartSessionWithAgent, StartTerminal, StartedTerminal, TakeAgentStart,
    TakeAgentStartError, TakeSessionToken, TerminalOf, TerminalOutcome, TerminalState, Timestamp,
    WhoAmI, WorkToLose,
};
use komrade_walkie_talkie_api::{
    Ask, Check, CheckError, Checked, ListError, ListSafehouses, ListedSafehouses, MyMail,
    MyMailChange, Reply as ReplyToMessage, Send, SendError, Sent, WalkieTalkie,
    WalkieTalkieOperation,
};
use komrade_workspaces_api::{
    ArchiveWorkspace, Consent, EndWorkspaceError, Ended, Proposals, ProposeWorkspace,
    RemoveWorkspace, RenameWorkspace, RenameWorkspaceError, StartWorkspace, StartWorkspaceError,
    Tree, TreeChange, Workspace, WorkspaceAddress, Workspaces, WorkspacesOperation,
};
use tokio::net::UnixListener;

use crate::cmd::local_daemon::tests::at;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs};
use crate::cmd::workspace::list::workspaces_of;

/// What the session of the daemon proves with who it is. No other token holds.
pub const TOKEN_OF_THE_SESSION: &str = "a1b2c3d4.5f0c";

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

/// What a daemon has, and what it answers to whoever starts a workspace.
pub struct Scripted {
    pub session: Session,
    /// The sessions next to that one.
    pub others: Vec<Session>,
    pub fleet: Directory,
    pub tree: Tree,
    pub proposed: Result<Proposals, StartWorkspaceError>,
    /// None when no workspace is to be started.
    pub started: Option<Result<Workspace, StartWorkspaceError>>,
    pub terminals: Terminals,
    /// What review answers to whoever reads the text of a number. None when the daemon serves no review.
    pub text: Option<Result<ItemText, ReadItemTextError>>,
    /// What the Walkie Talkie answers. None when the daemon serves none.
    pub mail: Option<Mail>,
}

/// What the Walkie Talkie answers, each time it is asked.
pub struct Mail {
    pub sent: Result<Sent, SendError>,
    pub checked: Result<Checked, CheckError>,
    pub listed: Result<ListedSafehouses, ListError>,
}

impl Default for Mail {
    fn default() -> Self {
        Self {
            sent: Err(SendError::NoAddress),
            checked: Err(CheckError::NoAddress),
            listed: Err(ListError::NoAddress),
        }
    }
}

/// Whether the daemon starts sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminals {
    Start,
    /// It says that its sessions do not run.
    Unavailable,
    /// It starts each, and no agent in it.
    WithoutAgent,
}

impl Default for Scripted {
    fn default() -> Self {
        Self {
            session: session_in(Place::Free),
            others: Vec::new(),
            fleet: empty_fleet(),
            tree: Tree::default(),
            proposed: Ok(Proposals::default()),
            started: None,
            terminals: Terminals::Start,
            text: None,
            mail: None,
        }
    }
}

impl Scripted {
    fn sessions(&self) -> impl Iterator<Item = &Session> {
        std::iter::once(&self.session).chain(&self.others)
    }
}

/// What it answers, and what it was asked.
struct Script {
    has: Scripted,
    with_worktree: Mutex<VecDeque<Result<(), EndSessionError>>>,
    of_workspace: Mutex<VecDeque<Result<Ended, EndWorkspaceError>>>,
    asked: Mutex<Vec<String>>,
}

impl Script {
    fn ask(&self, asked: impl Into<String>) {
        self.asked.lock().unwrap().push(asked.into());
    }
}

struct ScriptedSessions(Arc<Script>, Publisher<SessionListChange>);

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

struct ScriptedProofs(Arc<Script>);

impl Proofs for ScriptedProofs {
    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        if token.reveal() != TOKEN_OF_THE_SESSION {
            return Err(NotProven {
                reason: "the script knows another token".to_owned(),
            });
        }
        let session = &self.0.has.session;
        Ok(Actor::Session {
            id: session.id.clone(),
            address: address_of(session),
        })
    }
}

impl FeatureServer for ScriptedSessions {
    type Feature = Sessions;

    async fn carry_out(&self, actor: Actor, operation: SessionsOperation) -> Reply {
        let session = self.0.has.session.clone();
        let of = |id: &SessionId| {
            let found = self.0.has.sessions().find(|it| it.id == *id);
            found.expect("a session of the script").clone()
        };
        match operation {
            SessionsOperation::StartSession(start) => {
                self.0.ask(serde_json::to_string(&start).unwrap());
                match self.0.has.terminals {
                    Terminals::Unavailable => Reply::unavailable(),
                    Terminals::Start | Terminals::WithoutAgent => {
                        Reply::of::<StartSession>(Ok(session))
                    }
                }
            }
            SessionsOperation::StartSessionWithAgent(start) => {
                self.0.ask(serde_json::to_string(&start).unwrap());
                match self.0.has.terminals {
                    Terminals::Start => Reply::of::<StartSessionWithAgent>(Ok(session)),
                    Terminals::Unavailable => Reply::unavailable(),
                    Terminals::WithoutAgent => Reply::of::<StartSessionWithAgent>(Err(
                        StartSessionError::AgentNotStarted {
                            id: session.id,
                            reason: "no claude".to_owned(),
                        },
                    )),
                }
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
                Reply::of::<RenameSession>(Ok(Session {
                    name: rename.name.to_string(),
                    ..of(&rename.id)
                }))
            }
            SessionsOperation::ReadTerminal(read) => {
                self.0.ask(format!("read `{}`", read.terminal.as_str()));
                let text = "one\ntwo\nthree\n\n".to_owned();
                Reply::of::<ReadTerminal>(Ok(Screen { text }))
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
                    answer.expect("an answer in the script").map(|()| session),
                )
            }
            SessionsOperation::ReportAgent(report) => {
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
            other => panic!("the script has no answer to {other:?}"),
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
                sessions: self.0.has.sessions().cloned().collect(),
                terminals: Vec::new(),
            },
        })
    }

    fn publisher(&self) -> &Publisher<SessionListChange> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

struct ScriptedWorkspaces(Arc<Script>, Publisher<TreeChange>);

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

impl FeatureServer for ScriptedWorkspaces {
    type Feature = Workspaces;

    async fn carry_out(&self, _: Actor, operation: WorkspacesOperation) -> Reply {
        match operation {
            WorkspacesOperation::RemoveWorkspace(remove) => {
                self.0
                    .ask(ending("remove", &remove.workspace, &remove.consent));
                let answer = self.0.of_workspace.lock().unwrap().pop_front();
                Reply::of::<RemoveWorkspace>(answer.expect("an answer in the script"))
            }
            WorkspacesOperation::ArchiveWorkspace(archive) => {
                self.0
                    .ask(ending("archive", &archive.workspace, &archive.consent));
                let answer = self.0.of_workspace.lock().unwrap().pop_front();
                Reply::of::<ArchiveWorkspace>(answer.expect("an answer in the script"))
            }
            WorkspacesOperation::RenameWorkspace(rename) => {
                let RenameWorkspace { workspace, title } = rename;
                self.0.ask(format!("call `{workspace}` \"{title}\""));
                let found = workspaces_of(&self.0.has.tree).find(|it| it.address == workspace);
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
                Reply::of::<ProposeWorkspace>(self.0.has.proposed.clone())
            }
            WorkspacesOperation::StartWorkspace(start) => {
                self.0.ask(serde_json::to_string(&start).unwrap());
                let answer = self.0.has.started.clone();
                Reply::of::<StartWorkspace>(answer.expect("an answer in the script"))
            }
            other => panic!("the script has no answer to {other:?}"),
        }
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<Tree>, SnapshotError> {
        Ok(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::INITIAL,
            state: self.0.has.tree.clone(),
        })
    }

    fn publisher(&self) -> &Publisher<TreeChange> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

/// The fleet, which only says what is declared.
struct ScriptedFleet(Arc<Script>, Publisher<DirectoryChange>);

impl FeatureServer for ScriptedFleet {
    type Feature = Fleet;

    async fn carry_out(&self, _: Actor, operation: <Fleet as Feature>::Operation) -> Reply {
        panic!("the script has no answer to {operation:?}")
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<Directory>, SnapshotError> {
        Ok(Snapshot {
            run: RunId::from_random_bits(1),
            revision: Revision::INITIAL,
            state: self.0.has.fleet.clone(),
        })
    }

    fn publisher(&self) -> &Publisher<DirectoryChange> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

/// Review, which only says the text of a number.
struct ScriptedReview(Arc<Script>, Publisher<InboxChange>);

impl FeatureServer for ScriptedReview {
    type Feature = Review;

    async fn carry_out(&self, _: Actor, operation: ReviewOperation) -> Reply {
        match operation {
            ReviewOperation::ReadItemText(read) => {
                self.0
                    .ask(serde_json::to_string(&OperationRequest::new(&read)).unwrap());
                let answer = self.0.has.text.clone();
                Reply::of::<ReadItemText>(answer.expect("an answer in the script"))
            }
            other => panic!("the script has no answer to {other:?}"),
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
struct ScriptedMail(Arc<Script>, Publisher<MyMailChange>);

impl FeatureServer for ScriptedMail {
    type Feature = WalkieTalkie;

    async fn carry_out(&self, actor: Actor, operation: WalkieTalkieOperation) -> Reply {
        let mail = self.0.has.mail.as_ref().expect("the script has mail");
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
            WalkieTalkieOperation::Ask(question) => {
                ask(serde_json::to_string(&question).unwrap());
                Reply::of::<Ask>(mail.sent.clone())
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
            other @ (WalkieTalkieOperation::Read(_)
            | WalkieTalkieOperation::TakeBack(_)
            | WalkieTalkieOperation::WentOn(_)
            | WalkieTalkieOperation::WaitForMail(_)
            | WalkieTalkieOperation::Messages(_)
            | WalkieTalkieOperation::Mark(_)) => {
                panic!("the script has no answer to {other:?}")
            }
        }
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::No
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<MyMail>, SnapshotError> {
        panic!("nobody follows the mail of the script")
    }

    fn publisher(&self) -> &Publisher<MyMailChange> {
        &self.1
    }

    fn followers_changed(&self, _: usize) {}
}

/// The daemon, for as long as it is held.
pub struct ScriptedDaemon {
    pub plane: ControlPlane,
    script: Arc<Script>,
    _server: ControlServer,
    directory: tempfile::TempDir,
}

impl ScriptedDaemon {
    /// It has `session`, and gives these answers, in order, to whoever ends it with its worktree, and to whoever
    /// archives or removes a workspace.
    pub fn start(
        session: Session,
        with_worktree: impl IntoIterator<Item = Result<(), EndSessionError>>,
        of_workspace: impl IntoIterator<Item = Result<Ended, EndWorkspaceError>>,
    ) -> Self {
        let has = Scripted {
            session,
            ..Scripted::default()
        };
        Self::serving(has, with_worktree, of_workspace)
    }

    /// It has what `has` says, and nobody ends anything there.
    pub fn with(has: Scripted) -> Self {
        Self::serving(has, [], [])
    }

    /// It has what `has` says, and gives these answers, as [`start`](Self::start) does.
    pub fn serving(
        has: Scripted,
        with_worktree: impl IntoIterator<Item = Result<(), EndSessionError>>,
        of_workspace: impl IntoIterator<Item = Result<Ended, EndWorkspaceError>>,
    ) -> Self {
        let script = Arc::new(Script {
            has,
            with_worktree: Mutex::new(with_worktree.into_iter().collect()),
            of_workspace: Mutex::new(of_workspace.into_iter().collect()),
            asked: Mutex::default(),
        });
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("daemon.sock");
        let mut served = Served::new(ControlServerConfiguration::default());
        let sessions = ScriptedSessions(Arc::clone(&script), Publisher::new());
        let workspaces = ScriptedWorkspaces(Arc::clone(&script), Publisher::new());
        served.mount(sessions).unwrap();
        served.prove_with(ScriptedProofs(Arc::clone(&script)));
        served.mount(workspaces).unwrap();
        served
            .mount(ScriptedFleet(Arc::clone(&script), Publisher::new()))
            .unwrap();
        if script.has.text.is_some() {
            let review = ScriptedReview(Arc::clone(&script), Publisher::new());
            served.mount(review).unwrap();
        }
        if script.has.mail.is_some() {
            let mail = ScriptedMail(Arc::clone(&script), Publisher::new());
            served.mount(mail).unwrap();
        }
        Self {
            plane: ControlPlane::at(at(&socket)).unwrap(),
            script,
            _server: ControlServer::start(served, UnixListener::bind(&socket).unwrap()),
            directory,
        }
    }

    /// Where it listens, for a command that is run whole.
    pub fn socket(&self) -> SocketArgs {
        at(&self.directory.path().join("daemon.sock"))
    }

    /// What it was asked to do, in order.
    pub fn asked(&self) -> Vec<String> {
        self.script.asked.lock().unwrap().clone()
    }
}
