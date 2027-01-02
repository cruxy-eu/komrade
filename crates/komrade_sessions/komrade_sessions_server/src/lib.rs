//! The sessions as a feature of the control plane, inside a daemon.
//!
//! [`SessionsServer`] is the `FeatureServer` that the control plane mounts under `sessions`.
//! It carries out each operation through the [`SessionsContext`] it is handed: the daemon's works with
//! `komrade_machine`, and `komrade-dev`'s has seeded sessions that run nowhere.
//! It holds no logic of sessions: it says what the list of its context is, and what of it is another one.
//!
//! # The terminal of a session
//!
//! It is the `ByteSubjectServer` of the terminals too, which the control plane mounts next to the feature. Each follower
//! gets an [attach](SessionsContext::attach) of its own, which is dropped with its stream, also while it waits. No
//! follower of a terminal counts as one of the live state, and none makes the server look.
//!
//! # Who asks
//!
//! A request that shows the token of a session comes from that session. The server is the `Proofs` of the control plane,
//! and its context gives the tokens and knows whose each is.
//!
//! # What it is told of the workspaces
//!
//! The sessions live in workspaces, which another feature owns. The daemon tells them through a [`SessionsHandle`]:
//! whose each directory is, and that a workspace ended. One task takes
//! these in the order in which they were told, so nobody waits for tmux but who asks a workspace to be
//! [vacated](SessionsHandle::vacate).
//!
//! # How it notices what it did not do
//!
//! Whoever types `tmux` starts and ends terminals without the daemon, and nothing tells it. So it looks while someone
//! follows the live state: when they start, after each operation but reading a terminal and a report that says nothing
//! new, and every [`LOOK_EVERY`]. What changed outside the daemon is seen that much later at most. When nobody follows
//! it never looks, and no look counts as activity of the daemon.
//! A look that finds nothing new publishes nothing, and one never starts before the one before it ended.
//! What could not be read says nothing: when tmux cannot list its sessions, each state is unknown, and no session
//! and no terminal leaves the list.
//! Nothing is decided on what a look saw: an operation reads the sessions itself.
//! When a look panics, or the task that is told of the workspaces does, the live state closes: nobody would look again.
//!
//! # IO
//!
//! What a context does is its own: this crate awaits it, and runs the task that looks, on Tokio.

mod attached;
mod handle;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use komrade_control_api::{Actor, Revision, RunId, Snapshot, Token};
use komrade_control_server::{
    AttachError, FeatureServer, MayFollow, NotProven, Proofs, Publisher, Reply, SnapshotError,
};
use komrade_kernel::{AskedBy, SessionAddress, SessionId};
use komrade_sessions_api::{
    AgentStartTaken, BlockedOn, Caller, EndSession, EndSessionError, EndSessionWithWorktree,
    OpenTerminal, OpenTerminalError, Opened, Place, PruneSessions, PruneSessionsError, Pruned,
    ReadTerminal, ReadTerminalError, RenameSession, RenameSessionError, ReportAgent,
    ReportAgentError, Reported, Running, Screen, Session, SessionList, SessionListChange,
    SessionToken, Sessions, SessionsOperation, SetMainSession, SetMainSessionError, StartSession,
    StartSessionError, StartSessionInWorktree, StartSessionWithAgent, StartShell, StartShellError,
    StartTerminal, StartTerminalError, StartedShell, StartedTerminal, TakeAgentStart,
    TakeAgentStartError, TakeSessionToken, TakeSessionTokenError, Terminal, TerminalEnd,
    TerminalName, TerminalView, Timestamp, WantsToRun, WhatRuns, WhatRunsError, WhoAmI,
    WorkspaceAddress,
};
use tokio::task::JoinHandle;

pub use attached::{AttachedTerminal, TerminalInput, TerminalOutput};
pub use handle::SessionsHandle;

/// How long the sessions are not looked at while someone follows them.
pub const LOOK_EVERY: Duration = Duration::from_secs(5);

/// When the sessions are looked at again while someone follows them. A test hands in its own.
pub trait Ticks: Send + Sync + 'static {
    /// Returns when the next look is due.
    fn next(&self) -> impl Future<Output = ()> + Send;
}

/// A look every [`LOOK_EVERY`], counted from the end of the one before it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Regularly;

impl Ticks for Regularly {
    async fn next(&self) {
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// What one look at a machine saw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionsSeen {
    /// Every session, sorted by ID.
    pub sessions: Vec<Session>,
    pub terminals: TerminalsSeen,
}

/// The terminals that are no session of komrade's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TerminalsSeen {
    Listed(Vec<Terminal>),
    /// They could not be listed, so what is known of them stands.
    #[default]
    NotListed,
}

/// Why a context that makes no worktree makes and removes none.
const MAKES_NO_WORKTREE: &str = "no worktree is made for a session here";

/// Why a context without tokens has none.
const GIVES_NO_TOKENS: &str = "this daemon gives out no tokens";

/// What the sessions of the machine are called.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionAddresses {
    /// Each session that is kept, with the address that it has now, when it has one.
    pub of: BTreeMap<SessionId, Option<SessionAddress>>,
    /// Those whose record cannot be read, which did not end.
    pub not_read: BTreeSet<SessionId>,
    /// The main session of each workspace that has one, also while its record cannot be read.
    pub mains: BTreeMap<WorkspaceAddress, SessionId>,
}

/// Who of the agent of a session waits for me, since when by the [`order`](ReportAgent::order) of the reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedAt {
    pub session: SessionId,
    pub run: String,
    pub process: Option<u32>,
    pub helper: Option<String>,
    pub order: u64,
}

/// Whether they still wait for me since then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitsSince {
    Waits,
    /// They did something after it that they cannot do while they wait.
    WentOn,
    /// I interrupted them, and they did nothing between that and what they asked.
    Interrupted,
    /// Their agent runs no more, or its session ended.
    Gone,
    NotKnown,
}

/// Who waits for me now, as far as that could be read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Waiting {
    pub all: Vec<WaitsForMe>,
    /// The agents that do nothing since their last turn came to its end.
    pub resting: Vec<RestingAgent>,
    /// Whether anybody waits in these is not known.
    pub not_read: BTreeSet<SessionId>,
}

/// The agent of a session that has an address, which begins nothing by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestingAgent {
    pub session: SessionId,
    pub address: SessionAddress,
    pub run: String,
    pub process: u32,
    pub conversation: String,
    pub since: Timestamp,
}

/// That an agent, or a helper of it, waits for me now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitsForMe {
    pub session: SessionId,
    pub address: Option<SessionAddress>,
    pub helper: Option<String>,
    pub on: Option<BlockedOn>,
    /// What it asks me to allow.
    pub wants: Option<WantsToRun>,
    pub since: Timestamp,
}

/// Whether a process is the agent of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Speaks {
    ForTheAgent,
    ForAnother,
    NotKnown { reason: String },
}

/// Whether a process is the agent of a session that does nothing, and begins nothing by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rests {
    /// Its last turn came to its end, and it waits for nobody.
    Yes,
    No,
    ForAnother,
    NotKnown {
        reason: String,
    },
}

/// Whether an agent that komrade started runs in a session. One that I started by hand is unknown to komrade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentRuns {
    Yes,
    No,
    NotKnown { reason: String },
}

/// The sessions of a machine, as the feature reaches them.
pub trait SessionsContext: Send + Sync + 'static {
    /// What one follower of a terminal is attached to.
    type Attached: AttachedTerminal;

    /// The sessions as they are now.
    fn list(&self) -> impl Future<Output = Result<SessionsSeen, ListSessionsError>> + Send;

    /// What the sessions are called now, by what is kept of them: whether a terminal runs is not asked.
    ///
    /// # Errors
    ///
    /// [`ListSessionsError`] when the sessions that are kept cannot be read.
    fn addresses(&self)
    -> impl Future<Output = Result<SessionAddresses, ListSessionsError>> + Send;

    /// Starts a session in a directory that is there. Nothing shows it.
    ///
    /// # Errors
    ///
    /// The case of [`StartSessionError`] that kept it from being started.
    fn start(
        &self,
        asked_by: AskedBy,
        start: StartSession,
    ) -> impl Future<Output = Result<Session, StartSessionError>> + Send;

    /// Makes a worktree and starts a session in it. A context that makes none refuses.
    ///
    /// # Errors
    ///
    /// The case of [`StartSessionError`] that kept it from being started.
    fn start_in_worktree(
        &self,
        _asked_by: AskedBy,
        _start: StartSessionInWorktree,
    ) -> impl Future<Output = Result<Session, StartSessionError>> + Send {
        std::future::ready(Err(StartSessionError::WorktreeNotMade {
            reason: MAKES_NO_WORKTREE.to_owned(),
        }))
    }

    /// Starts a session whose shell runs an agent first. Nothing shows it. A context that starts no agent refuses.
    ///
    /// # Errors
    ///
    /// The case of [`StartSessionError`] that kept it, or its agent, from being started.
    fn start_with_agent(
        &self,
        _asked_by: AskedBy,
        _start: StartSessionWithAgent,
    ) -> impl Future<Output = Result<Session, StartSessionError>> + Send {
        std::future::ready(Err(StartSessionError::NotStarted {
            reason: "no agent is started here".to_owned(),
        }))
    }

    /// Gives a session another name in its place.
    ///
    /// # Errors
    ///
    /// The case of [`RenameSessionError`] that kept it from being renamed.
    fn rename(
        &self,
        rename: RenameSession,
    ) -> impl Future<Output = Result<Session, RenameSessionError>> + Send;

    /// Names a session the main one of its workspace, for me.
    ///
    /// # Errors
    ///
    /// The case of [`SetMainSessionError`] that kept it from being named.
    fn set_main(
        &self,
        id: SessionId,
    ) -> impl Future<Output = Result<Session, SetMainSessionError>> + Send;

    /// Ends a session, and returns it as it was. Its directory stays. When the caller is in the terminal that ends, its
    /// clients go to the lobby first.
    ///
    /// # Errors
    ///
    /// The case of [`EndSessionError`] that kept it from being ended.
    fn end(
        &self,
        asked_by: AskedBy,
        end: EndSession,
    ) -> impl Future<Output = Result<Session, EndSessionError>> + Send;

    /// Removes the worktree that was made for a session, and then ends the session as [`end`](Self::end) does. A context
    /// that makes no worktree refuses.
    ///
    /// # Errors
    ///
    /// The case of [`EndSessionError`] that kept it from being ended.
    fn end_with_worktree(
        &self,
        _asked_by: AskedBy,
        _end: EndSessionWithWorktree,
    ) -> impl Future<Output = Result<Session, EndSessionError>> + Send {
        std::future::ready(Err(EndSessionError::NotEnded {
            reason: MAKES_NO_WORKTREE.to_owned(),
        }))
    }

    /// Forgets those of the sessions `ids` whose directory is gone still, and returns them as they were.
    ///
    /// # Errors
    ///
    /// [`PruneSessionsError`] when one was not forgotten or its terminal did not end, with those that were.
    fn prune(
        &self,
        asked_by: AskedBy,
        ids: Vec<SessionId>,
    ) -> impl Future<Output = Result<Pruned, PruneSessionsError>> + Send;

    /// Starts the terminal of the session `id` again when it is gone. Nothing shows it.
    ///
    /// # Errors
    ///
    /// The case of [`StartTerminalError`] that kept it from running.
    fn start_terminal(
        &self,
        id: SessionId,
    ) -> impl Future<Output = Result<StartedTerminal, StartTerminalError>> + Send;

    /// Starts a terminal with my shell in `directory`, which is no session, unless one is there. Nothing shows it.
    ///
    /// # Errors
    ///
    /// The case of [`StartShellError`] that kept it from running.
    fn start_shell(
        &self,
        directory: PathBuf,
    ) -> impl Future<Output = Result<StartedShell, StartShellError>> + Send;

    /// Ends the shells that komrade started in `directory`, which is gone, and that are no session. A terminal that I
    /// started there by hand goes on. A context whose sessions run nowhere has none.
    ///
    /// # Errors
    ///
    /// [`EndShellsError`] when one of them may still run.
    fn end_shells(
        &self,
        _directory: PathBuf,
    ) -> impl Future<Output = Result<(), EndShellsError>> + Send {
        std::future::ready(Ok(()))
    }

    /// Shows a terminal in the client that is named, or else in the one that I used last, which comes to the front.
    /// That of a session is started again in its directory first when it is gone.
    ///
    /// # Errors
    ///
    /// The case of [`OpenTerminalError`] that kept it from being shown.
    fn open(
        &self,
        open: OpenTerminal,
    ) -> impl Future<Output = Result<Opened, OpenTerminalError>> + Send;

    /// Reads what is on the screen of the terminal that is called `terminal`.
    ///
    /// # Errors
    ///
    /// The case of [`ReadTerminalError`] that kept it from being read.
    fn read_terminal(
        &self,
        terminal: TerminalName,
    ) -> impl Future<Output = Result<Screen, ReadTerminalError>> + Send;

    /// Says what runs in the session `id` now.
    ///
    /// # Errors
    ///
    /// The case of [`WhatRunsError`] that kept it from being known.
    fn what_runs(
        &self,
        id: SessionId,
    ) -> impl Future<Output = Result<Running, WhatRunsError>> + Send;

    /// Takes what happened to the agent of a session. A context whose sessions run nowhere hears of none.
    ///
    /// # Errors
    ///
    /// [`ReportAgentError`] when it was not taken.
    fn report_agent(
        &self,
        _report: ReportAgent,
    ) -> impl Future<Output = Result<Reported, ReportAgentError>> + Send {
        std::future::ready(Ok(Reported::Unchanged))
    }

    /// Whether `process`, which `run` is said to have started, is the agent of the session `id`. The children of an agent
    /// have the token of its session too. A context whose sessions run nowhere has no agents.
    fn speaks(
        &self,
        _id: SessionId,
        _run: String,
        _process: u32,
    ) -> impl Future<Output = Speaks> + Send {
        std::future::ready(Speaks::ForAnother)
    }

    /// Whether `process`, which `run` is said to have started, is the agent of the session `id` and does nothing. A context
    /// whose sessions run nowhere has no agents.
    fn rests(
        &self,
        _id: SessionId,
        _run: String,
        _process: u32,
        _conversation: String,
    ) -> impl Future<Output = Rests> + Send {
        std::future::ready(Rests::ForAnother)
    }

    /// Whether an agent runs in the session `id`. A context whose sessions run nowhere does not know.
    fn agent_runs(&self, _id: SessionId) -> impl Future<Output = AgentRuns> + Send {
        std::future::ready(AgentRuns::NotKnown {
            reason: "these sessions run nowhere".to_owned(),
        })
    }

    /// Whether whoever asked something then still waits. A context whose sessions run nowhere does not know.
    fn waits_since(&self, _asked: AskedAt) -> impl Future<Output = WaitsSince> + Send {
        std::future::ready(WaitsSince::NotKnown)
    }

    /// Every agent, and every helper of one, that waits for me now. A context whose sessions run nowhere has none.
    ///
    /// # Errors
    ///
    /// [`ListSessionsError`] when the sessions that are kept cannot be read.
    fn waiting(&self) -> impl Future<Output = Result<Waiting, ListSessionsError>> + Send {
        std::future::ready(Ok(Waiting::default()))
    }

    /// Hands out, once, what the agent of a new session is started with. A context that starts none has nothing to hand
    /// out.
    ///
    /// # Errors
    ///
    /// [`TakeAgentStartError`] when no such agent waits in that session.
    fn take_agent_start(
        &self,
        _take: TakeAgentStart,
    ) -> impl Future<Output = Result<AgentStartTaken, TakeAgentStartError>> + Send {
        std::future::ready(Err(TakeAgentStartError::NothingAsked))
    }

    /// What the session `id` proves with that a request comes from it. A context whose sessions run nowhere has none to
    /// give.
    ///
    /// # Errors
    ///
    /// The case of [`TakeSessionTokenError`] that kept it from having one.
    fn take_token(
        &self,
        _id: SessionId,
    ) -> impl Future<Output = Result<SessionToken, TakeSessionTokenError>> + Send {
        std::future::ready(Err(TakeSessionTokenError::NotGiven {
            reason: GIVES_NO_TOKENS.to_owned(),
        }))
    }

    /// The session that shows `token`, as it is now.
    ///
    /// # Errors
    ///
    /// [`NotProven`] when this context did not give it, when its session ended, and, as
    /// [`NotKnown`](NotProven::NotKnown), when either is not known.
    fn prove(&self, _token: Token) -> impl Future<Output = Result<Actor, NotProven>> + Send {
        std::future::ready(Err(NotProven::DoesNotHold {
            reason: GIVES_NO_TOKENS.to_owned(),
        }))
    }

    /// The session whose agent runs `process`, itself or through others. `None` when none of its agents does.
    ///
    /// # Errors
    ///
    /// [`NotProven`] when that cannot be found out.
    fn who_runs(
        &self,
        _process: u32,
    ) -> impl Future<Output = Result<Option<Actor>, NotProven>> + Send {
        std::future::ready(Err(NotProven::NotKnown {
            reason: "these sessions do not say whom an agent runs".to_owned(),
        }))
    }

    /// Attaches one follower to the terminal of the session `id`, which looks at it as `view` says. It is not started when
    /// it does not run.
    ///
    /// The future may be dropped while it attaches: what is attached by then detaches again.
    ///
    /// # Errors
    ///
    /// [`AttachError::UnknownSubject`] when there is no such session, and [`AttachError::Ended`] when its terminal does
    /// not run or cannot be shown, with why.
    fn attach(
        &self,
        id: SessionId,
        view: TerminalView,
    ) -> impl Future<Output = Result<Self::Attached, AttachError<TerminalEnd>>> + Send;

    /// Takes whose each directory is, whole, in place of what was stated before: that of a workspace, or free, for a
    /// worktree in one that is not its own. A session that is in a workspace by its directory alone keeps that place.
    ///
    /// # Errors
    ///
    /// [`KeepPlacesError`] when a session did not keep its place. It is still in it while this daemon runs.
    fn state_places(
        &self,
        places: BTreeMap<PathBuf, Place>,
    ) -> impl Future<Output = Result<(), KeepPlacesError>> + Send;

    /// Takes that `directory` is `workspace` from now on, next to what was stated before. A session in it keeps that
    /// place, so nobody who removes one removes the worktree of the workspace with it.
    ///
    /// # Errors
    ///
    /// [`KeepPlacesError`] when one of those did not keep it.
    fn enroll(
        &self,
        workspace: WorkspaceAddress,
        directory: &Path,
    ) -> impl Future<Output = Result<(), KeepPlacesError>> + Send;

    /// Tries again to keep the place of each session that did not, as was stated last.
    ///
    /// # Errors
    ///
    /// [`KeepPlacesError`] when one still did not. What one did not does not keep the others from it.
    fn keep_places(&self) -> impl Future<Output = Result<(), KeepPlacesError>> + Send;

    /// The sessions of `workspace`, which are those that [`end_all_of`](Self::end_all_of) ends with the same `places`.
    ///
    /// # Errors
    ///
    /// [`ListSessionsError`] when they are not known.
    fn sessions_of(
        &self,
        workspace: &WorkspaceAddress,
        places: BTreeMap<PathBuf, Place>,
    ) -> impl Future<Output = Result<Vec<SessionOfWorkspace>, ListSessionsError>> + Send;

    /// Ends every session of `workspace`, and what runs in them. A terminal that I started there by hand goes on.
    ///
    /// None ends while an agent works in one that does not end `while_working`, which is looked at right before the
    /// first ends: another one may have started since they were read.
    ///
    /// `places` says whose each directory of the workspace is now, and counts over what was stated before. `going` are
    /// the directories that go next. The session that `caller` is in ends last, and its clients go to the lobby first.
    /// When this is dropped, a session that is being ended may still end, and no other
    /// is begun.
    ///
    /// # Errors
    ///
    /// [`EndAllError`] when one of them may still run, or another session is in one of `going`.
    ///
    /// It may be dropped before it is done. Whatever it began by then goes on, and still overlaps no other change.
    fn end_all_of(
        &self,
        asked_by: AskedBy,
        workspace: WorkspaceAddress,
        places: BTreeMap<PathBuf, Place>,
        going: Vec<PathBuf>,
        while_working: WhileWorking,
        caller: Option<Caller>,
    ) -> impl Future<Output = Result<(), EndAllError>> + Send;
}

/// Which sessions of a workspace end also while their agents work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhileWorking {
    /// Each: the workspace ended, and this is what is left of it.
    Each,
    /// Those that somebody agreed to.
    Named(BTreeSet<SessionId>),
    /// None, and one whose agent rests holds back the end too: whoever is there came unasked.
    NoneAtAll,
}

/// A session that is part of a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionOfWorkspace {
    pub id: SessionId,
    /// Its tmux session.
    pub terminal: String,
    pub agent: AgentIs,
}

/// Whether an agent works in a session, itself or a helper of it, also while another of them waits for me.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentIs {
    Working,
    NotWorking,
    /// There was one, and nothing is known of it now: it may have exited.
    NotKnown,
}

/// Why not every session kept its place.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the places of the sessions were not kept: {reason}")]
pub struct KeepPlacesError {
    pub reason: String,
}

/// Why a session of a workspace may still run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EndAllError {
    /// None ended: agents work in these, which were not to end while they do. With [`WhileWorking::NoneAtAll`] these are
    /// there, whatever their agents do.
    #[error(
        "agents work in sessions that were not agreed to end: {}",
        terminals(sessions)
    )]
    HeldBack { sessions: Vec<SessionOfWorkspace> },
    /// None ended.
    #[error("{reason}")]
    NothingEnded { reason: String },
    /// One ended, or may have.
    #[error("{reason}")]
    NotAllEnded { reason: String },
}

fn terminals(sessions: &[SessionOfWorkspace]) -> String {
    let each: Vec<_> = sessions
        .iter()
        .map(|session| format!("`{}`", session.terminal))
        .collect();
    each.join(", ")
}

/// Why a shell in a directory that is gone may still run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{reason}")]
pub struct EndShellsError {
    pub reason: String,
}

/// Why the sessions could not be listed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the sessions could not be listed: {reason}")]
pub struct ListSessionsError {
    pub reason: String,
}

/// The sessions on the control plane, over the context `C`. A clone shares its context and its live state.
pub struct SessionsServer<C, T = Regularly> {
    shared: Arc<Shared<C>>,
    ticks: Arc<T>,
}

struct Shared<C> {
    context: C,
    run: RunId,
    publisher: Publisher<SessionListChange>,
    /// Held during a look, so that looks and their revisions follow each other.
    published: tokio::sync::Mutex<Published>,
    /// The task that looks, while someone follows.
    looking: Mutex<Option<JoinHandle<()>>>,
}

/// The live state as it was last published.
struct Published {
    list: SessionList,
    revision: Revision,
}

impl<C, T> Clone for SessionsServer<C, T> {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
            ticks: Arc::clone(&self.ticks),
        }
    }
}

impl<C: SessionsContext> SessionsServer<C> {
    /// The feature over `context`, in the run `run` of the daemon.
    pub fn new(context: C, run: RunId) -> Self {
        Self::with_ticks(context, run, Regularly)
    }
}

impl<C: SessionsContext, T: Ticks> SessionsServer<C, T> {
    /// The feature over `context`, which looks at the sessions when `ticks` says so.
    pub fn with_ticks(context: C, run: RunId, ticks: T) -> Self {
        Self {
            shared: Arc::new(Shared {
                context,
                run,
                publisher: Publisher::new(),
                published: tokio::sync::Mutex::new(Published {
                    list: SessionList::default(),
                    revision: Revision::INITIAL,
                }),
                looking: Mutex::new(None),
            }),
            ticks: Arc::new(ticks),
        }
    }
}

impl<C: SessionsContext, T> SessionsServer<C, T> {
    /// What the daemon tells the sessions through. It starts the task that takes it, on the runtime that the caller
    /// runs on, which ends once every clone of the handle is gone.
    pub fn handle(&self) -> SessionsHandle {
        SessionsHandle::over(Arc::clone(&self.shared))
    }

    /// What the sessions are called now, for the host itself.
    ///
    /// # Errors
    ///
    /// [`ListSessionsError`] when the sessions that are kept cannot be read.
    pub async fn addresses(&self) -> Result<SessionAddresses, ListSessionsError> {
        self.shared.context.addresses().await
    }

    /// Whether a process is the agent of a session, for the host itself: see [`SessionsContext::speaks`].
    pub async fn speaks(&self, id: SessionId, run: String, process: u32) -> Speaks {
        self.shared.context.speaks(id, run, process).await
    }

    /// Whether an agent does nothing, for the host itself: see [`SessionsContext::rests`].
    pub async fn rests(
        &self,
        id: SessionId,
        run: String,
        process: u32,
        conversation: String,
    ) -> Rests {
        let context = &self.shared.context;
        context.rests(id, run, process, conversation).await
    }

    /// Whether an agent runs in a session, for the host itself: see [`SessionsContext::agent_runs`].
    pub async fn agent_runs(&self, id: SessionId) -> AgentRuns {
        self.shared.context.agent_runs(id).await
    }

    /// Whether somebody still waits for me, for the host itself: see [`SessionsContext::waits_since`].
    pub async fn waits_since(&self, asked: AskedAt) -> WaitsSince {
        self.shared.context.waits_since(asked).await
    }

    /// Who waits for me now, for the host itself.
    ///
    /// # Errors
    ///
    /// As [`SessionsContext::waiting`] says.
    pub async fn waiting(&self) -> Result<Waiting, ListSessionsError> {
        self.shared.context.waiting().await
    }

    /// Starts a session, for a client or for the host itself, as `asked_by` whoever asked for it. Whoever follows the
    /// sessions hears of it. It runs only for as long as somebody awaits it: when this is dropped, it stops where it is.
    ///
    /// # Errors
    ///
    /// As [`SessionsContext::start`] says.
    pub async fn start_session(
        &self,
        asked_by: AskedBy,
        start: StartSession,
    ) -> Result<Session, StartSessionError> {
        let started = self.shared.context.start(asked_by, start).await;
        self.shared.changed().await;
        started
    }

    /// The same as [`start_session`](Self::start_session), with an agent in it.
    ///
    /// # Errors
    ///
    /// As [`SessionsContext::start_with_agent`] says.
    pub async fn start_session_with_agent(
        &self,
        asked_by: AskedBy,
        start: StartSessionWithAgent,
    ) -> Result<Session, StartSessionError> {
        let started = self.shared.context.start_with_agent(asked_by, start).await;
        self.shared.changed().await;
        started
    }

    /// Ends the session `id` for the host, with something else that was `asked_by` somebody. No terminal client is in it
    /// that would have to go elsewhere first.
    ///
    /// # Errors
    ///
    /// The case of [`EndSessionError`] that kept it from being ended.
    pub async fn end_session(
        &self,
        asked_by: AskedBy,
        id: SessionId,
    ) -> Result<Session, EndSessionError> {
        let end = EndSession { id, caller: None };
        let ended = self.shared.context.end(asked_by, end).await;
        self.shared.changed().await;
        ended
    }

    /// The sessions of `workspace` as they are now: see [`SessionsContext::sessions_of`].
    ///
    /// # Errors
    ///
    /// [`ListSessionsError`] when they are not known.
    pub async fn sessions_of(
        &self,
        workspace: &WorkspaceAddress,
        places: BTreeMap<PathBuf, Place>,
    ) -> Result<Vec<SessionOfWorkspace>, ListSessionsError> {
        self.shared.context.sessions_of(workspace, places).await
    }
}

impl<C: SessionsContext> Shared<C> {
    /// Reads the sessions, publishes what is another one, and returns the live state.
    async fn look(&self) -> Result<Snapshot<SessionList>, ListSessionsError> {
        let mut published = self.published.lock().await;
        let seen = self.context.list().await?;
        let now = SessionList {
            sessions: seen.sessions,
            terminals: match seen.terminals {
                TerminalsSeen::Listed(terminals) => terminals,
                TerminalsSeen::NotListed => published.list.terminals.clone(),
            },
        };
        let changes = published.list.changes_to(&now);
        published.list = now;
        for change in changes {
            published.revision = published.revision.next();
            self.publisher.publish(published.revision, change);
        }
        Ok(Snapshot {
            run: self.run,
            revision: published.revision,
            state: published.list.clone(),
        })
    }

    /// Looks for whoever follows. What they have stays as it is when the sessions cannot be listed.
    async fn look_for_followers(&self) {
        if let Err(error) = self.look().await {
            tracing::warn!(%error, "the live state of the sessions stays as it was");
        }
    }

    /// Looks when somebody follows, after this daemon changed something.
    async fn changed(&self) {
        let is_followed = self.looking().is_some();
        if is_followed {
            self.look_for_followers().await;
        }
    }

    fn looking(&self) -> MutexGuard<'_, Option<JoinHandle<()>>> {
        self.looking.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Who shows a token, for the control plane: the sessions are the ones who have them.
impl<C: SessionsContext, T: Ticks> Proofs for SessionsServer<C, T> {
    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        self.shared.context.prove(token).await
    }

    async fn who_runs(&self, process: u32) -> Result<Option<Actor>, NotProven> {
        self.shared.context.who_runs(process).await
    }
}

impl<C: SessionsContext, T: Ticks> FeatureServer for SessionsServer<C, T> {
    type Feature = Sessions;

    async fn carry_out(&self, actor: Actor, operation: SessionsOperation) -> Reply {
        let context = &self.shared.context;
        let asked_by = AskedBy::from(actor.clone());
        let reply = match operation {
            SessionsOperation::StartSession(start) => {
                return Reply::of::<StartSession>(self.start_session(asked_by, start).await);
            }
            SessionsOperation::StartSessionInWorktree(start) => {
                Reply::of::<StartSessionInWorktree>(
                    context.start_in_worktree(asked_by, start).await,
                )
            }
            SessionsOperation::StartSessionWithAgent(start) => {
                let started = self.start_session_with_agent(asked_by, start).await;
                return Reply::of::<StartSessionWithAgent>(started);
            }
            SessionsOperation::EndSessionWithWorktree(end) => {
                Reply::of::<EndSessionWithWorktree>(context.end_with_worktree(asked_by, end).await)
            }
            SessionsOperation::RenameSession(rename) => {
                Reply::of::<RenameSession>(context.rename(rename).await)
            }
            SessionsOperation::SetMainSession(SetMainSession { id }) => match actor {
                Actor::Me => Reply::of::<SetMainSession>(context.set_main(id).await),
                // An agent could draw the mail of a workspace to itself with it.
                Actor::Session { .. } => {
                    return Reply::of::<SetMainSession>(Err(SetMainSessionError::NotYours));
                }
            },
            SessionsOperation::EndSession(end) => {
                Reply::of::<EndSession>(context.end(asked_by, end).await)
            }
            SessionsOperation::PruneSessions(PruneSessions { ids }) => {
                Reply::of::<PruneSessions>(context.prune(asked_by, ids).await)
            }
            SessionsOperation::StartTerminal(StartTerminal { id }) => {
                Reply::of::<StartTerminal>(context.start_terminal(id).await)
            }
            SessionsOperation::StartShell(StartShell { directory }) => {
                Reply::of::<StartShell>(context.start_shell(directory).await)
            }
            SessionsOperation::OpenTerminal(open) => {
                Reply::of::<OpenTerminal>(context.open(open).await)
            }
            // It changes nothing, and whoever previews a terminal asks it again and again.
            SessionsOperation::ReadTerminal(ReadTerminal { terminal }) => {
                return Reply::of::<ReadTerminal>(context.read_terminal(terminal).await);
            }
            SessionsOperation::WhatRuns(WhatRuns { id }) => {
                return Reply::of::<WhatRuns>(context.what_runs(id).await);
            }
            // It changes nothing that is listed: the agent says itself that it started.
            SessionsOperation::TakeAgentStart(take) => {
                return Reply::of::<TakeAgentStart>(context.take_agent_start(take).await);
            }
            // Neither changes a session.
            SessionsOperation::TakeSessionToken(TakeSessionToken { session }) => {
                return Reply::of::<TakeSessionToken>(context.take_token(session).await);
            }
            SessionsOperation::WhoAmI(WhoAmI {}) => return Reply::of::<WhoAmI>(Ok(actor)),
            // An agent reports after each tool that it calls, and mostly that it still works.
            SessionsOperation::ReportAgent(report) => {
                let reported = context.report_agent(report).await;
                if reported != Ok(Reported::Changed) {
                    return Reply::of::<ReportAgent>(reported);
                }
                Reply::of::<ReportAgent>(reported)
            }
        };
        self.shared.changed().await;
        reply
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
    }

    async fn snapshot(&self) -> exn::Result<Snapshot<SessionList>, SnapshotError> {
        self.shared.look().await.map_err(|error| {
            tracing::error!(%error, "the sessions have no live state to give");
            SnapshotError::Unavailable.into()
        })
    }

    fn publisher(&self) -> &Publisher<SessionListChange> {
        &self.shared.publisher
    }

    fn followers_changed(&self, followers: usize) {
        let mut looking = self.shared.looking();
        if followers == 0 {
            if let Some(task) = looking.take() {
                task.abort();
            }
        } else if looking.is_none() {
            // The first look is that of the snapshot.
            let shared = Arc::downgrade(&self.shared);
            let ticks = Arc::clone(&self.ticks);
            let closing = self.shared.publisher.close_on_panic();
            *looking = Some(tokio::spawn(async move {
                let _closing = closing;
                loop {
                    ticks.next().await;
                    let Some(shared) = shared.upgrade() else {
                        return;
                    };
                    shared.look_for_followers().await;
                }
            }));
        }
    }
}
