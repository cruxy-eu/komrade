//! The sessions of this machine, as the sessions feature of the control plane reaches them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, Weak};
use std::time::Duration;

use komrade_agent_status::AgentRun;
use komrade_control_api::{Actor, Token};
use komrade_control_server::{AttachError, NotProven, Output};
use komrade_kernel::{AskedBy, SessionId, WorkspaceAddress};
use komrade_machine::agent_files::{AgentFiles, now};
use komrade_machine::attached::AttachedPty;
use komrade_machine::{
    Caller, Client, Context, EndAllOpts, EndSessionError, KeptSession, Lobby, OpenSessionError,
    OpenSessionOutput, OpenShellError, OpenTerminalError, PruneSessionsError, RenameSessionError,
    RunningSession, SetMainSessionError, ShowIn, StartInDirectoryError, StartInDirectoryOpts,
    StartSessionError, TypeLineError,
};
use komrade_session::{
    AgentIs, AttachEnd, AttachTerminalError, AttachedTerminal as _, EndSessionError as EndRefusal,
    ForgetSessionsError, FromTerminal, KnownMains, OpenSessionError as Refusal,
    OpenShellError as ShellRefusal, OpenTerminalError as TerminalRefusal, OpenedShell, Place,
    ReadTerminalError, RenameSessionError as RenameRefusal, SeatName, Session, SessionStore as _,
    SessionStoreError, Sessions, SetMainSessionError as MainRefusal, Sizing,
    StartSessionError as StartRefusal, StartedBy, TerminalName, TerminalSize, TerminalState,
    TokenKey, UnheardAgent, proven_by,
};
use komrade_sessions_api::{self as api, Opened};
use komrade_sessions_server::{
    AgentRuns, AskedAt, AttachedTerminal, EndAllError, EndShellsError, KeepPlacesError,
    ListSessionsError, Rests, SessionAddresses, SessionOfWorkspace, SessionsContext, SessionsSeen,
    Speaks, TerminalsSeen, Waiting, WaitsSince, WhileWorking,
};
use komrade_workspaces::Checkouts;
use tokio::sync::{Mutex, Semaphore};

use crate::agents_seen::{AgentsSeen, NotRead, cli_from, conversation_to, report_from};
use crate::agents_starting::AgentsStarting;
use crate::control::Mounted;
use crate::lines_to_type::{Changing, DaemonStops, LastLines, LineToType, LinesToType};
use crate::made_worktrees::{ClientIn, MERGED_WITHIN, MadeWorktrees};
use crate::processes;

/// How many followers are attached to a terminal at a time. The others wait for their turn, which is short: tmux answers
/// in milliseconds. While it hangs, each attach holds a thread of the daemon until tmux is given up, also when nobody
/// waits for that one any more, so these are the most that it takes.
const ATTACHED_AT_ONCE: usize = 4;

/// How much work on the sessions goes on at once. Each holds a thread of the blocking pool, and waits there for the
/// archive, which needs another one: far below the 512 that the pool has, or it would wait for itself.
const WORK_AT_ONCE: usize = 64;

/// How long the command that becomes an agent may take to ask what it starts with, once it was typed. It is there in a
/// moment, and with the ten seconds that a shell has to start this is less than a client waits.
const TAKEN_WITHIN: Duration = Duration::from_secs(10);

/// Why there are no tokens. The log says what is wrong with the key.
const NO_TOKEN_KEY: &str = "this daemon has no key for tokens, and its log says why";

/// The sessions of this machine, over `komrade_machine`.
///
/// It opens a session as `komrade session open` does: the terminal that shows tmux switches to it, and
/// `[terminal] focus` brings it to the front.
/// Every call reads the records and tmux again, so what the CLI or the picker did a moment ago counts.
pub struct MachineSessions<C: Context, K> {
    client: Arc<Client<C>>,
    /// Held while a session is started, opened, renamed, ended or given its place, so that two requests never hand out
    /// one name. Never while a worktree is made or removed: that takes as long as the disk does, and everyone waits.
    changing: Arc<Mutex<Changing>>,
    /// Held while the worktree of a session goes with it, so that no two requests are at the same one. Whoever takes
    /// [`changing`](Self::changing) too takes this one first.
    removing: Arc<Mutex<()>>,
    /// Held while a worktree is made for a session, so that no two get one name. It is taken before
    /// [`changing`](Self::changing) too. It does not wait for a removal, which may take minutes.
    making: Arc<Mutex<()>>,
    /// A permit for each attach that is under way: [`ATTACHED_AT_ONCE`].
    attaching: Arc<Semaphore>,
    /// A permit for all work that is under way: [`WORK_AT_ONCE`]. Whoever takes a lock above takes it before this one.
    /// Only the two that have a worktree made or removed take [`changing`](Self::changing) with a permit in their hands,
    /// and there is one of each at a time.
    working: Arc<Semaphore>,
    going: Going,
    made: Arc<MadeWorktrees<C, K>>,
    agents: Arc<AgentsSeen>,
    starting: Arc<AgentsStarting>,
    lines: LinesToType,
    /// The komrade that a shell runs to start an agent, as words of a shell. `None` starts none.
    komrade: Option<Arc<str>>,
    /// What signs the tokens of the sessions. `None` gives none, and takes none.
    token_key: Option<TokenKey>,
    /// The features next to the sessions.
    mounted: Arc<Mounted>,
    /// Held while I name a main session, so that whoever hears of it reads that one.
    mains: Arc<Mutex<KnownMains>>,
}

/// The worktree that goes with its session now, in which none starts meanwhile.
#[derive(Clone, Default)]
struct Going(Arc<std::sync::Mutex<Weak<PathBuf>>>);

impl Going {
    /// `directory` is going, until what this returns is let go.
    fn begin(&self, directory: &Path) -> Arc<PathBuf> {
        let going = Arc::new(resolved(directory));
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(&going);
        going
    }

    fn is_any(&self) -> bool {
        let going = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        going.strong_count() > 0
    }

    fn holds(&self, directory: &Path) -> bool {
        let going = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let going = going.upgrade();
        going.is_some_and(|going| resolved(directory).starts_with(&*going))
    }
}

/// Tells the rows of the inbox that the sessions may be others, once the work that holds it is done or broke off.
struct TellsTheRows(Arc<Mounted>);

impl Drop for TellsTheRows {
    fn drop(&mut self) {
        self.0.sessions_changed();
    }
}

/// Why nothing starts in a directory that is [`Going`].
const IS_GOING: &str = "it is being removed with its session";

fn shell_in_going(directory: PathBuf) -> OpenShellError {
    OpenShellError::DirectoryUnusable {
        directory,
        reason: IS_GOING.to_owned(),
    }
}

fn shell_not_answered(error: DaemonStops) -> OpenShellError {
    OpenShellError::NotAnswered {
        reason: error.to_string(),
    }
}

/// The session whose terminal was started again, also when its record could not be kept then.
fn started_again(started: &Result<RunningSession, OpenSessionError>) -> Option<&Session> {
    match started {
        Ok(running) => match &running.opened {
            OpenSessionOutput::Shown { .. } => None,
            OpenSessionOutput::Restarted { session } => Some(session),
        },
        Err(OpenSessionError::Refused {
            error: Refusal::RestartedNotKept { session, .. },
        }) => Some(session),
        Err(_) => None,
    }
}

/// What the terminal says while `what` waits for the shell in it.
fn starts_here(what: &str) -> String {
    format!("komrade starts {what} here. Until then, ten seconds at most, no key gets through.")
}

/// Has the agent of `session`, whose terminal was just started again, go on with its last conversation in the shell
/// there. `komrade` is this program, as words of a shell.
///
/// It is for whoever changes the sessions at that moment, so each terminal that starts again is typed in once, and that
/// one alone. It comes before the terminal is shown, because my keys do not reach that until the line is typed. Nobody
/// waits for the shell.
fn go_on<C: Context + Send + Sync + 'static>(
    client: &Arc<Client<C>>,
    agents: &AgentsSeen,
    starting: &Arc<AgentsStarting>,
    lines: &LinesToType,
    komrade: Option<&str>,
    session: &Session,
) {
    let last = agents.conversation(&session.id);
    let last = last.or_else(|| session.conversation.clone());
    let (Some(last), Some(komrade)) = (last, komrade) else {
        return;
    };
    let goes_on = starting.goes_on(session.id.clone());
    let to_type = lines.begin(session.id.clone());
    let not_there = "an agent does not go on with its conversation";
    let mut terminal =
        match client.hold_terminal(&session.terminal(), &starts_here(last.cli.name())) {
            Ok(terminal) => terminal,
            Err(error) => {
                tracing::warn!(%error, "{not_there}");
                return;
            }
        };
    let agent = format!("agent {} --resume", last.cli.name());
    let line = format!("{komrade} {agent}");
    let (client, id) = (Arc::clone(client), session.id.clone());
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        // Its command says when it runs, and to nobody when it does not.
        let waits = |to_type: LineToType, goes_on| {
            runtime.spawn(async move {
                to_type.stays_for(TAKEN_WITHIN).await;
                drop(goes_on);
            });
        };
        let said = match runtime.block_on(terminal.type_line(&line)) {
            Ok(()) => {
                waits(to_type, goes_on);
                return;
            }
            Err(error @ TypeLineError::NotTyped { .. }) => {
                drop(goes_on);
                tracing::warn!(%error, "{not_there}");
                [
                    "The agent did not go on with its conversation: the shell was not ready."
                        .to_owned(),
                    format!("`komrade {agent}` does it."),
                ]
            }
            Err(error @ TypeLineError::NotKnown { .. }) => {
                waits(to_type, goes_on);
                tracing::warn!(%error, "an agent may not go on with its conversation");
                [
                    "It is not known whether the agent goes on with its conversation: tmux did not answer."
                        .to_owned(),
                    format!("When it does not come, `komrade {agent}` does it."),
                ]
            }
        };
        if let Err(error) = runtime.block_on(client.announce_in(&id, &said)) {
            tracing::warn!(%error, "and nothing says so in its terminal");
        }
    });
}

/// Refuses to start the terminal of the session `id` again in a worktree that is `going`, and while the daemon stops. One
/// that runs is left to be shown.
async fn check_may_start<C: Context>(
    going: &Going,
    may_start: Result<(), DaemonStops>,
    client: &Client<C>,
    id: &SessionId,
) -> Result<(), OpenSessionError> {
    if may_start.is_ok() && !going.is_any() {
        return Ok(());
    }
    let now = client.sessions_now().await;
    let now = now.map_err(|error| OpenSessionError::NotLoaded {
        reason: error.reason,
    })?;
    let mut records = now.records().iter();
    let Some(session) = records.find(|session| session.id == *id) else {
        return Ok(());
    };
    if now.state_of(session) == TerminalState::Live {
        return Ok(());
    }
    may_start.map_err(|error| OpenSessionError::NotAnswered {
        reason: error.to_string(),
    })?;
    if going.holds(&session.path) {
        return Err(OpenSessionError::NotAnswered {
            reason: format!("`{}`: {IS_GOING}", session.path.display()),
        });
    }
    Ok(())
}

/// `directory` with its symbolic links followed, or as it is when it cannot be looked at.
fn resolved(directory: &Path) -> PathBuf {
    directory
        .canonicalize()
        .unwrap_or_else(|_| directory.to_path_buf())
}

/// `directory`, which is gone, as it was called with the symbolic links above it followed.
fn resolved_when_gone(directory: &Path) -> PathBuf {
    match (directory.parent(), directory.file_name()) {
        (Some(above), Some(name)) => resolved(above).join(name),
        _ => directory.to_path_buf(),
    }
}

impl<C: Context, K: Checkouts> MachineSessions<C, K> {
    /// Next to no workspaces yet, so it removes no worktree.
    pub(crate) fn new(client: Arc<Client<C>>, client_in: ClientIn<C>, checkouts: K) -> Self {
        Self {
            client,
            changing: Arc::default(),
            removing: Arc::default(),
            making: Arc::default(),
            attaching: Arc::new(Semaphore::new(ATTACHED_AT_ONCE)),
            working: Arc::new(Semaphore::new(WORK_AT_ONCE)),
            going: Going::default(),
            made: Arc::new(MadeWorktrees {
                client_in,
                checkouts,
                merged_within: MERGED_WITHIN,
            }),
            agents: Arc::default(),
            starting: Arc::default(),
            lines: LinesToType::default(),
            komrade: None,
            token_key: None,
            mounted: Arc::default(),
            mains: Arc::default(),
        }
    }

    /// The same sessions, whose agents leave what they do in `files`.
    #[must_use]
    pub fn with_agents(self, files: AgentFiles) -> Self {
        Self {
            agents: Arc::new(AgentsSeen::over(files)),
            ..self
        }
    }

    /// The same sessions, which start an agent with `komrade`: that program, as words of a shell, before `agent`.
    #[must_use]
    pub fn starting_agents_with(self, komrade: &str) -> Self {
        Self {
            komrade: Some(komrade.into()),
            ..self
        }
    }

    /// The same sessions, whose tokens `key` signs, as [`token_key`](crate::token_key) hands it out. Without one they have
    /// no token.
    #[must_use]
    pub fn with_token_key(self, key: Option<TokenKey>) -> Self {
        Self {
            token_key: key,
            ..self
        }
    }

    /// The lines that are waited for when the daemon stops.
    pub fn last_lines(&self) -> LastLines {
        LastLines {
            lines: self.lines.clone(),
            changing: Arc::clone(&self.changing),
        }
    }

    /// The same sessions, for which a forge may take `limit` to answer.
    #[cfg(test)]
    pub(crate) fn waiting_for_a_forge(mut self, limit: std::time::Duration) -> Self {
        let made = Arc::get_mut(&mut self.made).expect("nobody else has them yet");
        made.merged_within = limit;
        self
    }

    /// The same sessions, next to the features that are `mounted`.
    pub(crate) fn next_to(self, mounted: Arc<Mounted>) -> Self {
        Self { mounted, ..self }
    }
}

impl<C: Context + Send + Sync + 'static, K: Checkouts + 'static> MachineSessions<C, K> {
    /// Runs `work` where it may wait for tmux and the disk, once less than [`WORK_AT_ONCE`] is under way, or returns why it
    /// broke off. What it learned of the agents is
    /// told before this returns.
    async fn carry_out<T, F>(
        &self,
        work: impl FnOnce(Arc<Client<C>>) -> F + Send + 'static,
    ) -> Result<T, String>
    where
        T: Send + 'static,
        F: Future<Output = T>,
    {
        let (client, agents) = (Arc::clone(&self.client), Arc::clone(&self.agents));
        let mounted = Arc::clone(&self.mounted);
        let turn = Arc::clone(&self.working).acquire_owned().await;
        let turn = turn.map_err(|error| error.to_string())?;
        let runtime = tokio::runtime::Handle::current();
        let work = move || {
            runtime.block_on(async move {
                let _turn = turn;
                let done = work(Arc::clone(&client)).await;
                if agents.other_ones_wait()
                    && let Some(questions) = mounted.questions.get()
                {
                    questions.agents_changed();
                }
                if let Err(error) = agents.tell_changes(&client).await {
                    tracing::warn!(%error, "what an agent became is told with the next work on the sessions");
                }
                done
            })
        };
        tokio::task::spawn_blocking(work).await.map_err(|error| {
            tracing::error!(%error, "work on the sessions broke off");
            error.to_string()
        })
    }

    /// Runs `work`, which attaches to a terminal, once fewer than [`ATTACHED_AT_ONCE`] others do. It counts until it is
    /// done, also when whoever asked stops waiting.
    async fn attach_in_turn<T, F>(
        &self,
        work: impl FnOnce(Arc<Client<C>>) -> F + Send + 'static,
    ) -> Result<T, String>
    where
        T: Send + 'static,
        F: Future<Output = T>,
    {
        let turn = Arc::clone(&self.attaching).acquire_owned().await;
        let turn = turn.map_err(|error| error.to_string())?;
        self.carry_out(|client| async move {
            let _turn = turn;
            work(client).await
        })
        .await
    }

    /// Runs `work` while nothing else changes a session. It goes on when whoever asked stops waiting, and nothing else
    /// changes one until it is done.
    async fn change<T, F>(
        &self,
        work: impl FnOnce(Arc<Client<C>>) -> F + Send + 'static,
    ) -> Result<T, String>
    where
        T: Send + 'static,
        F: Future<Output = T>,
    {
        self.start_in_turn(|client, _| work(client)).await
    }

    /// The same for `work` that may start a terminal, which hears whether one may start.
    async fn start_in_turn<T, F>(
        &self,
        work: impl FnOnce(Arc<Client<C>>, Result<(), DaemonStops>) -> F + Send + 'static,
    ) -> Result<T, String>
    where
        T: Send + 'static,
        F: Future<Output = T>,
    {
        let changing = Arc::clone(&self.changing).lock_owned().await;
        let tells = TellsTheRows(Arc::clone(&self.mounted));
        let lines = self.lines.clone();
        self.carry_out(move |client| async move {
            let _tells = tells;
            let may_start = lines.may_start(&changing);
            let done = work(client, may_start).await;
            drop(changing);
            done
        })
        .await
    }
}

impl<C: Context + Send + Sync + 'static, K: Checkouts + 'static> MachineSessions<C, K> {
    /// The session `id` as it is kept, or `None` when no such session is. That the record of one cannot be read is an
    /// error: it did not end.
    async fn kept(&self, id: SessionId) -> Result<Option<KeptSession>, String> {
        self.carry_out(|client| async move {
            let kept = client.session_kept(&id).await;
            let kept = kept.map_err(|error| error.reason)?;
            if kept.is_none() {
                let ids = client.context().sessions().ids().await;
                if ids.map_err(|error| error.reason)?.contains(&id) {
                    return Err("the record of this session cannot be read".to_owned());
                }
            }
            Ok(kept)
        })
        .await?
    }

    /// Starts a session in a directory that is there, whose shell `runs` something first.
    async fn start_running(
        &self,
        opts: StartInDirectoryOpts,
        runs: RunsFirst,
    ) -> Result<api::Session, api::StartSessionError> {
        let not_started = |reason| api::StartSessionError::NotStarted { reason };
        let (starting, lines) = (Arc::clone(&self.starting), self.lines.clone());
        let (going, mains) = (self.going.clone(), Arc::clone(&self.mains));
        let changing = Arc::clone(&self.changing).lock_owned().await;
        let tells = TellsTheRows(Arc::clone(&self.mounted));
        let (session, agent) = self
            .carry_out(move |client| async move {
                let started = {
                    let _tells = tells;
                    let changing = changing;
                    let may_start = lines.may_start(&changing);
                    may_start.map_err(|error| not_started(error.to_string()))?;
                    if going.holds(&opts.directory) {
                        return Err(api::StartSessionError::DirectoryUnusable {
                            directory: opts.directory,
                            reason: IS_GOING.to_owned(),
                        });
                    }
                    let started = client.start_in_directory(opts).await;
                    started.map(|started| {
                        let terminal = started.session.terminal();
                        let what = match &runs {
                            RunsFirst::Nothing => None,
                            RunsFirst::Command(_) => Some("your command"),
                            RunsFirst::Agent { agent, .. } => {
                                Some(cli_from(agent.cli).map_or("an agent", |cli| cli.name()))
                            }
                        };
                        let held = what.map(|what| {
                            let held = client.hold_terminal(&terminal, &starts_here(what));
                            (lines.begin(started.session.id.clone()), held)
                        });
                        (started, held)
                    })
                };
                let (started, held) = started.map_err(|error| match error {
                    StartInDirectoryError::DirectoryUnusable { directory, reason } => {
                        api::StartSessionError::DirectoryUnusable { directory, reason }
                    }
                    StartInDirectoryError::Refused {
                        error: StartRefusal::StartUnclear { reason, .. },
                    } => api::StartSessionError::NotKnown { reason },
                    StartInDirectoryError::Refused { error } => not_started(error.to_string()),
                    StartInDirectoryError::NotAnswered { reason } => not_started(reason),
                    error @ StartInDirectoryError::NotLoaded { .. } => {
                        not_started(error.to_string())
                    }
                })?;
                // The shell may take seconds to start, and other sessions change meanwhile.
                let id = started.session.id.clone();
                let (to_type, held) = held.unzip();
                let type_line = async |line: &str| match held {
                    Some(held) => held?.type_line(line).await,
                    None => Ok(()),
                };
                let taken = match runs {
                    RunsFirst::Nothing => None,
                    RunsFirst::Command(command) => {
                        let typed = type_line(&command).await;
                        typed.map_err(|error| match error {
                            TypeLineError::NotTyped { reason, .. } => {
                                api::StartSessionError::CommandNotStarted { id, reason }
                            }
                            TypeLineError::NotKnown { reason, .. } => {
                                api::StartSessionError::CommandNotKnown { id, reason }
                            }
                        })?;
                        None
                    }
                    RunsFirst::Agent { line, agent } => {
                        let expected = starting.expect(id.clone(), agent);
                        let line = format!("{line} {}", expected.ticket().as_str());
                        let typed = type_line(&line).await;
                        // When the line comes later after all, its ticket is no longer taken, and no agent starts.
                        typed.map_err(|error| match error {
                            TypeLineError::NotTyped { reason, .. }
                            | TypeLineError::NotKnown { reason, .. } => {
                                api::StartSessionError::AgentNotStarted { id, reason }
                            }
                        })?;
                        // Its command runs by now, so it is waited for also when whoever asked stops waiting.
                        Some(tokio::spawn(async move {
                            let taken = expected.within(TAKEN_WITHIN).await;
                            // It still asks for its token.
                            if let (Ok(()), Some(to_type)) = (&taken, to_type) {
                                tokio::spawn(to_type.stays_for(TAKEN_WITHIN));
                            }
                            taken
                        }))
                    }
                };
                let session = answered(&mains, &client, &started.sessions, &started.session).await;
                Ok((session, taken))
            })
            .await
            .map_err(not_started)??;
        if let Some(agent) = agent {
            let taken = agent.await.unwrap_or_else(|error| Err(error.to_string()));
            taken.map_err(|reason| api::StartSessionError::AgentNotStarted {
                id: session.id.clone(),
                reason,
            })?;
        }
        Ok(session)
    }

    /// Keeps with the session `id` which conversation its agent was in last, when that is not kept yet. Nobody waits for
    /// it: a hook has no time to.
    fn keep_conversation(&self, id: SessionId) {
        if self.agents.unkept(&id).is_none() {
            return;
        }
        let (client, agents) = (Arc::clone(&self.client), Arc::clone(&self.agents));
        let (changing, working) = (Arc::clone(&self.changing), Arc::clone(&self.working));
        let runtime = tokio::runtime::Handle::current();
        let keep = move |held| {
            runtime.block_on(async move {
                let _held = held;
                // Another one may have been named meanwhile, or this one kept.
                let Some(conversation) = agents.unkept(&id) else {
                    return;
                };
                let kept = client
                    .keep_conversation(id.clone(), conversation.clone())
                    .await;
                match kept {
                    Ok(()) => agents.kept(id, conversation),
                    Err(error) => {
                        tracing::warn!(%error, "a conversation may be forgotten with this daemon");
                    }
                }
            });
        };
        // It waits without a thread: a hook comes with each step of an agent, and a session may change for seconds.
        tokio::spawn(async move {
            let changing = changing.lock_owned().await;
            if let Ok(turn) = working.acquire_owned().await {
                tokio::task::spawn_blocking(move || keep((changing, turn)));
            }
        });
    }

    /// The line that my shell runs to become `agent`, before its ticket. It says nothing of what the agent is told: the
    /// command asks for that.
    fn becomes(&self, agent: &api::AgentToStart) -> Result<String, String> {
        let komrade = self.komrade.as_ref();
        let komrade = komrade.ok_or("this daemon starts no agents")?;
        let cli = cli_from(agent.cli).ok_or("the daemon does not know this agent CLI")?;
        if let Some(message) = &agent.message
            && cli.may_be_a_command(message.as_str())
        {
            return Err(format!(
                "`{}` may take a first message of one word for a command of its own, so say it in more words",
                cli.program()
            ));
        }
        Ok(format!("{komrade} agent {} --asked", cli.name()))
    }
}

/// What the shell of a new session runs first.
enum RunsFirst {
    Nothing,
    Command(String),
    Agent {
        /// What becomes the agent, before its ticket.
        line: String,
        agent: api::AgentToStart,
    },
}

/// What a session is called that starts with `agent`.
fn called_after(agent: &api::AgentToStart) -> Option<api::SessionName> {
    api::SessionName::new(cli_from(agent.cli)?.name()).ok()
}

impl<C, K> SessionsContext for MachineSessions<C, K>
where
    C: Context + Send + Sync + 'static,
    K: Checkouts + 'static,
{
    type Attached = MachineTerminal;

    async fn list(&self) -> Result<SessionsSeen, ListSessionsError> {
        let (agents, mains) = (Arc::clone(&self.agents), Arc::clone(&self.mains));
        let (seen, unkept) = self
            .carry_out(move |client| async move {
                let not_listed = |error: SessionStoreError| ListSessionsError {
                    reason: error.reason,
                };
                let sessions = client.sessions_now().await.map_err(not_listed)?;
                let kept = client.context().sessions().ids().await;
                let mut addresses = sessions.addresses(kept.map_err(not_listed)?);
                read_with(&mains, &client, &mut addresses).await;
                let mut seen = seen(&sessions);
                for session in &mut seen.sessions {
                    session.role = role_in(&addresses, &session.id);
                }
                let unkept = agents.of_all(&mut seen.sessions, &addresses.not_read, now());
                Ok((seen, unkept))
            })
            .await
            .map_err(|reason| ListSessionsError { reason })??;
        for id in unkept {
            self.keep_conversation(id);
        }
        Ok(seen)
    }

    async fn addresses(&self) -> Result<SessionAddresses, ListSessionsError> {
        let mains = Arc::clone(&self.mains);
        let kept = self.carry_out(|client| async move {
            let mut kept = client.addresses_kept().await?;
            read_with(&mains, &client, &mut kept).await;
            Ok::<_, SessionStoreError>(kept)
        });
        let kept = kept.await.map_err(|reason| ListSessionsError { reason })?;
        let kept = kept.map_err(|error| ListSessionsError {
            reason: error.reason,
        })?;
        Ok(SessionAddresses {
            of: kept.of,
            not_read: kept.not_read,
            mains: kept.mains,
        })
    }

    async fn speaks(&self, id: SessionId, run: String, process: u32) -> Speaks {
        let agents = Arc::clone(&self.agents);
        let run = AgentRun::new(run);
        let is_agent = self
            .carry_out(move |_| async move { agents.is_agent(&id, &run, process, now()) })
            .await;
        match is_agent {
            Ok(true) => Speaks::ForTheAgent,
            Ok(false) => Speaks::ForAnother,
            Err(reason) => Speaks::NotKnown { reason },
        }
    }

    async fn rests(&self, id: SessionId, run: String, process: u32, conversation: String) -> Rests {
        let agents = Arc::clone(&self.agents);
        let run = AgentRun::new(run);
        let rests = self.carry_out(move |_| async move {
            agents.rests(&id, &run, process, &conversation, now())
        });
        rests
            .await
            .unwrap_or_else(|reason| Rests::NotKnown { reason })
    }

    async fn agent_runs(&self, id: SessionId) -> AgentRuns {
        // Its command says that it runs before it takes what it starts with, so this is looked at first.
        let is_pending = self.starting.is_pending(&id);
        let agents = Arc::clone(&self.agents);
        let runs = self.carry_out(move |_| async move {
            match agents.runs(&id) {
                AgentRuns::No if is_pending => AgentRuns::NotKnown {
                    reason: "an agent starts in this session".to_owned(),
                },
                runs => runs,
            }
        });
        runs.await
            .unwrap_or_else(|reason| AgentRuns::NotKnown { reason })
    }

    async fn waits_since(&self, asked: AskedAt) -> WaitsSince {
        let agents = Arc::clone(&self.agents);
        let known = self.carry_out(move |client| async move {
            let waits = agents.waits_since(&asked, now());
            if waits != WaitsSince::NotKnown {
                return waits;
            }
            // Nothing is left of the agent of a session that ended.
            match client.addresses_kept().await {
                Ok(kept) if kept.of.contains_key(&asked.session) => {}
                Ok(kept) if !kept.not_read.contains(&asked.session) => return WaitsSince::Gone,
                _ => return WaitsSince::NotKnown,
            }
            match client.terminal_of(&asked.session).await {
                Ok(Some(state)) => match UnheardAgent::of(state) {
                    UnheardAgent::Gone => WaitsSince::Gone,
                    UnheardAgent::NotKnown => WaitsSince::NotKnown,
                },
                Ok(None) | Err(_) => WaitsSince::NotKnown,
            }
        });
        known.await.unwrap_or(WaitsSince::NotKnown)
    }

    async fn waiting(&self) -> Result<Waiting, ListSessionsError> {
        let agents = Arc::clone(&self.agents);
        let waiting = self.carry_out(move |client| async move {
            let kept = client.addresses_kept().await?;
            let mut waiting = Waiting {
                all: Vec::new(),
                resting: Vec::new(),
                not_read: kept.not_read,
            };
            for (id, address) in kept.of {
                match agents.waiting(&id, address.as_ref(), now()) {
                    Ok(of_it) => {
                        waiting.all.extend(of_it.waiting);
                        waiting.resting.extend(of_it.resting);
                    }
                    Err(NotRead) => {
                        waiting.not_read.insert(id);
                    }
                }
            }
            Ok(waiting)
        });
        let waiting = waiting
            .await
            .map_err(|reason| ListSessionsError { reason })?;
        waiting.map_err(|error: SessionStoreError| ListSessionsError {
            reason: error.reason,
        })
    }

    async fn report_agent(
        &self,
        report: api::ReportAgent,
    ) -> Result<api::Reported, api::ReportAgentError> {
        let agents = Arc::clone(&self.agents);
        let not_taken = |reason| api::ReportAgentError::NotTaken { reason };
        let (session, report) = report_from(report)
            .ok_or_else(|| not_taken("the daemon does not know this agent CLI".to_owned()))?;
        let id = session.clone();
        let starts = matches!(report.event, komrade_agents::AgentEvent::Started);
        let reported = self
            .carry_out(move |_| async move { agents.take(session, report) })
            .await
            .map_err(not_taken)?;
        if starts {
            self.lines.agent_starts(&id);
        }
        self.keep_conversation(id);
        Ok(reported)
    }

    async fn start(
        &self,
        asked_by: AskedBy,
        start: api::StartSession,
    ) -> Result<api::Session, api::StartSessionError> {
        let opts = StartInDirectoryOpts {
            directory: start.directory,
            place: start.place.map_or(Place::Free, place_from),
            name: start.name,
            prompt: start.prompt,
            asked_by,
        };
        let runs = start.command.map_or(RunsFirst::Nothing, |command| {
            RunsFirst::Command(command.to_string())
        });
        self.start_running(opts, runs).await
    }

    async fn start_with_agent(
        &self,
        asked_by: AskedBy,
        start: api::StartSessionWithAgent,
    ) -> Result<api::Session, api::StartSessionError> {
        let agent = start.agent;
        let line = self
            .becomes(&agent)
            .map_err(|reason| api::StartSessionError::NotStarted { reason })?;
        let opts = StartInDirectoryOpts {
            directory: start.directory,
            place: start.place.map_or(Place::Free, place_from),
            name: start.name.or_else(|| called_after(&agent)),
            prompt: None,
            asked_by,
        };
        self.start_running(opts, RunsFirst::Agent { line, agent })
            .await
    }

    async fn take_agent_start(
        &self,
        take: api::TakeAgentStart,
    ) -> Result<api::AgentStartTaken, api::TakeAgentStartError> {
        self.starting.take(take)
    }

    async fn take_token(
        &self,
        id: SessionId,
    ) -> Result<api::SessionToken, api::TakeSessionTokenError> {
        let not_given = |reason: String| api::TakeSessionTokenError::NotGiven { reason };
        let key = self
            .token_key
            .as_ref()
            .ok_or_else(|| not_given(NO_TOKEN_KEY.to_owned()))?;
        let KeptSession { address, .. } = self
            .kept(id.clone())
            .await
            .map_err(not_given)?
            .ok_or(api::TakeSessionTokenError::UnknownSession)?;
        let token = Token::new(key.token_of(&id)).map_err(|error| not_given(error.to_string()))?;
        Ok(api::SessionToken { token, address })
    }

    async fn prove(&self, token: Token) -> Result<Actor, NotProven> {
        // It may hold by the key that could not be read.
        let key = self.token_key.as_ref().ok_or_else(|| NotProven::NotKnown {
            reason: NO_TOKEN_KEY.to_owned(),
        })?;
        let kept = match key.session_of(token.reveal()) {
            Some(id) => self.kept(id).await.map_err(|reason| {
                tracing::warn!(%reason, "whether a token holds is not known, so whoever shows it is asked to wait");
                NotProven::NotKnown { reason }
            })?,
            None => None,
        };
        let record = kept.as_ref().map(|kept| &kept.session);
        let id =
            proven_by(key, token.reveal(), record).map_err(|refused| NotProven::DoesNotHold {
                reason: refused.to_string(),
            })?;
        let address = kept.and_then(|kept| kept.address);
        Ok(Actor::Session { id, address })
    }

    async fn who_runs(&self, process: u32) -> Result<Option<Actor>, NotProven> {
        let agents = Arc::clone(&self.agents);
        let runs = self.carry_out(move |client| async move {
            let above = processes::with_those_above(process).map_err(|error| error.to_string())?;
            let kept = client
                .addresses_kept()
                .await
                .map_err(|error| error.reason)?;
            // What its hooks said says it also of a session whose record cannot be read.
            let not_read = kept.not_read.into_iter().map(|id| (id, None));
            let mut all = kept.of.into_iter().chain(not_read);
            let of_it = all.find(|(id, _)| agents.is_one_of(id, &above, now()));
            Ok(of_it.map(|(id, address)| Actor::Session { id, address }))
        });
        let runs: Result<_, String> = runs.await.and_then(|it| it);
        runs.map_err(|reason| {
            tracing::warn!(%reason, "whether an agent runs whoever asks is not known, so they are refused");
            NotProven::NotKnown { reason }
        })
    }

    async fn rename(
        &self,
        rename: api::RenameSession,
    ) -> Result<api::Session, api::RenameSessionError> {
        let not_renamed = |reason| api::RenameSessionError::NotRenamed { reason };
        let mains = Arc::clone(&self.mains);
        self.change(|client| async move {
            match client.rename_session(rename.id, rename.name).await {
                Ok(done) => Ok(answered(&mains, &client, &done.sessions, &done.session).await),
                Err(error) => Err(error),
            }
        })
        .await
        .map_err(not_renamed)?
        .map_err(|error| match error {
            RenameSessionError::Refused {
                error: RenameRefusal::UnknownSession { .. },
            } => api::RenameSessionError::UnknownSession,
            RenameSessionError::Refused {
                error: RenameRefusal::NameTaken { name, .. },
            } => api::RenameSessionError::NameTaken { name },
            RenameSessionError::Refused {
                error: RenameRefusal::RenameUnclear { reason, .. },
            } => api::RenameSessionError::NotKnown { reason },
            other @ (RenameSessionError::Refused {
                error:
                    RenameRefusal::TerminalsNotListed { .. }
                    | RenameRefusal::TerminalNotRenamed { .. }
                    | RenameRefusal::NotSaved { .. },
            }
            | RenameSessionError::NotLoaded { .. }
            | RenameSessionError::NotAnswered { .. }) => not_renamed(other.to_string()),
        })
    }

    async fn set_main(&self, id: SessionId) -> Result<api::Session, api::SetMainSessionError> {
        let not_saved = |reason| api::SetMainSessionError::NotSaved { reason };
        let mains = Arc::clone(&self.mains);
        self.change(|client| async move {
            let mut mains = mains.lock().await;
            let named = client.set_main_session(id).await?;
            if let Some(address) = named.sessions.address_of(&named.session) {
                mains.named(address.workspace, named.session.id.clone());
            }
            Ok(api::Session {
                role: api::SessionRole::Main,
                ..listed(&named.sessions, &named.session)
            })
        })
        .await
        .map_err(not_saved)?
        .map_err(|error| match error {
            SetMainSessionError::Refused {
                error: MainRefusal::UnknownSession { .. },
            } => api::SetMainSessionError::UnknownSession,
            SetMainSessionError::Refused {
                error: MainRefusal::InNoWorkspace { .. },
            } => api::SetMainSessionError::InNoWorkspace,
            other => not_saved(other.to_string()),
        })
    }

    async fn end(
        &self,
        asked_by: AskedBy,
        end: api::EndSession,
    ) -> Result<api::Session, api::EndSessionError> {
        let api::EndSession { id, caller } = end;
        let caller = caller_from(caller);
        let mains = Arc::clone(&self.mains);
        // A caller in the session goes with it, and stops waiting for the answer then.
        self.change(move |client| async move {
            let before = client
                .sessions_now()
                .await
                .map_err(|error| not_ended(error.reason))?;
            let was = answered(&mains, &client, &before, known(&before, &id)?).await;
            end_session(&client, id, caller, asked_by).await?;
            Ok(was)
        })
        .await
        .map_err(not_ended)?
    }

    async fn start_in_worktree(
        &self,
        asked_by: AskedBy,
        start: api::StartSessionInWorktree,
    ) -> Result<api::Session, api::StartSessionError> {
        let not_started = |reason| api::StartSessionError::NotStarted { reason };
        let making = Arc::clone(&self.making).lock_owned().await;
        let (made, changing) = (Arc::clone(&self.made), Arc::clone(&self.changing));
        let (going, mains) = (self.going.clone(), Arc::clone(&self.mains));
        let tells = TellsTheRows(Arc::clone(&self.mounted));
        let lines = self.lines.clone();
        self.carry_out(move |client| async move {
            let _tells = tells;
            let _making = making;
            let in_turn = async || {
                let changing = Arc::clone(&changing).lock_owned().await;
                let may_start = lines.may_start(&changing);
                may_start
                    .map(|()| changing)
                    .map_err(|error| error.to_string())
            };
            drop(in_turn().await.map_err(not_started)?);
            if going.holds(&start.directory) {
                return Err(api::StartSessionError::DirectoryUnusable {
                    directory: start.directory,
                    reason: IS_GOING.to_owned(),
                });
            }
            // No worktree is made for a session that cannot be kept.
            let readable = client.sessions_now().await;
            readable.map_err(|error| not_started(error.reason))?;
            let worktree = made.make(start)?;
            let directory = worktree.directory().to_path_buf();
            let and_where = |reason: String| {
                let directory = directory.display();
                format!("{reason}. The worktree that was made for it is at `{directory}`")
            };
            let not_started = |reason| not_started(and_where(reason));
            let _changing = in_turn().await.map_err(not_started)?;
            let id = worktree
                .start(asked_by)
                .await
                .map_err(|error| match error {
                    StartSessionError::Refused {
                        error: StartRefusal::StartUnclear { reason, .. },
                    } => api::StartSessionError::NotKnown {
                        reason: and_where(reason),
                    },
                    other => not_started(other.to_string()),
                })?;
            let now = client.sessions_now().await;
            // tmux started it, so it is not said to be missing.
            let now = now.map_err(|error| api::StartSessionError::NotKnown {
                reason: and_where(error.reason),
            })?;
            let started = now.records().iter().find(|session| session.id == id);
            let started =
                started.ok_or_else(|| not_started("it ended as it started".to_owned()))?;
            Ok(answered(&mains, &client, &now, started).await)
        })
        .await
        .map_err(not_started)?
    }

    async fn end_with_worktree(
        &self,
        asked_by: AskedBy,
        end: api::EndSessionWithWorktree,
    ) -> Result<api::Session, api::EndSessionError> {
        let api::EndSessionWithWorktree { id, caller, lose } = end;
        let caller = caller_from(caller);
        let removing = Arc::clone(&self.removing).lock_owned().await;
        let (made, mounted) = (Arc::clone(&self.made), Arc::clone(&self.mounted));
        let (changing, going) = (Arc::clone(&self.changing), self.going.clone());
        let mains = Arc::clone(&self.mains);
        let tells = TellsTheRows(Arc::clone(&self.mounted));
        self.carry_out(move |client| async move {
            let _tells = tells;
            let _removing = removing;
            let (before, _going) = {
                let _changing = changing.lock().await;
                let before = client
                    .sessions_now()
                    .await
                    .map_err(|error| not_ended(error.reason))?;
                let going = going.begin(&known(&before, &id)?.path);
                (before, going)
            };
            let session = known(&before, &id)?;
            let was = answered(&mains, &client, &before, session).await;
            made.remove(&mounted, &before, session, lose.as_ref())
                .await?;
            let _changing = changing.lock().await;
            match end_session(&client, id, caller, asked_by).await {
                // Somebody else ended it while its worktree went.
                Ok(()) | Err(api::EndSessionError::UnknownSession) => Ok(was),
                Err(error) => Err(error),
            }
        })
        .await
        .map_err(not_ended)?
    }

    async fn prune(
        &self,
        asked_by: AskedBy,
        ids: Vec<SessionId>,
    ) -> Result<api::Pruned, api::PruneSessionsError> {
        let not_pruned = |pruned, reason| api::PruneSessionsError::NotPruned { pruned, reason };
        let mains = Arc::clone(&self.mains);
        self.change(move |client| async move {
            let before = client
                .sessions_now()
                .await
                .map_err(|error| not_pruned(Vec::new(), error.reason))?;
            let pruned = client
                .forget_gone(&ids, asked_by)
                .await
                .map_err(|error| match error {
                    PruneSessionsError::Refused {
                        error:
                            ForgetSessionsError::NotForgotten {
                                forgotten, reason, ..
                            },
                    } => not_pruned(forgotten, reason),
                    PruneSessionsError::Refused {
                        error:
                            ForgetSessionsError::TerminalLeft {
                                name,
                                forgotten,
                                reason,
                            },
                    } => not_pruned(
                        forgotten,
                        format!("the tmux session `{name}` did not end: {reason}"),
                    ),
                    other => not_pruned(Vec::new(), other.to_string()),
                })?;
            let mut sessions = Vec::new();
            for session in &pruned {
                sessions.push(answered(&mains, &client, &before, session).await);
            }
            Ok(api::Pruned { sessions })
        })
        .await
        .map_err(|reason| not_pruned(Vec::new(), reason))?
    }

    async fn start_terminal(
        &self,
        id: SessionId,
    ) -> Result<api::StartedTerminal, api::StartTerminalError> {
        let going = self.going.clone();
        let (agents, komrade) = (Arc::clone(&self.agents), self.komrade.clone());
        let (starting, mains) = (Arc::clone(&self.starting), Arc::clone(&self.mains));
        let lines = self.lines.clone();
        let (running, session) = self
            .start_in_turn(move |client, may_start| async move {
                check_may_start(&going, may_start, &client, &id).await?;
                let started = client.start_terminal(id).await;
                if let Some(session) = started_again(&started) {
                    go_on(
                        &client,
                        &agents,
                        &starting,
                        &lines,
                        komrade.as_deref(),
                        session,
                    );
                }
                match started {
                    Ok(running) => {
                        let session = running.opened.session();
                        let session = answered(&mains, &client, &running.sessions, session).await;
                        Ok((running, session))
                    }
                    Err(error) => Err(error),
                }
            })
            .await
            .map_err(|reason| api::StartTerminalError::NotStarted { reason })?
            .map_err(terminal_not_started)?;
        Ok(api::StartedTerminal {
            outcome: match &running.opened {
                OpenSessionOutput::Shown { .. } => api::TerminalOutcome::Ran,
                OpenSessionOutput::Restarted { .. } => api::TerminalOutcome::Started,
            },
            session,
        })
    }

    async fn start_shell(
        &self,
        directory: PathBuf,
    ) -> Result<api::StartedShell, api::StartShellError> {
        let not_started = |reason| api::StartShellError::NotStarted { reason };
        let going = self.going.clone();
        let opened = self
            .start_in_turn(move |client, may_start| async move {
                may_start.map_err(shell_not_answered)?;
                if going.holds(&directory) {
                    return Err(shell_in_going(directory));
                }
                client.start_shell(directory).await
            })
            .await
            .map_err(not_started)?
            .map_err(|error| match error {
                OpenShellError::DirectoryUnusable { directory, reason } => {
                    api::StartShellError::DirectoryUnusable { directory, reason }
                }
                OpenShellError::Refused {
                    error: ShellRefusal::StartUnclear { reason, .. },
                } => api::StartShellError::NotKnown { reason },
                other => not_started(other.to_string()),
            })?;
        Ok(api::StartedShell {
            outcome: match &opened {
                OpenedShell::Ran { .. } => api::TerminalOutcome::Ran,
                OpenedShell::Started { .. } => api::TerminalOutcome::Started,
            },
            terminal: opened.terminal().to_string(),
        })
    }

    async fn open(&self, open: api::OpenTerminal) -> Result<Opened, api::OpenTerminalError> {
        let show_in = open.client.map_or(ShowIn::LastUsed, |client| ShowIn::Seat {
            seat: SeatName::new(client.as_str()),
        });
        let not_shown = |reason| api::OpenTerminalError::NotShown { reason };
        let going = self.going.clone();
        let (agents, komrade) = (Arc::clone(&self.agents), self.komrade.clone());
        let (starting, lines) = (Arc::clone(&self.starting), self.lines.clone());
        match open.of {
            api::TerminalOf::Session { id } => self
                .start_in_turn(move |client, may_start| async move {
                    check_may_start(&going, may_start, &client, &id).await?;
                    let started = client.start_terminal(id.clone()).await;
                    if let Some(session) = started_again(&started) {
                        go_on(
                            &client,
                            &agents,
                            &starting,
                            &lines,
                            komrade.as_deref(),
                            session,
                        );
                    }
                    let opened = opened_as(&started?.opened);
                    client.show_session(id.clone(), show_in).await?;
                    agents.look(&id, now());
                    Ok(opened)
                })
                .await
                .map_err(not_shown)?
                .map_err(session_not_shown),
            api::TerminalOf::Terminal { name } => self
                .change(|client| async move {
                    client
                        .show_terminal(TerminalName::new(name.as_str()), show_in)
                        .await
                })
                .await
                .map_err(not_shown)?
                .map(|()| Opened::Shown)
                .map_err(|error| match error {
                    OpenTerminalError::Refused {
                        error: TerminalRefusal::NotThere { .. },
                    } => api::OpenTerminalError::UnknownTerminal,
                    other => not_shown(other.to_string()),
                }),
            api::TerminalOf::Shell { directory } => self
                .start_in_turn(move |client, may_start| async move {
                    may_start.map_err(shell_not_answered)?;
                    if going.holds(&directory) {
                        return Err(shell_in_going(directory));
                    }
                    client.show_shell(directory, show_in).await
                })
                .await
                .map_err(not_shown)?
                .map(|opened| match opened {
                    OpenedShell::Ran { .. } => Opened::Shown,
                    OpenedShell::Started { .. } => Opened::Started,
                })
                .map_err(shell_not_shown),
        }
    }

    async fn end_shells(&self, directory: PathBuf) -> Result<(), EndShellsError> {
        let directory = resolved_when_gone(&directory);
        self.change(move |client| async move { client.end_shells(directory).await })
            .await
            .map_err(|reason| EndShellsError { reason })?
            .map_err(|error| EndShellsError {
                reason: error.to_string(),
            })
    }

    async fn read_terminal(
        &self,
        terminal: api::TerminalName,
    ) -> Result<api::Screen, api::ReadTerminalError> {
        let name = TerminalName::new(terminal.as_str());
        self.carry_out(|client| async move { client.read_terminal(&name).await })
            .await
            .map_err(|reason| api::ReadTerminalError::NotRead { reason })?
            .map(|text| api::Screen { text })
            .map_err(|error| match error {
                ReadTerminalError::NotThere { .. } => api::ReadTerminalError::UnknownTerminal,
                ReadTerminalError::NotRead { reason, .. } => {
                    api::ReadTerminalError::NotRead { reason }
                }
            })
    }

    /// It waits for no other request but an attach, and holds none up: it changes no session. Attaching asks tmux a few things, so it
    /// is done where it may wait, and goes on when whoever asked stops waiting: what it attached is dropped then.
    async fn attach(
        &self,
        id: SessionId,
        view: api::TerminalView,
    ) -> Result<MachineTerminal, AttachError<api::TerminalEnd>> {
        let agents = Arc::clone(&self.agents);
        self.attach_in_turn(move |client| async move {
            let sessions = client.sessions_now().await;
            let sessions =
                sessions.map_err(|error| not_attached(error.reason, api::Lasts::ForNow))?;
            let session = sessions.records().iter().find(|session| session.id == id);
            let terminal = session.ok_or(AttachError::UnknownSubject)?.terminal();
            let (size, sizing) = (terminal_size(view.size), sizing(view.sizing));
            match client.attach_terminal(&terminal, size, sizing).await {
                Ok(attached) => {
                    // A window that I am not in attaches too, as each tab of HQ does after a restart of the daemon.
                    if view.sizing == api::Sizing::Fits {
                        agents.look(&id, now());
                    }
                    Ok(MachineTerminal {
                        attached,
                        session: id,
                        agents,
                    })
                }
                Err(error) => Err(why_not_attached(&client, &terminal, error).await),
            }
        })
        .await
        .map_err(|reason| not_attached(reason, api::Lasts::ForGood))?
    }

    async fn state_places(
        &self,
        places: BTreeMap<PathBuf, api::Place>,
    ) -> Result<(), KeepPlacesError> {
        let places = places_from(places);
        let kept = self.change(|client| async move { client.state_places(places).await });
        kept_as(kept.await)
    }

    async fn enroll(
        &self,
        workspace: WorkspaceAddress,
        directory: &Path,
    ) -> Result<(), KeepPlacesError> {
        let directory = directory.to_path_buf();
        let kept = self.change(|client| async move { client.enroll(workspace, &directory).await });
        kept_as(kept.await)
    }

    async fn keep_places(&self) -> Result<(), KeepPlacesError> {
        let kept = self.change(|client| async move { client.keep_places().await });
        kept_as(kept.await)
    }

    async fn sessions_of(
        &self,
        workspace: &WorkspaceAddress,
        places: BTreeMap<PathBuf, api::Place>,
    ) -> Result<Vec<SessionOfWorkspace>, ListSessionsError> {
        let places = places_from(places);
        let workspace = workspace.clone();
        let agents = Arc::clone(&self.agents);
        self.carry_out(move |client| async move {
            let sessions = client.sessions_in_places(places).await;
            let sessions = sessions.map_err(|error| ListSessionsError {
                reason: error.reason,
            })?;
            let of_it = sessions.part_of(&workspace).map(|session| {
                let agent = agents.agent_is(session, sessions.state_of(session), now());
                of_workspace(session, agent)
            });
            Ok(of_it.collect())
        })
        .await
        .map_err(|reason| ListSessionsError { reason })?
    }

    async fn end_all_of(
        &self,
        asked_by: AskedBy,
        workspace: WorkspaceAddress,
        places: BTreeMap<PathBuf, api::Place>,
        going: Vec<PathBuf>,
        while_working: WhileWorking,
        caller: Option<api::Caller>,
    ) -> Result<(), EndAllError> {
        let places = places_from(places);
        let opts = EndAllOpts {
            workspace,
            going,
            caller: caller_from(caller),
            asked_by,
        };
        // It goes with this future, when whoever asked stops waiting for it.
        let waiting = Arc::new(());
        let asked = Arc::downgrade(&waiting);
        let is_awaited = move || asked.strong_count() > 0;
        let agents = Arc::clone(&self.agents);
        let is_held_back = move |id: &SessionId| match &while_working {
            WhileWorking::Each => false,
            WhileWorking::Named(named) => !named.contains(id) && agents.works(id, now()),
            WhileWorking::NoneAtAll => true,
        };
        let ended = self
            .change(|client| async move {
                client
                    .end_all_of(places, opts, is_held_back, is_awaited)
                    .await
            })
            .await
            .map_err(|reason| EndAllError::NotAllEnded { reason })?
            .map_err(not_all_ended)?;
        for session in ended {
            tracing::info!(id = %session.id, terminal = %session.terminal(), "a session ended with its workspace");
        }
        Ok(())
    }
}

fn caller_from(caller: Option<api::Caller>) -> Caller {
    caller.map_or(Caller::Elsewhere, |caller| Caller::InSession {
        terminal: TerminalName::new(caller.terminal.as_str()),
        lobby: Lobby {
            command: caller.lobby.command,
            cwd: caller.lobby.directory,
        },
        // The lobby greets by the time of day, and whoever is in a tmux session of this machine is on it.
        now: chrono::Local::now().fixed_offset(),
    })
}

/// Puts what is `known` of the main sessions into `addresses`, which were just read, and tells when others cannot be read
/// than before.
async fn read_with<C: Context>(
    known: &Mutex<KnownMains>,
    client: &Client<C>,
    addresses: &mut komrade_session::SessionAddresses,
) {
    if let Some(event) = known.lock().await.read(addresses) {
        client.context().tell(event);
    }
}

/// `session` as an operation answers with it, with whether it is the main one of its workspace in `sessions`.
async fn answered<C: Context>(
    known: &Mutex<KnownMains>,
    client: &Client<C>,
    sessions: &Sessions,
    session: &Session,
) -> api::Session {
    let kept = client.context().sessions().ids().await;
    let kept = kept.unwrap_or_else(|error| {
        tracing::warn!(%error, "whether a main session cannot be read is not known");
        BTreeSet::new()
    });
    let mut addresses = sessions.addresses(kept);
    known.lock().await.put_back(&mut addresses);
    api::Session {
        role: role_in(&addresses, &session.id),
        ..listed(sessions, session)
    }
}

fn role_in(addresses: &komrade_session::SessionAddresses, id: &SessionId) -> api::SessionRole {
    if addresses.mains.values().any(|main| main == id) {
        api::SessionRole::Main
    } else {
        api::SessionRole::Other
    }
}

/// What `sessions` say of the machine, in the words of the wire.
fn seen(sessions: &Sessions) -> SessionsSeen {
    let mut listed: Vec<api::Session> = sessions
        .records()
        .iter()
        .map(|session| listed(sessions, session))
        .collect();
    listed.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    let terminals = match sessions.found() {
        Some(found) => TerminalsSeen::Listed(
            found
                .into_iter()
                .map(|found| api::Terminal {
                    name: found.terminal.to_string(),
                    place: place_to(found.place),
                    directory: found.directory,
                    started_by: match found.started_by {
                        StartedBy::Komrade => api::StartedBy::Komrade,
                        StartedBy::NotKnown => api::StartedBy::NotKnown,
                    },
                    is_shell: found.is_shell,
                    attached: found.attached,
                    windows: found
                        .windows
                        .into_iter()
                        .map(|window| api::Window {
                            index: window.index,
                            name: window.name,
                            active: window.active,
                        })
                        .collect(),
                })
                .collect(),
        ),
        None => TerminalsSeen::NotListed,
    };
    SessionsSeen {
        sessions: listed,
        terminals,
    }
}

fn of_workspace(session: &Session, agent: AgentIs) -> SessionOfWorkspace {
    SessionOfWorkspace {
        id: session.id.clone(),
        terminal: session.terminal().to_string(),
        agent: match agent {
            AgentIs::Working => komrade_sessions_server::AgentIs::Working,
            AgentIs::NotWorking => komrade_sessions_server::AgentIs::NotWorking,
            AgentIs::NotKnown => komrade_sessions_server::AgentIs::NotKnown,
        },
    }
}

fn not_all_ended(error: komrade_machine::EndAllError) -> EndAllError {
    use komrade_machine::EndAllError as OnMachine;
    use komrade_session::EndAllError as Refused;
    let reason = error.to_string();
    match error {
        OnMachine::Refused {
            error: Refused::HeldBack { sessions },
        } => {
            let held_back = sessions.iter().map(|it| of_workspace(it, AgentIs::Working));
            EndAllError::HeldBack {
                sessions: held_back.collect(),
            }
        }
        OnMachine::NotLoaded { .. } => EndAllError::NothingEnded { reason },
        OnMachine::Refused { error } if error.ended_nothing() => {
            EndAllError::NothingEnded { reason }
        }
        OnMachine::Refused { .. } | OnMachine::NotAnswered { .. } => {
            EndAllError::NotAllEnded { reason }
        }
    }
}

fn not_ended(reason: String) -> api::EndSessionError {
    api::EndSessionError::NotEnded { reason }
}

fn known<'a>(sessions: &'a Sessions, id: &SessionId) -> Result<&'a Session, api::EndSessionError> {
    let mut records = sessions.records().iter();
    records
        .find(|session| session.id == *id)
        .ok_or(api::EndSessionError::UnknownSession)
}

/// Ends the session `id`, and says why it does not end as the wire does.
async fn end_session<C: Context>(
    client: &Client<C>,
    id: SessionId,
    caller: Caller,
    asked_by: AskedBy,
) -> Result<(), api::EndSessionError> {
    match client.end_session(id, caller, asked_by).await {
        Ok(_) => Ok(()),
        Err(EndSessionError::Refused {
            error: EndRefusal::UnknownSession { .. },
        }) => Err(api::EndSessionError::UnknownSession),
        Err(EndSessionError::Refused {
            error: EndRefusal::TerminalLeft { name, reason },
        }) => Err(api::EndSessionError::TerminalLeft {
            terminal: name.to_string(),
            reason,
        }),
        Err(error) => Err(not_ended(error.to_string())),
    }
}

fn listed(sessions: &Sessions, session: &Session) -> api::Session {
    api::Session {
        id: session.id.clone(),
        place: place_to(sessions.place_of(session)),
        name: sessions.name_of(session),
        terminal: session.terminal().to_string(),
        state: match sessions.state_of(session) {
            TerminalState::Live => api::TerminalState::Live,
            TerminalState::Down => api::TerminalState::Down,
            TerminalState::Gone => api::TerminalState::Gone,
            TerminalState::Unreachable => api::TerminalState::Unreachable,
            TerminalState::Unknown => api::TerminalState::Unknown,
        },
        directory: session.path.clone(),
        branch: said(&session.branch),
        prompt: said(&session.prompt),
        started_at: session.created_at,
        agent: None,
        conversation: session.conversation.as_ref().map(conversation_to),
        role: api::SessionRole::Other,
    }
}

/// `text`, when it says anything.
fn said(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

fn place_to(place: Place) -> api::Place {
    match place {
        Place::Workspace { workspace } => api::Place::Workspace { workspace },
        Place::Home { komrade } => api::Place::Home { komrade },
        Place::Free => api::Place::Free,
    }
}

/// How keeping the places went, as the server hears it.
fn kept_as(
    kept: Result<Result<(), komrade_machine::KeepPlacesError>, String>,
) -> Result<(), KeepPlacesError> {
    let kept = kept.map_err(|reason| KeepPlacesError { reason })?;
    kept.map_err(|error| KeepPlacesError {
        reason: error.to_string(),
    })
}

fn places_from(places: BTreeMap<PathBuf, api::Place>) -> BTreeMap<PathBuf, Place> {
    places
        .into_iter()
        .map(|(directory, place)| (directory, place_from(place)))
        .collect()
}

fn place_from(place: api::Place) -> Place {
    match place {
        api::Place::Workspace { workspace } => Place::Workspace { workspace },
        api::Place::Home { komrade } => Place::Home { komrade },
        api::Place::Free => Place::Free,
    }
}

/// What opening a session did, as the wire says it.
fn opened_as(output: &OpenSessionOutput) -> Opened {
    match output {
        OpenSessionOutput::Shown { .. } => Opened::Shown,
        OpenSessionOutput::Restarted { .. } => Opened::Started,
    }
}

/// Why the terminal of a session was not started, as the wire says it.
fn terminal_not_started(error: OpenSessionError) -> api::StartTerminalError {
    match error {
        OpenSessionError::Refused { error } => match error {
            Refusal::Unmatched { .. } => api::StartTerminalError::UnknownSession,
            Refusal::Gone { path, .. } => {
                api::StartTerminalError::DirectoryGone { directory: path }
            }
            Refusal::Unreachable { path, reason, .. } => {
                api::StartTerminalError::DirectoryUnreachable {
                    directory: path,
                    reason,
                }
            }
            Refusal::RestartedNotKept { name, reason, .. } => {
                api::StartTerminalError::StartedNotKept {
                    terminal: name.to_string(),
                    reason,
                }
            }
            Refusal::StartUnclear { reason, .. } => api::StartTerminalError::NotKnown { reason },
            Refusal::NotRestarted { reason, .. }
            | Refusal::TerminalsNotListed { reason, .. }
            | Refusal::NotShown { reason, .. } => api::StartTerminalError::NotStarted { reason },
        },
        OpenSessionError::NotLoaded { reason } | OpenSessionError::NotAnswered { reason } => {
            api::StartTerminalError::NotStarted { reason }
        }
    }
}

/// The terminal of a session, attached for one follower. The threads of its own do what waits for tmux.
pub struct MachineTerminal {
    attached: AttachedPty,
    session: SessionId,
    agents: Arc<AgentsSeen>,
}

impl AttachedTerminal for MachineTerminal {
    async fn next(&self) -> Output<api::TerminalEnd> {
        match self.attached.next().await {
            FromTerminal::Bytes(bytes) => Output::Bytes(bytes),
            FromTerminal::Ended(AttachEnd::TerminalEnded) => {
                Output::Ended(api::TerminalEnd::SessionEnded)
            }
            FromTerminal::Ended(AttachEnd::Detached) => Output::Ended(api::TerminalEnd::Detached),
            FromTerminal::Ended(AttachEnd::Failed { reason }) => {
                Output::Ended(api::TerminalEnd::NotShown {
                    reason,
                    // It was attached, and nothing says whether another attach would hold.
                    lasts: api::Lasts::ForGood,
                })
            }
        }
    }

    async fn type_bytes(&self, bytes: Vec<u8>) {
        // It fails only once the terminal ended, and what comes next says why.
        let _ = self.attached.type_bytes(bytes).await;
    }

    async fn resize(&self, size: api::TerminalSize) {
        if let Err(error) = self.attached.resize(terminal_size(size)).await {
            tracing::warn!(%error, "an attached terminal keeps the size that it had");
        }
    }

    async fn set_sizing(&self, to: api::Sizing) {
        if let Err(error) = self.attached.set_sizing(sizing(to)).await {
            tracing::warn!(%error, "an attached terminal counts for its size as before");
        }
        // I went to a window that was attached already, as to another tab of HQ.
        // A change that this is the first to hear of is told with the next work on the sessions: its report comes too.
        if to == api::Sizing::Fits {
            let (agents, session) = (Arc::clone(&self.agents), self.session.clone());
            let looked = tokio::task::spawn_blocking(move || agents.look(&session, now()));
            let _ = looked.await;
        }
    }
}

fn terminal_size(size: api::TerminalSize) -> TerminalSize {
    TerminalSize {
        columns: size.columns(),
        rows: size.rows(),
    }
}

fn sizing(sizing: api::Sizing) -> Sizing {
    match sizing {
        api::Sizing::Fits => Sizing::Fits,
        api::Sizing::GivesWay => Sizing::GivesWay,
    }
}

/// Why nobody is attached to `terminal`, which may have ended while tmux attached to it: it is looked for again.
async fn why_not_attached<C: Context>(
    client: &Client<C>,
    terminal: &TerminalName,
    error: AttachTerminalError,
) -> AttachError<api::TerminalEnd> {
    let ended = AttachError::Ended {
        end: api::TerminalEnd::SessionEnded,
    };
    match error {
        AttachTerminalError::NotThere { .. } => ended,
        AttachTerminalError::NoRuntime { reason, .. } => not_attached(reason, api::Lasts::ForGood),
        AttachTerminalError::NotAttached { reason, .. } => {
            match client.read_terminal(terminal).await {
                Err(ReadTerminalError::NotThere { .. }) => ended,
                Ok(_) | Err(ReadTerminalError::NotRead { .. }) => {
                    not_attached(reason, api::Lasts::ForNow)
                }
            }
        }
    }
}

/// The terminal of a session cannot be shown for as long as this `lasts`, and its follower hears why.
fn not_attached(reason: String, lasts: api::Lasts) -> AttachError<api::TerminalEnd> {
    AttachError::Ended {
        end: api::TerminalEnd::NotShown { reason, lasts },
    }
}

/// Why my shell in a directory was not shown, as the wire says it.
fn shell_not_shown(error: OpenShellError) -> api::OpenTerminalError {
    match error {
        OpenShellError::DirectoryUnusable { directory, reason } => {
            api::OpenTerminalError::DirectoryUnusable { directory, reason }
        }
        OpenShellError::Refused {
            error: ShellRefusal::NotShown { reason, .. },
        } => api::OpenTerminalError::NotShown { reason },
        OpenShellError::Refused {
            error: ShellRefusal::StartUnclear { reason, .. },
        } => api::OpenTerminalError::NotKnown { reason },
        other => api::OpenTerminalError::NotStarted {
            reason: other.to_string(),
        },
    }
}

/// Why the terminal of a session was not shown, as the wire says it.
fn session_not_shown(error: OpenSessionError) -> api::OpenTerminalError {
    if let OpenSessionError::Refused {
        error: Refusal::NotShown { reason, .. },
    } = error
    {
        return api::OpenTerminalError::NotShown { reason };
    }
    match terminal_not_started(error) {
        api::StartTerminalError::UnknownSession => api::OpenTerminalError::UnknownSession,
        api::StartTerminalError::DirectoryGone { directory } => {
            api::OpenTerminalError::DirectoryGone { directory }
        }
        api::StartTerminalError::DirectoryUnreachable { directory, reason } => {
            api::OpenTerminalError::DirectoryUnreachable { directory, reason }
        }
        api::StartTerminalError::NotStarted { reason } => {
            api::OpenTerminalError::NotStarted { reason }
        }
        api::StartTerminalError::NotKnown { reason } => api::OpenTerminalError::NotKnown { reason },
        api::StartTerminalError::StartedNotKept { terminal, reason } => {
            api::OpenTerminalError::StartedNotKept { terminal, reason }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use komrade_git::GitoxideBackend;
    use komrade_machine::{
        Config, GitUnavailable, Session, SessionStore, WorktreeManager, WorktreesUnavailable,
    };
    use komrade_pty::PtyName;
    use komrade_pty::{MockPtyBackend, MockPtyCall};
    use komrade_session::{
        Lobby, MemorySeat, MemorySessionStore, SeatCall, SessionsEvent, Show, TerminalName,
    };
    use komrade_session_files::SessionFiles;
    use komrade_workspaces::MemoryCheckouts;

    use super::*;
    use crate::checkouts::WorkspaceRows;

    const SESSION: &str = "a1b2c3d4";
    const TMUX: &str = "widgets/one";

    /// The sessions of a registry, which is in a directory of the test's own unless it says another one, run as
    /// terminals in memory, with no `[terminal] focus`.
    pub(crate) struct Sessions<S = SessionFiles> {
        pub(crate) config: Config,
        pub(crate) registry: S,
        pub(crate) pty: MockPtyBackend,
        pub(crate) seat: MemorySeat,
        /// The repository that worktrees are made in.
        pub(crate) git: Option<GitoxideBackend>,
        /// Who is told what happened to a session.
        pub(crate) told: Option<tokio::sync::mpsc::UnboundedSender<komrade_session::SessionsEvent>>,
    }

    impl<S> Sessions<S> {
        /// Those that `registry` keeps, with no terminal that is alive, no repository, and nobody who is told or looks.
        pub(crate) fn kept_in(registry: S) -> Self {
            Self {
                config: Config::default(),
                registry,
                pty: MockPtyBackend::default(),
                seat: MemorySeat::outside(),
                git: None,
                told: None,
            }
        }
    }

    /// There is no repository to make a worktree in.
    pub(crate) fn in_no_repository() -> ClientIn<Sessions> {
        Arc::new(|repository| Err(format!("no `{}` in this test", repository.display())))
    }

    fn ending(id: SessionId, caller: Option<api::Caller>) -> api::EndSession {
        api::EndSession { id, caller }
    }

    impl<S: SessionStore> Context for Sessions<S> {
        type Git = GitoxideBackend;
        type Sessions = S;
        type Pty = MockPtyBackend;
        type Seat = MemorySeat;

        fn config(&self) -> &Config {
            &self.config
        }

        fn git(&self) -> komrade_machine::Result<&GitoxideBackend, GitUnavailable> {
            self.git.as_ref().ok_or_else(|| GitUnavailable.into())
        }

        fn sessions(&self) -> &S {
            &self.registry
        }

        fn pty(&self) -> Option<&MockPtyBackend> {
            Some(&self.pty)
        }

        fn seat(&self) -> &MemorySeat {
            &self.seat
        }

        fn tell(&self, event: komrade_session::SessionsEvent) {
            if let Some(told) = &self.told {
                told.send(event).unwrap();
            }
        }

        fn worktrees(
            &self,
        ) -> komrade_machine::Result<WorktreeManager<'_, &GitoxideBackend>, WorktreesUnavailable>
        {
            let git = self.git.as_ref().ok_or(WorktreesUnavailable)?;
            Ok(WorktreeManager::new(
                git,
                &self.config.worktree,
                &self.config.branch,
                None,
            ))
        }
    }

    type Machine = MachineSessions<Sessions, MemoryCheckouts>;

    /// The session [`SESSION`] in its worktree in `dir`, whose tmux session is [`TMUX`], alive when `pty` says so.
    async fn machine(dir: &tempfile::TempDir, pty: MockPtyBackend) -> Machine {
        machine_with(dir, pty, MemorySeat::outside()).await
    }

    /// The same, with whoever looks at its terminals at `seat`.
    async fn machine_with(
        dir: &tempfile::TempDir,
        pty: MockPtyBackend,
        seat: MemorySeat,
    ) -> Machine {
        let worktree = dir.path().join("one");
        std::fs::create_dir(&worktree).unwrap();
        let registry = SessionFiles::open(dir.path().join("sessions")).unwrap();
        let session = Session::builder()
            .id(SESSION)
            .path(&worktree)
            .branch("feature/one")
            .prompt("one")
            .created_at(chrono::DateTime::UNIX_EPOCH)
            .terminal(TMUX)
            .build();
        registry.save(&session).await.unwrap();
        let context = Sessions {
            config: Config::default(),
            registry,
            pty,
            seat,
            git: None,
            told: None,
        };
        let client = Arc::new(Client::new(context));
        MachineSessions::new(client, in_no_repository(), MemoryCheckouts::default())
    }

    #[tokio::test]
    async fn the_main_session_is_the_one_i_named_and_stays_it_while_its_record_cannot_be_read() {
        let in_workspace = |id: &str, first_agent_at| Session {
            place: Place::Workspace {
                workspace: "komrade/one".parse().unwrap(),
            },
            name: Some(name(id)),
            first_agent_at,
            ..Session::builder()
                .id(id)
                .path("/git/komrade/one")
                .branch("")
                .created_at(chrono::DateTime::UNIX_EPOCH)
                .terminal(format!("komrade/one/{id}").as_str())
                .build()
        };
        let agent = Some(chrono::DateTime::UNIX_EPOCH);
        let kept =
            MemorySessionStore::with([in_workspace("one", agent), in_workspace("two", None)]);
        let (told, mut events) = tokio::sync::mpsc::unbounded_channel();
        let context = Sessions {
            told: Some(told),
            ..Sessions::kept_in(kept)
        };
        let nowhere: ClientIn<Sessions<MemorySessionStore>> =
            Arc::new(|_| Err("no repository in this test".to_owned()));
        let client = Arc::new(Client::new(context));
        let sessions =
            MachineSessions::new(Arc::clone(&client), nowhere, MemoryCheckouts::default());
        let main = async || {
            let mains = sessions.addresses().await.unwrap().mains;
            let listed = sessions.list().await.unwrap().sessions;
            let mut listed = listed.into_iter();
            let listed = listed.find(|it| it.role == api::SessionRole::Main);
            (mains.into_values().next(), listed.map(|it| it.id))
        };
        let both = |id: &str| (Some(SessionId::from(id)), Some(SessionId::from(id)));
        assert_eq!(main().await, both("one"));

        let named = sessions.set_main("two".into()).await.unwrap();
        assert_eq!(named.role, api::SessionRole::Main);
        assert_eq!(main().await, both("two"));
        let event = events.try_recv().unwrap();
        assert!(matches!(event, SessionsEvent::MainSessionNamed { .. }));

        let rename = |id: &str, to: &str| api::RenameSession {
            id: id.into(),
            name: name(to),
        };
        let renamed = sessions.rename(rename("two", "chief")).await.unwrap();
        assert_eq!(renamed.role, api::SessionRole::Main);

        client.context().registry.make_unreadable("two".into());
        assert_eq!(main().await, (Some("two".into()), None), "its mail waits");
        assert_eq!(events.try_recv().unwrap(), SessionsEvent::RecordsReadable);
        assert!(events.try_recv().is_err(), "it is told once");
        let renamed = sessions.rename(rename("one", "first")).await.unwrap();
        assert_eq!(renamed.role, api::SessionRole::Other);

        sessions.set_main("one".into()).await.unwrap();
        assert_eq!(main().await, both("one"));
        assert_eq!(
            sessions.set_main("gone".into()).await,
            Err(api::SetMainSessionError::UnknownSession)
        );
    }

    /// Opening the session `id` in the client that I used last.
    fn by_id(id: &str) -> api::OpenTerminal {
        api::OpenTerminal {
            of: api::TerminalOf::Session {
                id: SessionId::from(id),
            },
            client: None,
        }
    }

    /// The terminals that were shown, each with where.
    fn shown(sessions: &Machine) -> Vec<(TerminalName, Show)> {
        sessions.client.context().seat().shown()
    }

    /// The terminal `name`, shown at the seat that I used last.
    fn at_last_used(name: &str) -> (TerminalName, Show) {
        (TerminalName::new(name), Show::LastUsed)
    }

    /// The terminal `name`, shown at the seat [`CLIENT`].
    fn at_client(name: &str) -> (TerminalName, Show) {
        let seat = SeatName::new(CLIENT);
        (TerminalName::new(name), Show::At { seat })
    }

    /// The terminals that everybody was taken from, each with where to.
    fn moved(sessions: &Machine) -> Vec<(TerminalName, TerminalName)> {
        sessions.client.context().seat().moved()
    }

    #[tokio::test]
    async fn the_list_says_what_the_agent_of_a_session_does_as_it_was_reported() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let report = |second, event| api::ReportAgent {
            session: SessionId::from(SESSION),
            cli: api::AgentCli::Claude,
            run: "one".to_owned(),
            process: None,
            at: chrono::DateTime::from_timestamp(second, 0).unwrap(),
            order: u64::try_from(second).unwrap(),
            conversation: None,
            wants: None,
            event,
        };
        assert_eq!(sessions.list().await.unwrap().sessions[0].agent, None);

        let started = report(1, api::AgentEvent::Started);
        sessions.report_agent(started).await.unwrap();
        let status = api::AgentState::Blocked {
            on: Some(api::BlockedOn::Auth),
        };
        let who = api::Speaker::Agent;
        let blocked = report(2, api::AgentEvent::Became { status, who });
        let reported = sessions.report_agent(blocked).await.unwrap();

        assert_eq!(reported, api::Reported::Changed);
        let agent = sessions.list().await.unwrap().sessions[0].agent.unwrap();
        assert_eq!(agent.status, status);
        assert_eq!(agent.since.timestamp(), 2);
    }

    #[tokio::test]
    async fn the_agent_of_a_session_is_not_forgotten_while_its_record_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let files = AgentFiles::new(dir.path().join("agents"));
        sessions.agents = Arc::new(AgentsSeen::over(files.clone()));
        let id = SessionId::from(SESSION);
        let report = |order, conversation, event| komrade_agent_status::AgentReport {
            cli: komrade_agents::AgentCli::Claude,
            run: AgentRun::new("one"),
            moment: komrade_agent_status::Moment {
                at: chrono::DateTime::UNIX_EPOCH,
                order,
            },
            process: None,
            conversation,
            wants: None,
            event,
        };
        let started = report(1, None, komrade_agents::AgentEvent::Started);
        files.take(&id, started).unwrap();
        let named = Some(komrade_agents::ConversationId::new("7c41e0b2").unwrap());
        let ended = report(2, named, komrade_agents::AgentEvent::Ended);
        files.take(&id, ended).unwrap();
        let known = files.read(&id).unwrap().unwrap();
        assert!(known.conversation.is_some());
        let record = dir.path().join(format!("sessions/{SESSION}.toml"));
        let readable = std::fs::read_to_string(&record).unwrap();
        std::fs::write(&record, "of another komrade").unwrap();

        assert_eq!(sessions.list().await.unwrap().sessions, []);
        std::fs::write(&record, readable).unwrap();

        let listed = sessions.list().await.unwrap().sessions;
        let conversation = listed[0].conversation.as_ref();
        assert_eq!(conversation.map(|it| it.id.as_str()), Some("7c41e0b2"));
    }

    /// Tells each time that the questions look who stands still.
    struct Looks(tokio::sync::mpsc::UnboundedSender<()>);

    impl komrade_questions::Askers for Looks {
        async fn still_asks(&self, _: &komrade_questions::Asker) -> komrade_questions::StillAsks {
            komrade_questions::StillAsks::NotKnown
        }

        async fn refs(
            &self,
            _: Option<&komrade_kernel::SessionAddress>,
        ) -> Vec<komrade_questions::QuestionRef> {
            Vec::new()
        }

        async fn in_terminals(
            &self,
        ) -> Result<komrade_questions::SeenInTerminals, komrade_questions::AskersError> {
            self.0.send(()).unwrap();
            Ok(komrade_questions::SeenInTerminals::default())
        }
    }

    #[tokio::test]
    async fn the_questions_look_at_once_when_an_agent_reports_that_it_waits_for_me() {
        use komrade_control_server::FeatureServer as _;

        let (looks, mut looked) = tokio::sync::mpsc::unbounded_channel();
        let config = komrade_questions::QuestionsConfig {
            look_every: Duration::from_secs(3_600),
            ..komrade_questions::QuestionsConfig::default()
        };
        let run = komrade_control_api::RunId::from_random_bits(7);
        let store = komrade_questions::MemoryQuestionStore::new();
        let no_mail = komrade_questions_server::NoMail;
        let started = komrade_questions_server::QuestionsServer::start(
            Looks(looks),
            no_mail,
            store,
            config,
            run,
        );
        let (questions, _events) = started.await.unwrap();
        let mounted = Arc::new(Mounted::default());
        mounted.questions.get_or_init(|| questions.clone());
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let sessions = sessions.next_to(mounted);
        let limit = Duration::from_secs(10);
        questions.followers_changed(1);
        tokio::time::timeout(limit, looked.recv()).await.unwrap();

        let started = told(SESSION, 1, api::AgentEvent::Started);
        sessions.report_agent(started).await.unwrap();
        assert!(looked.try_recv().is_err(), "nobody waits yet");
        let status = api::AgentState::Blocked {
            on: Some(api::BlockedOn::Question),
        };
        let who = api::Speaker::Agent;
        let blocked = told(SESSION, 2, api::AgentEvent::Became { status, who });
        sessions.report_agent(blocked).await.unwrap();

        let look = tokio::time::timeout(limit, looked.recv()).await;
        assert_eq!(look.unwrap(), Some(()));
    }

    fn told(session: &str, order: u64, event: api::AgentEvent) -> api::ReportAgent {
        api::ReportAgent {
            session: SessionId::from(session),
            cli: api::AgentCli::Claude,
            run: session.to_owned(),
            process: None,
            at: chrono::DateTime::UNIX_EPOCH,
            order,
            conversation: Some("7c41e0b2".to_owned()),
            wants: None,
            event,
        }
    }

    /// The agent of `session` starts to work.
    async fn works(sessions: &Machine, session: &str) {
        let (status, who) = (api::AgentState::Working, api::Speaker::Agent);
        for report in [
            told(session, 1, api::AgentEvent::Started),
            told(session, 2, api::AgentEvent::Became { status, who }),
        ] {
            sessions.report_agent(report).await.unwrap();
        }
    }

    #[tokio::test]
    async fn who_asked_is_gone_with_the_session_and_not_known_while_nobody_reported_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let since = async |session: &str| {
            let asked = AskedAt {
                session: session.into(),
                run: SESSION.to_owned(),
                process: None,
                helper: None,
                order: 3,
            };
            sessions.waits_since(asked).await
        };

        assert_eq!(since(SESSION).await, WaitsSince::NotKnown);
        works(&sessions, SESSION).await;
        assert_eq!(since(SESSION).await, WaitsSince::Waits);
        assert_eq!(since("0c7e55aa").await, WaitsSince::Gone);
    }

    #[tokio::test]
    async fn who_asked_is_gone_with_the_terminal_and_not_known_while_that_is_there_or_not_listed() {
        // As after a power cut: the question is kept, and nothing is left of what the agent did.
        let since = async |pty: MockPtyBackend| {
            let dir = tempfile::tempdir().unwrap();
            let sessions = machine(&dir, pty).await;
            let asked = AskedAt {
                session: SESSION.into(),
                run: SESSION.to_owned(),
                process: None,
                helper: None,
                order: 3,
            };
            sessions.waits_since(asked).await
        };
        let not_listed = MockPtyBackend::new();
        not_listed.fail_to_list("tmux does not answer");

        let there = MockPtyBackend::new().with_alive(TMUX);
        assert_eq!(since(there).await, WaitsSince::NotKnown);
        assert_eq!(since(not_listed).await, WaitsSince::NotKnown);
        assert_eq!(since(MockPtyBackend::new()).await, WaitsSince::Gone);
    }

    #[tokio::test]
    async fn who_asked_was_interrupted_when_their_agent_says_that_first() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        works(&sessions, SESSION).await;
        let status = api::AgentState::Idle;
        let who = api::Speaker::AgentAlone;
        let interrupted = told(SESSION, 4, api::AgentEvent::Became { status, who });
        sessions.report_agent(interrupted).await.unwrap();

        let asked = AskedAt {
            session: SESSION.into(),
            run: SESSION.to_owned(),
            process: None,
            helper: None,
            order: 3,
        };
        assert_eq!(sessions.waits_since(asked).await, WaitsSince::Interrupted);
    }

    #[tokio::test]
    async fn an_agent_works_while_a_helper_of_it_waits_for_me_and_is_not_known_once_it_exited() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let workspace: WorkspaceAddress = "widgets/one".parse().unwrap();
        let place = api::Place::Workspace {
            workspace: workspace.clone(),
        };
        let agent = async || {
            let places = [(dir.path().join("one"), place.clone())].into();
            let of_it = sessions.sessions_of(&workspace, places).await.unwrap();
            of_it[0].agent
        };
        let none_yet = agent().await;
        works(&sessions, SESSION).await;
        let status = api::AgentState::Blocked {
            on: Some(api::BlockedOn::Permission),
        };
        let who = api::Speaker::Helper("a7".to_owned());
        let blocked = told(SESSION, 3, api::AgentEvent::Became { status, who });
        sessions.report_agent(blocked).await.unwrap();

        let shown = sessions.list().await.unwrap().sessions[0].agent.unwrap();
        let while_blocked = agent().await;
        let exited = told(SESSION, 4, api::AgentEvent::Ended);
        sessions.report_agent(exited).await.unwrap();

        assert_eq!(none_yet, komrade_sessions_server::AgentIs::NotWorking);
        assert_eq!(shown.status, status);
        assert_eq!(while_blocked, komrade_sessions_server::AgentIs::Working);
        assert_eq!(agent().await, komrade_sessions_server::AgentIs::NotKnown);
    }

    #[tokio::test]
    async fn a_shell_that_rests_holds_back_an_end_that_is_to_end_nobody() {
        let dir = tempfile::tempdir().unwrap();
        let worktree = dir.path().join("one");
        let pty = MockPtyBackend::new().with_alive_at(&worktree, TMUX);
        let sessions = machine(&dir, pty).await;
        let workspace: WorkspaceAddress = "widgets/one".parse().unwrap();
        let place = api::Place::Workspace {
            workspace: workspace.clone(),
        };
        let end = |while_working| {
            let places = BTreeMap::from([(worktree.clone(), place.clone())]);
            let workspace = workspace.clone();
            sessions.end_all_of(AskedBy::Me, workspace, places, vec![], while_working, None)
        };

        let held_back = end(WhileWorking::NoneAtAll).await;
        let there = sessions.list().await.unwrap().sessions;
        let ended = end(WhileWorking::Named(BTreeSet::new())).await;

        let Err(EndAllError::HeldBack { sessions: holding }) = held_back else {
            panic!("{held_back:?}");
        };
        assert_eq!(holding.len(), 1);
        assert_eq!(there.len(), 1);
        assert_eq!(there[0].state, api::TerminalState::Live);
        assert_eq!(ended, Ok(()));
        let there = sessions.list().await.unwrap().sessions;
        assert!(there.is_empty(), "nobody is held back once all may end");
    }

    #[tokio::test]
    async fn an_agent_that_came_since_the_sessions_were_read_holds_back_every_one_of_them() {
        let dir = tempfile::tempdir().unwrap();
        let worktree = dir.path().join("one");
        let pty = MockPtyBackend::new().with_alive_at(&worktree, TMUX);
        let sessions = machine(&dir, pty).await;
        let workspace: WorkspaceAddress = "widgets/one".parse().unwrap();
        let place = api::Place::Workspace {
            workspace: workspace.clone(),
        };
        // Nobody stated whose the directory is, as right after a start of the daemon: it is said with each request.
        let places = || BTreeMap::from([(worktree.clone(), place.clone())]);
        let end = |named: &[SessionId]| {
            let named = WhileWorking::Named(named.iter().cloned().collect());
            sessions.end_all_of(
                AskedBy::Me,
                workspace.clone(),
                places(),
                vec![],
                named,
                None,
            )
        };
        works(&sessions, SESSION).await;
        let read = sessions.sessions_of(&workspace, places()).await.unwrap();
        let read: Vec<_> = read.into_iter().map(|it| it.id).collect();

        let start = api::StartSession {
            directory: worktree.clone(),
            place: Some(place.clone()),
            name: Some("docs".parse().unwrap()),
            prompt: None,
            command: None,
        };
        let later = sessions.start(AskedBy::Me, start).await.unwrap();
        works(&sessions, later.id.as_str()).await;
        let refused = end(&read).await;
        let alive = sessions.list().await.unwrap().sessions;
        let ended = end(&[read[0].clone(), later.id.clone()]).await;

        assert_eq!(read, [SessionId::from(SESSION)]);
        let held_back = SessionOfWorkspace {
            id: later.id.clone(),
            terminal: later.terminal.clone(),
            agent: komrade_sessions_server::AgentIs::Working,
        };
        let sessions_held = vec![held_back];
        assert_eq!(
            refused,
            Err(EndAllError::HeldBack {
                sessions: sessions_held
            })
        );
        assert_eq!(alive.len(), 2);
        let is_live = |it: &api::Session| it.state == api::TerminalState::Live;
        assert!(alive.iter().all(is_live), "{alive:?}");
        assert_eq!(ended, Ok(()));
        assert!(sessions.list().await.unwrap().sessions.is_empty());
    }

    /// Waits until `is_so`, which comes a moment after something else.
    async fn soon(mut is_so: impl AsyncFnMut() -> bool) {
        let waits = async {
            while !is_so().await {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let limit = Duration::from_secs(10);
        let is_so = tokio::time::timeout(limit, waits).await;
        is_so.expect("it is so in time");
    }

    #[tokio::test]
    async fn an_agent_goes_on_with_its_last_conversation_when_its_terminal_starts_again() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let sessions = sessions.starting_agents_with("'/bin/komrade'");
        let id = || SessionId::from(SESSION);

        // It had no agent: my shell alone.
        assert_eq!(sessions.open(by_id(SESSION)).await, Ok(Opened::Started));
        let ended = || sessions.client.pty().unwrap().mark_dead(&TMUX.into());
        ended();
        for (order, conversation, event) in [
            (1, None, api::AgentEvent::Started),
            (2, Some("7c41e0b2"), api::AgentEvent::Opened),
        ] {
            let report = api::ReportAgent {
                session: id(),
                cli: api::AgentCli::Claude,
                run: "one".to_owned(),
                process: None,
                at: api::Timestamp::UNIX_EPOCH,
                order,
                conversation: conversation.map(str::to_owned),
                wants: None,
                event,
            };
            sessions.report_agent(report).await.unwrap();
        }

        let conversation = api::Conversation {
            cli: api::AgentCli::Claude,
            id: "7c41e0b2".to_owned(),
        };
        let listed = sessions.list().await.unwrap().sessions;
        assert_eq!(listed[0].conversation, Some(conversation));
        soon(async || sessions.agents.unkept(&id()).is_none()).await;
        assert!(typed(&sessions).is_empty());

        assert_eq!(sessions.open(by_id(SESSION)).await, Ok(Opened::Started));
        soon(async || !typed(&sessions).is_empty()).await;
        assert_eq!(sessions.open(by_id(SESSION)).await, Ok(Opened::Shown));
        assert_eq!(typed(&sessions), ["'/bin/komrade' agent claude --resume"]);
        let runs = sessions.agent_runs(id()).await;
        assert!(matches!(runs, AgentRuns::NotKnown { .. }), "{runs:?}");

        ended();
        sessions.client.pty().unwrap().fail_to_type("busy");
        assert_eq!(sessions.open(by_id(SESSION)).await, Ok(Opened::Started));
        soon(async || {
            let calls = sessions.client.context().seat().calls();
            let name = TerminalName::new(TMUX);
            let announced =
                |call: &SeatCall| matches!(call, SeatCall::Announce(at, _) if *at == name);
            calls.iter().any(announced)
        })
        .await;
    }

    #[tokio::test]
    async fn an_agent_whose_line_may_have_been_typed_is_not_said_to_have_stayed_away() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = with_a_conversation(&dir).await;
        let pty = sessions.client.pty().unwrap();
        pty.typing_is_not_known("tmux did not answer");

        assert_eq!(sessions.open(by_id(SESSION)).await, Ok(Opened::Started));

        let announced = || {
            let calls = sessions.client.context().seat().calls();
            calls.into_iter().find_map(|call| match call {
                SeatCall::Announce(_, said) => Some(said),
                _ => None,
            })
        };
        soon(async || announced().is_some()).await;
        let said = format!("{:?}", announced().unwrap());
        assert!(
            said.contains("not known whether the agent goes on"),
            "{said}"
        );
        assert!(sessions.starting.is_pending(&SessionId::from(SESSION)));
    }

    /// The agent of the session, whose terminal is down, was in a conversation.
    async fn with_a_conversation(dir: &tempfile::TempDir) -> Machine {
        let sessions = machine(dir, MockPtyBackend::new()).await;
        in_a_conversation(sessions).await
    }

    async fn in_a_conversation(sessions: Machine) -> Machine {
        let sessions = sessions.starting_agents_with("'/bin/komrade'");
        let report = |order, conversation: Option<&str>, event| api::ReportAgent {
            session: SessionId::from(SESSION),
            cli: api::AgentCli::Claude,
            run: "one".to_owned(),
            process: None,
            at: api::Timestamp::UNIX_EPOCH,
            order,
            conversation: conversation.map(str::to_owned),
            wants: None,
            event,
        };
        for report in [
            report(1, None, api::AgentEvent::Started),
            report(2, Some("7c41e0b2"), api::AgentEvent::Opened),
        ] {
            sessions.report_agent(report).await.unwrap();
        }
        sessions
    }

    #[tokio::test]
    async fn no_agent_starts_unless_i_open_its_session() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = with_a_conversation(&dir).await;
        let id = || SessionId::from(SESSION);

        // What HQ does when it starts, shows a workspace, or finds the daemon again.
        for sizing in [api::Sizing::GivesWay, api::Sizing::Fits] {
            let attached = sessions.attach(id(), view(80, 24, sizing)).await;
            assert!(attached.is_err(), "its terminal is down");
            sessions.list().await.unwrap();
        }
        let shell = api::OpenTerminal {
            of: api::TerminalOf::Shell {
                directory: dir.path().to_owned(),
            },
            client: None,
        };
        assert_eq!(sessions.open(shell).await, Ok(Opened::Started));

        let name = PtyName::from(TMUX);
        assert!(!sessions.client.pty().unwrap().spawns().contains(&name));
        assert!(typed(&sessions).is_empty());
    }

    #[tokio::test]
    async fn a_daemon_that_stops_first_answers_the_agent_that_goes_on() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = with_a_conversation(&dir).await;
        let last_lines = || sessions.last_lines().done(Duration::from_secs(9));
        sessions.client.pty().unwrap().is_not_ready(3);
        assert_eq!(sessions.open(by_id(SESSION)).await, Ok(Opened::Started));

        let its_command_runs = std::sync::atomic::AtomicBool::new(false);
        let command = async {
            soon(async || !typed(&sessions).is_empty()).await;
            // It asks which conversation it is before its agent starts.
            sessions.list().await.unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
            its_command_runs.store(true, std::sync::atomic::Ordering::Relaxed);
            let started = told(SESSION, 1, api::AgentEvent::Started);
            sessions.report_agent(started).await.unwrap();
        };
        let stops = async {
            let done = last_lines().await;
            assert!(
                its_command_runs.load(std::sync::atomic::Ordering::Relaxed),
                "it is served"
            );
            done
        };
        let (done, ()) = tokio::join!(stops, command);

        assert!(done.is_ok());
    }

    #[tokio::test]
    async fn a_daemon_that_stops_starts_no_terminal_any_more_also_when_it_waited_in_vain() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = with_a_conversation(&dir).await;
        let still = sessions.lines.begin(SessionId::from("another"));
        let _ = sessions.last_lines().done(Duration::from_millis(1)).await;
        drop(still);
        let _ = sessions.last_lines().done(Duration::from_secs(9)).await;

        let id = SessionId::from(SESSION);
        let directory = dir.path().join("one");
        let start = with_an_agent(directory.clone(), "fix it");
        let refused = [
            sessions
                .open(by_id(SESSION))
                .await
                .map(drop)
                .map_err(|it| it.to_string()),
            sessions
                .start_terminal(id)
                .await
                .map(drop)
                .map_err(|it| it.to_string()),
            sessions
                .start_with_agent(AskedBy::Me, start)
                .await
                .map(drop)
                .map_err(|it| it.to_string()),
            sessions
                .start_shell(directory)
                .await
                .map(drop)
                .map_err(|it| it.to_string()),
        ];

        for refused in refused {
            let reason = refused.unwrap_err();
            assert!(reason.contains("the daemon stops"), "{reason}");
        }
        assert!(sessions.client.pty().unwrap().spawns().is_empty());
    }

    #[tokio::test]
    async fn a_daemon_that_stops_still_shows_a_session_whose_terminal_runs() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let _ = sessions.last_lines().done(Duration::from_secs(9)).await;

        assert_eq!(sessions.open(by_id(SESSION)).await, Ok(Opened::Shown));
        let ran = sessions.start_terminal(SessionId::from(SESSION)).await;
        assert_eq!(ran.unwrap().outcome, api::TerminalOutcome::Ran);
    }

    #[tokio::test]
    async fn a_daemon_that_stops_types_the_command_of_a_new_session_first() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = Arc::new(machine(&dir, MockPtyBackend::new()).await);
        sessions.client.pty().unwrap().is_not_ready(5);
        let start = api::StartSession {
            directory: dir.path().to_owned(),
            place: None,
            name: None,
            prompt: None,
            command: Some(api::CommandLine::new("just test").unwrap()),
        };
        let starting = Arc::clone(&sessions);
        let started = tokio::spawn(async move { starting.start(AskedBy::Me, start).await });
        soon(async || !sessions.client.pty().unwrap().spawns().is_empty()).await;

        let done = sessions.last_lines().done(Duration::from_secs(10)).await;

        assert!(done.is_ok());
        assert_eq!(typed(&sessions), ["just test"]);
        assert!(started.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn several_opens_at_once_start_one_agent() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = with_a_conversation(&dir).await;
        let id = || SessionId::from(SESSION);
        sessions.client.pty().unwrap().is_not_ready(3);

        let (one, other, started) = tokio::join!(
            sessions.open(by_id(SESSION)),
            sessions.open(by_id(SESSION)),
            sessions.start_terminal(id()),
        );
        // The line of the first is still to be typed.
        let later = sessions.open(by_id(SESSION)).await;

        let outcomes = [one.unwrap(), other.unwrap(), later.unwrap()];
        let restarts = outcomes.iter().filter(|it| **it == Opened::Started).count()
            + usize::from(started.unwrap().outcome == api::TerminalOutcome::Started);
        assert_eq!(restarts, 1);
        soon(async || !typed(&sessions).is_empty()).await;
        assert_eq!(typed(&sessions), ["'/bin/komrade' agent claude --resume"]);
        // Only a terminal that starts is typed in.
        let name = PtyName::from(TMUX);
        assert_eq!(sessions.client.pty().unwrap().spawns(), [name]);
    }

    #[tokio::test]
    async fn an_agent_goes_on_also_when_its_terminal_could_not_be_shown() {
        let dir = tempfile::tempdir().unwrap();
        let pty = MockPtyBackend::new();
        let kept_out_when_shown = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seat = MemorySeat::outside().telling({
            let (pty, kept_out) = (pty.clone(), Arc::clone(&kept_out_when_shown));
            move |_| {
                let calls = pty.calls();
                let is_so = calls
                    .iter()
                    .any(|call| matches!(call, MockPtyCall::KeepKeysOut { .. }));
                kept_out.lock().unwrap().push(is_so);
            }
        });
        let sessions = in_a_conversation(machine_with(&dir, pty, seat).await).await;
        let in_no_client = api::OpenTerminal {
            client: Some(api::ClientName::new("/dev/ttys9").unwrap()),
            ..by_id(SESSION)
        };

        assert!(sessions.open(in_no_client).await.is_err());

        soon(async || !typed(&sessions).is_empty()).await;
        assert_eq!(typed(&sessions), ["'/bin/komrade' agent claude --resume"]);
        assert_eq!(*kept_out_when_shown.lock().unwrap(), [true]);
    }

    #[tokio::test]
    async fn an_agent_goes_on_also_when_its_session_could_not_be_kept() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let sessions = with_a_conversation(&dir).await;
        let id = || SessionId::from(SESSION);
        soon(async || sessions.agents.unkept(&id()).is_none()).await;
        let records = dir.path().join("sessions");
        let allow = |mode| std::fs::set_permissions(&records, PermissionsExt::from_mode(mode));

        allow(0o500).unwrap();
        let started = sessions.start_terminal(id()).await;
        allow(0o700).unwrap();

        let not_kept = matches!(started, Err(api::StartTerminalError::StartedNotKept { .. }));
        assert!(not_kept, "{started:?}");
        soon(async || !typed(&sessions).is_empty()).await;
    }

    #[tokio::test]
    async fn a_session_that_i_open_or_attach_to_in_front_is_looked_at() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let report = |order, event| api::ReportAgent {
            session: SessionId::from(SESSION),
            cli: api::AgentCli::Claude,
            run: "one".to_owned(),
            process: None,
            at: api::Timestamp::UNIX_EPOCH,
            order,
            conversation: None,
            wants: None,
            event,
        };
        let done = |order| {
            let (status, who) = (api::AgentState::Done, api::Speaker::Agent);
            report(order, api::AgentEvent::Became { status, who })
        };
        let status = async || {
            let seen = sessions.list().await.unwrap();
            seen.sessions[0].agent.unwrap().status
        };
        let id = || SessionId::from(SESSION);
        let started = report(1, api::AgentEvent::Started);
        sessions.report_agent(started).await.unwrap();

        sessions.report_agent(done(2)).await.unwrap();
        let behind = view(80, 24, api::Sizing::GivesWay);
        let tab = sessions.attach(id(), behind).await.ok().unwrap();
        assert_eq!(status().await, api::AgentState::Done);
        tab.set_sizing(api::Sizing::Fits).await;
        assert_eq!(status().await, api::AgentState::Idle);

        sessions.report_agent(done(3)).await.unwrap();
        tab.set_sizing(api::Sizing::GivesWay).await;
        assert_eq!(status().await, api::AgentState::Done);
        let front = view(80, 24, api::Sizing::Fits);
        let _front = sessions.attach(id(), front).await.ok().unwrap();
        assert_eq!(status().await, api::AgentState::Idle);

        sessions.report_agent(done(4)).await.unwrap();
        assert_eq!(status().await, api::AgentState::Done);
        sessions.open(by_id(SESSION)).await.unwrap();
        assert_eq!(status().await, api::AgentState::Idle);
    }

    #[test]
    fn no_session_ends_for_a_workspace_that_nobody_waits_for_any_more() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        runtime.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let worktree = dir.path().join("one");
            let pty = MockPtyBackend::new().with_alive_at(&worktree, TMUX);
            let sessions = machine(&dir, pty).await;
            let workspace: WorkspaceAddress = "widgets/one".parse().unwrap();
            let place = api::Place::Workspace {
                workspace: workspace.clone(),
            };
            // As a tmux that hangs: the one thread that may wait is taken.
            let (recovers, hangs) = std::sync::mpsc::channel::<()>();
            let hanging = tokio::task::spawn_blocking(move || hangs.recv());

            let ending = sessions.end_all_of(
                AskedBy::Me,
                workspace,
                [(worktree, place)].into(),
                vec![],
                WhileWorking::Each,
                None,
            );
            let ended = tokio::time::timeout(std::time::Duration::from_millis(50), ending).await;
            recovers.send(()).unwrap();
            hanging.await.unwrap().unwrap();
            // It waits for that thread too, so what was asked before is done.
            let seen = sessions.list().await.unwrap();

            assert!(ended.is_err());
            assert_eq!(seen.sessions.len(), 1);
            assert_eq!(seen.sessions[0].state, api::TerminalState::Live);
        });
    }

    #[tokio::test]
    async fn a_worktree_is_made_for_a_session_while_another_is_removed_and_not_from_the_one_that_goes()
     {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let worktree = dir.path().join("one");
        let start = |directory: &Path| api::StartSessionInWorktree {
            directory: directory.into(),
            prompt: Some("fix inbox".to_owned()),
            branch: None,
        };
        let _removing = sessions.removing.lock().await;
        let _going = sessions.going.begin(&worktree);

        let limit = std::time::Duration::from_secs(10);
        let next_to_it = sessions.start_in_worktree(AskedBy::Me, start(dir.path()));
        let next_to_it = tokio::time::timeout(limit, next_to_it).await;
        let from_it = sessions
            .start_in_worktree(AskedBy::Me, start(&worktree))
            .await;

        assert!(
            matches!(
                next_to_it,
                Ok(Err(api::StartSessionError::WorktreeNotMade { .. }))
            ),
            "it got as far as looking for a repository: {next_to_it:?}"
        );
        assert!(matches!(
            from_it,
            Err(api::StartSessionError::DirectoryUnusable { .. })
        ));
    }

    fn view(columns: u16, rows: u16, sizing: api::Sizing) -> api::TerminalView {
        api::TerminalView {
            size: api::TerminalSize::new(columns, rows).unwrap(),
            sizing,
        }
    }

    /// Waits until nobody is attached to [`TMUX`] any more.
    async fn all_let_go(pty: &MockPtyBackend) {
        let let_go = async {
            while pty.open_streams(&PtyName::from(TMUX)) > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        };
        let in_time = tokio::time::timeout(std::time::Duration::from_secs(10), let_go).await;
        assert!(in_time.is_ok(), "it stays attached");
    }

    #[tokio::test]
    async fn a_follower_of_a_terminal_is_a_client_of_its_own_with_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let pty = sessions.client.pty().unwrap();
        let name = PtyName::from(TMUX);
        let behind = view(80, 24, api::Sizing::GivesWay);

        let attached = sessions.attach(SessionId::from(SESSION), behind).await;
        let terminal = attached.ok().unwrap();
        pty.print(&name, b"$ ");
        let drawn = terminal.next().await;
        terminal.type_bytes(b"ls\r".to_vec()).await;
        let larger = api::TerminalSize::new(120, 40).unwrap();
        terminal.resize(larger).await;
        terminal.set_sizing(api::Sizing::Fits).await;

        assert_eq!(drawn, Output::Bytes(b"$ ".to_vec()));
        let calls = pty.calls();
        for call in [
            MockPtyCall::Stream {
                name: name.clone(),
                size: komrade_pty::PtySize {
                    columns: 80,
                    rows: 24,
                },
                sizing: komrade_pty::Sizing::GivesWay,
            },
            MockPtyCall::WriteStream {
                name: name.clone(),
                bytes: b"ls\r".to_vec(),
            },
            MockPtyCall::ResizeStream {
                name: name.clone(),
                size: komrade_pty::PtySize {
                    columns: 120,
                    rows: 40,
                },
            },
            MockPtyCall::SetSizing {
                name: name.clone(),
                sizing: komrade_pty::Sizing::Fits,
            },
        ] {
            assert!(calls.contains(&call), "{call:?} is not in {calls:?}");
        }
        drop(terminal);
        all_let_go(pty).await;
    }

    #[tokio::test]
    async fn a_follower_hears_why_a_terminal_ended_or_is_not_shown() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let pty = sessions.client.pty().unwrap();
        let name = PtyName::from(TMUX);
        let front = view(80, 24, api::Sizing::Fits);
        let attach = |id: &str| sessions.attach(SessionId::from(id), front);

        let detached = attach(SESSION).await.ok().unwrap();
        pty.end_streams(&name, komrade_pty::StreamEnd::Detached);
        let detached = detached.next().await;
        let ended = attach(SESSION).await.ok().unwrap();
        pty.mark_dead(&name);
        let ended = ended.next().await;
        let down = attach(SESSION).await.err();
        let unknown = attach("e5f6a7b8").await.err();

        assert_eq!(detached, Output::Ended(api::TerminalEnd::Detached));
        assert_eq!(ended, Output::Ended(api::TerminalEnd::SessionEnded));
        assert!(matches!(
            down,
            Some(AttachError::Ended {
                end: api::TerminalEnd::SessionEnded
            })
        ));
        assert!(matches!(unknown, Some(AttachError::UnknownSubject)));
        assert!(pty.spawns().is_empty(), "following starts no terminal");
    }

    #[test]
    fn a_terminal_that_nobody_waits_for_any_more_is_let_go_of_once_it_is_attached() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        runtime.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
            let pty = sessions.client.pty().unwrap();
            let front = view(80, 24, api::Sizing::Fits);
            // As a tmux that hangs: the one thread that may wait is taken.
            let (recovers, hangs) = std::sync::mpsc::channel::<()>();
            let hanging = tokio::task::spawn_blocking(move || hangs.recv());

            let attaching = sessions.attach(SessionId::from(SESSION), front);
            let attached = tokio::time::timeout(std::time::Duration::from_millis(50), attaching);
            let attached = attached.await;
            recovers.send(()).unwrap();
            hanging.await.unwrap().unwrap();
            // It waits for that thread too, so what was asked before is done.
            sessions.list().await.unwrap();

            assert!(attached.is_err());
            let is_attach = |call: &MockPtyCall| matches!(call, MockPtyCall::Stream { .. });
            assert!(pty.calls().iter().any(is_attach), "it was attached");
            all_let_go(pty).await;
        });
    }

    #[tokio::test]
    async fn a_terminal_that_ends_while_it_is_attached_to_is_one_that_ended() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let terminal = TerminalName::new(TMUX);
        let why = async || {
            let error = AttachTerminalError::NotAttached {
                name: terminal.clone(),
                reason: "tmux does not know the session any more".to_owned(),
            };
            why_not_attached(&sessions.client, &terminal, error).await
        };

        let while_it_runs = why().await;
        sessions
            .client
            .pty()
            .unwrap()
            .mark_dead(&PtyName::from(TMUX));
        let once_it_ended = why().await;
        let reason = "tmux could not be found".to_owned();
        let not_installed = AttachTerminalError::NoRuntime {
            name: terminal.clone(),
            reason: reason.clone(),
        };
        let without_tmux = why_not_attached(&sessions.client, &terminal, not_installed).await;

        assert_eq!(
            while_it_runs,
            not_attached(
                "tmux does not know the session any more".to_owned(),
                api::Lasts::ForNow
            )
        );
        assert_eq!(without_tmux, not_attached(reason, api::Lasts::ForGood));
        assert_eq!(
            once_it_ended,
            AttachError::Ended {
                end: api::TerminalEnd::SessionEnded
            }
        );
    }

    #[test]
    fn conversations_that_wait_to_be_kept_leave_the_threads_to_the_daemon() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(2)
            .build()
            .unwrap();
        let (listed, is_kept) = runtime.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let sessions = machine(&dir, MockPtyBackend::new()).await;
            let id = SessionId::from(SESSION);
            let report = |order, conversation: Option<&str>, event| api::ReportAgent {
                session: id.clone(),
                cli: api::AgentCli::Claude,
                run: "one".to_owned(),
                process: None,
                at: api::Timestamp::UNIX_EPOCH,
                order,
                conversation: conversation.map(str::to_owned),
                wants: None,
                event,
            };
            let started = report(1, None, api::AgentEvent::Started);
            sessions.report_agent(started).await.unwrap();
            let opened = report(2, Some("7c41e0b2"), api::AgentEvent::Opened);
            sessions.report_agent(opened).await.unwrap();
            soon(async || sessions.agents.unkept(&id).is_none()).await;

            // Another session changes, and takes its time.
            let changing = Arc::clone(&sessions.changing).lock_owned().await;
            let opened = report(3, Some("another"), api::AgentEvent::Opened);
            sessions.report_agent(opened).await.unwrap();
            for _ in 0..4 {
                sessions.keep_conversation(id.clone());
            }
            let limit = std::time::Duration::from_secs(5);
            let listed = tokio::time::timeout(limit, sessions.list()).await;
            drop(changing);
            let kept = soon(async || sessions.agents.unkept(&id).is_none());
            (listed, tokio::time::timeout(limit, kept).await)
        });
        runtime.shutdown_background();

        assert!(listed.is_ok(), "there is a thread for it");
        assert!(is_kept.is_ok());
    }

    #[test]
    fn work_that_piles_up_leaves_threads_to_the_archive_that_it_waits_for() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(WORK_AT_ONCE + 1)
            .build()
            .unwrap();
        let done = runtime.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let sessions = machine(&dir, MockPtyBackend::new()).await;
            let (recovers, hangs) = tokio::sync::watch::channel(false);
            let work = (0..2 * WORK_AT_ONCE).map(|_| {
                let mut hangs = hangs.clone();
                sessions.carry_out(move |_| async move {
                    hangs.wait_for(|recovered| *recovered).await.unwrap();
                    // As a store of the archive reads.
                    tokio::task::spawn_blocking(|| ()).await.unwrap();
                })
            });
            let work = futures::future::join_all(work);
            let recovers = async {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                recovers.send(true).unwrap();
            };
            let limit = std::time::Duration::from_secs(5);
            tokio::time::timeout(limit, async { tokio::join!(work, recovers) }).await
        });
        // Or a job that waits for ever would hold up the end of the test.
        runtime.shutdown_background();

        let (done, ()) = done.expect("the pool does not wait for itself");
        assert!(done.iter().all(Result::is_ok));
    }

    #[test]
    fn attaches_that_hang_leave_the_other_threads_to_the_daemon() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(ATTACHED_AT_ONCE + 1)
            .build()
            .unwrap();
        runtime.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
            let front = view(80, 24, api::Sizing::Fits);
            let a_moment = std::time::Duration::from_millis(50);
            let limit = std::time::Duration::from_secs(10);

            // As a tmux that hangs, while followers give up and come again.
            let mut recovers = Vec::new();
            for _ in 0..ATTACHED_AT_ONCE {
                let (answers, hangs) = std::sync::mpsc::channel::<()>();
                recovers.push(answers);
                let attaching = sessions.attach_in_turn(move |_| async move { hangs.recv() });
                let given_up = tokio::time::timeout(a_moment, attaching).await;
                assert!(given_up.is_err());
            }
            for _ in 0..3 {
                let attaching = sessions.attach(SessionId::from(SESSION), front);
                let given_up = tokio::time::timeout(a_moment, attaching).await;
                assert!(given_up.is_err(), "it waits for its turn");
            }
            let listed = tokio::time::timeout(limit, sessions.list()).await;
            drop(recovers);
            let attaching = sessions.attach(SessionId::from(SESSION), front);
            let attached = tokio::time::timeout(limit, attaching).await;

            assert!(listed.is_ok(), "there is a thread for it");
            assert!(attached.unwrap().is_ok(), "it has its turn again");
        });
    }

    #[tokio::test]
    async fn no_terminal_starts_in_a_worktree_that_is_going() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let worktree = dir.path().join("one");
        let shell = api::OpenTerminal {
            of: api::TerminalOf::Shell {
                directory: worktree.clone(),
            },
            client: None,
        };
        let going = sessions.going.begin(&worktree);

        let started = sessions.start_terminal(SessionId::from(SESSION)).await;
        let opened = sessions.open(by_id(SESSION)).await;
        let shell_started = sessions.start_shell(worktree).await;
        let shell_opened = sessions.open(shell).await;
        let while_it_went = sessions.client.pty().unwrap().spawns();
        drop(going);
        let once_it_stays = sessions.start_terminal(SessionId::from(SESSION)).await;

        assert!(matches!(
            started,
            Err(api::StartTerminalError::NotStarted { .. })
        ));
        assert!(matches!(
            opened,
            Err(api::OpenTerminalError::NotStarted { .. })
        ));
        assert!(matches!(
            shell_started,
            Err(api::StartShellError::DirectoryUnusable { .. })
        ));
        assert!(matches!(
            shell_opened,
            Err(api::OpenTerminalError::DirectoryUnusable { .. })
        ));
        assert!(while_it_went.is_empty());
        assert!(once_it_stays.is_ok(), "{once_it_stays:?}");
    }

    #[tokio::test]
    async fn a_session_whose_tmux_session_is_there_is_switched_to() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;

        let opened = sessions.open(by_id(SESSION)).await;

        assert_eq!(opened, Ok(Opened::Shown));
        assert_eq!(shown(&sessions), [at_last_used(TMUX)]);
    }

    #[tokio::test]
    async fn a_session_whose_tmux_session_is_gone_is_started_again_and_switched_to() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;

        let opened = sessions.open(by_id(SESSION)).await;

        assert_eq!(opened, Ok(Opened::Started));
        assert_eq!(
            sessions.client.pty().unwrap().spawns(),
            [PtyName::from(TMUX)]
        );
        assert_eq!(shown(&sessions), [at_last_used(TMUX)]);
    }

    #[tokio::test]
    async fn a_session_that_nobody_knows_or_whose_tmux_session_does_not_start_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_spawn_error(TMUX)).await;

        let unknown = sessions.open(by_id("e5f6a7b8")).await;
        let not_started = sessions.open(by_id(SESSION)).await;

        assert_eq!(unknown, Err(api::OpenTerminalError::UnknownSession));
        assert!(matches!(
            not_started,
            Err(api::OpenTerminalError::NotStarted { .. })
        ));
        assert!(shown(&sessions).is_empty());
    }

    #[tokio::test]
    async fn what_tmux_does_not_answer_when_a_terminal_starts_again_or_a_shell_is_not_known() {
        let dir = tempfile::tempdir().unwrap();
        let hangs = MockPtyBackend::new().with_start_not_known("tmux hangs");
        let sessions = machine(&dir, hangs).await;
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();

        let opened = sessions.open(by_id(SESSION)).await;
        let started = sessions.start_terminal(SESSION.into()).await;
        let shell = sessions.start_shell(elsewhere).await;

        let reason = || "tmux hangs".to_owned();
        let not_known = api::OpenTerminalError::NotKnown { reason: reason() };
        assert_eq!(opened, Err(not_known));
        let not_known = api::StartTerminalError::NotKnown { reason: reason() };
        assert_eq!(started, Err(not_known));
        let not_known = api::StartShellError::NotKnown { reason: reason() };
        assert_eq!(shell, Err(not_known));
    }

    #[tokio::test]
    async fn a_session_whose_worktree_is_gone_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        std::fs::remove_dir(dir.path().join("one")).unwrap();

        let opened = sessions.open(by_id(SESSION)).await;

        assert_eq!(
            opened,
            Err(api::OpenTerminalError::DirectoryGone {
                directory: dir.path().join("one")
            })
        );
    }

    fn name(name: &str) -> api::SessionName {
        api::SessionName::new(name).unwrap()
    }

    #[tokio::test]
    async fn a_session_of_before_is_listed_free_and_called_what_its_tmux_session_is() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;

        let list = sessions.list().await.unwrap();

        assert_eq!(
            list.sessions,
            [api::Session {
                id: SessionId::from(SESSION),
                place: api::Place::Free,
                name: TMUX.to_owned(),
                terminal: TMUX.to_owned(),
                state: api::TerminalState::Live,
                directory: dir.path().join("one"),
                branch: Some("feature/one".to_owned()),
                prompt: Some("one".to_owned()),
                started_at: api::Timestamp::UNIX_EPOCH,
                agent: None,
                conversation: None,
                role: komrade_sessions_api::SessionRole::Other,
            }]
        );
        assert_eq!(list.terminals, TerminalsSeen::Listed(Vec::new()));
    }

    #[tokio::test]
    async fn a_session_whose_command_is_not_typed_is_there_and_its_refusal_says_which_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let pty = sessions.client.pty().unwrap();
        let with_a_command = |called: &str| api::StartSession {
            directory: dir.path().join("one"),
            place: None,
            name: Some(name(called)),
            prompt: None,
            command: Some(api::CommandLine::new("npm run dev").unwrap()),
        };

        let started = sessions
            .start(AskedBy::Me, with_a_command("dev"))
            .await
            .unwrap();
        let typed = MockPtyCall::TypeLine {
            name: PtyName::new(&started.terminal),
            line: "npm run dev".to_owned(),
        };
        assert!(pty.calls().contains(&typed));

        pty.fail_to_type("the pane is gone");
        let refused = sessions.start(AskedBy::Me, with_a_command("again")).await;
        let Err(api::StartSessionError::CommandNotStarted { id, reason }) = refused else {
            panic!("its command was not typed: {refused:?}");
        };
        assert!(reason.contains("the pane is gone"), "{reason}");
        let list = sessions.list().await.unwrap().sessions;
        let there = list.iter().find(|session| session.id == id).unwrap();
        assert_eq!(there.state, api::TerminalState::Live);
    }

    #[tokio::test]
    async fn a_command_that_may_have_been_typed_is_not_said_to_be_not_started() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let pty = sessions.client.pty().unwrap();
        pty.typing_is_not_known("tmux did not answer");
        let deploy = api::StartSession {
            directory: dir.path().join("one"),
            place: None,
            name: Some(name("deploy")),
            prompt: None,
            command: Some(api::CommandLine::new("just deploy").unwrap()),
        };

        let refused = sessions.start(AskedBy::Me, deploy).await.unwrap_err();

        let list = sessions.list().await.unwrap().sessions;
        let there = list.iter().find(|session| session.name == "deploy");
        assert_eq!(
            refused,
            api::StartSessionError::CommandNotKnown {
                id: there.unwrap().id.clone(),
                reason: "tmux did not answer".to_owned(),
            }
        );
    }

    /// A session with an agent, which is told `message`.
    fn with_an_agent(directory: PathBuf, message: &str) -> api::StartSessionWithAgent {
        api::StartSessionWithAgent {
            directory,
            place: None,
            name: None,
            agent: api::AgentToStart {
                cli: api::AgentCli::Claude,
                model: None,
                message: Some(api::FirstMessage::new(message).unwrap()),
            },
        }
    }

    /// The lines that were typed in the terminals.
    fn typed(sessions: &Machine) -> Vec<String> {
        let calls = sessions.client.pty().unwrap().calls();
        let typed = calls.into_iter().filter_map(|call| match call {
            MockPtyCall::TypeLine { line, .. } => Some(line),
            _ => None,
        });
        typed.collect()
    }

    /// What the command in the terminal of the session `claude` gets, once it was typed there.
    async fn asked_in(
        sessions: &Machine,
        refused: Option<&str>,
    ) -> (SessionId, api::AgentStartTaken) {
        let asked = async {
            loop {
                let list = sessions.list().await.unwrap().sessions;
                let session = list.into_iter().find(|it| it.name == "claude");
                if let (Some(session), Some(line)) = (session, typed(sessions).pop()) {
                    let (_, ticket) = line.rsplit_once(' ').unwrap();
                    let taken = sessions.take_agent_start(api::TakeAgentStart {
                        session: session.id.clone(),
                        ticket: api::StartTicket::new(ticket),
                        cli: api::AgentCli::Claude,
                        refused: refused.map(str::to_owned),
                    });
                    if let Ok(taken) = taken.await {
                        return (session.id, taken);
                    }
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let limit = Duration::from_secs(10);
        let asked = tokio::time::timeout(limit, asked).await;
        asked.expect("the command is typed and gets its answer")
    }

    #[tokio::test]
    async fn an_agent_gets_its_message_from_the_daemon_and_the_terminal_never_shows_it() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let sessions = sessions.starting_agents_with("'/bin/komrade'");
        let start = with_an_agent(dir.path().join("one"), "- say \"hi\"\n$(rm x)");

        let (started, (id, taken)) = tokio::join!(
            sessions.start_with_agent(AskedBy::Me, start),
            asked_in(&sessions, None)
        );

        let started = started.unwrap();
        assert_eq!((started.id, started.name.as_str()), (id, "claude"));
        let message = taken.agent.unwrap().message.unwrap();
        assert_eq!(message.as_str(), "- say \"hi\"\n$(rm x)");
        let typed = typed(&sessions);
        let [line] = &typed[..] else {
            panic!("{typed:?}")
        };
        let ticket = line.strip_prefix("'/bin/komrade' agent claude --asked ");
        let is_plain = |it: &str| it.chars().all(|c| c.is_ascii_hexdigit());
        assert!(
            ticket.is_some_and(|it| it.len() == 32 && is_plain(it)),
            "{line}"
        );
        let calls = sessions.client.pty().unwrap().calls();
        assert!(!format!("{calls:?}").contains("rm x"));
        assert_eq!(started.prompt, None);
    }

    #[tokio::test]
    async fn a_daemon_that_stops_answers_a_new_agent_until_it_starts() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let sessions = sessions.starting_agents_with("'/bin/komrade'");
        let start = with_an_agent(dir.path().join("one"), "fix it");
        let (started, _) = tokio::join!(
            sessions.start_with_agent(AskedBy::Me, start),
            asked_in(&sessions, None)
        );
        let id = started.unwrap().id;
        let stops_within = |limit| sessions.last_lines().done(limit);

        let too_early = stops_within(Duration::from_millis(20)).await;
        assert!(too_early.is_err(), "it still asks for its token");
        let started = told(id.as_str(), 1, api::AgentEvent::Started);
        sessions.report_agent(started).await.unwrap();
        assert!(stops_within(Duration::from_secs(9)).await.is_ok());
    }

    #[tokio::test]
    async fn while_an_agent_is_about_to_start_it_is_not_known_whether_one_runs() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let files = AgentFiles::new(dir.path().join("agents"));
        let sessions = sessions
            .with_agents(files.clone())
            .starting_agents_with("komrade");
        let id = SessionId::from("a1b2c3d4");
        assert_eq!(sessions.agent_runs(id.clone()).await, AgentRuns::No);

        let agent = api::AgentToStart {
            cli: api::AgentCli::Claude,
            model: None,
            message: None,
        };
        let expected = sessions.starting.expect(id.clone(), agent);
        let runs = sessions.agent_runs(id.clone()).await;
        assert!(matches!(runs, AgentRuns::NotKnown { .. }), "{runs:?}");
        let running = files.run(&id).unwrap();
        assert_eq!(sessions.agent_runs(id.clone()).await, AgentRuns::Yes);
        drop((expected, running));
        assert_eq!(sessions.agent_runs(id).await, AgentRuns::No);
    }

    #[tokio::test]
    async fn that_a_session_did_not_start_is_said_once() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_spawn_error("notes")).await;
        let directory = dir.path().join("notes");
        std::fs::create_dir(&directory).unwrap();
        let start = api::StartSession {
            directory,
            place: None,
            name: Some("notes".parse().unwrap()),
            prompt: None,
            command: None,
        };

        let refused = sessions.start(AskedBy::Me, start).await.unwrap_err();
        let said = refused.to_string();
        assert_eq!(said.matches("did not start").count(), 1, "{said}");
    }

    #[tokio::test]
    async fn a_start_that_tmux_does_not_answer_is_not_known_and_the_session_is_on_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let hangs = MockPtyBackend::new().with_start_not_known("tmux hangs");
        let sessions = machine(&dir, hangs).await.starting_agents_with("komrade");
        let one = dir.path().join("one");

        let before = sessions.list().await.unwrap().sessions.len();
        let start = api::StartSession {
            directory: one.clone(),
            place: None,
            name: None,
            prompt: None,
            command: None,
        };
        let shell = sessions.start(AskedBy::Me, start).await;
        let agent = with_an_agent(one, "fix it");
        let agent = sessions.start_with_agent(AskedBy::Me, agent).await;

        let reason = "tmux hangs".to_owned();
        let not_known = Err(api::StartSessionError::NotKnown { reason });
        assert_eq!(shell, not_known);
        assert_eq!(agent, not_known);
        let list = sessions.list().await.unwrap().sessions;
        assert_eq!(list.len(), before + 2);
    }

    #[tokio::test]
    async fn a_session_whose_agent_does_not_start_is_there_and_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let start = || with_an_agent(dir.path().join("one"), "fix it");
        let refused = sessions.start_with_agent(AskedBy::Me, start()).await;
        assert!(matches!(
            refused,
            Err(api::StartSessionError::NotStarted { .. })
        ));
        let sessions = sessions.starting_agents_with("komrade");
        let one_word = with_an_agent(dir.path().join("one"), "update");
        let refused = sessions.start_with_agent(AskedBy::Me, one_word).await;
        let Err(api::StartSessionError::NotStarted { reason }) = refused else {
            panic!("{refused:?}")
        };
        assert!(reason.contains("in more words"), "{reason}");
        assert_eq!(sessions.list().await.unwrap().sessions.len(), 1);

        let (refused, (id, _)) = tokio::join!(
            sessions.start_with_agent(AskedBy::Me, start()),
            asked_in(&sessions, Some("no claude"))
        );

        let reason = "no claude".to_owned();
        let not_started = api::StartSessionError::AgentNotStarted {
            id: id.clone(),
            reason,
        };
        assert_eq!(refused, Err(not_started));
        let list = sessions.list().await.unwrap().sessions;
        let there = list.iter().find(|session| session.id == id).unwrap();
        assert_eq!(there.state, api::TerminalState::Live);
    }

    const KEY: TokenKey = TokenKey::from_bytes([7; TokenKey::LENGTH]);

    /// Whom the token of the session `id` proves, and that token.
    async fn proven(sessions: &Machine, id: &SessionId) -> (Token, Option<String>) {
        let token = sessions.take_token(id.clone()).await.unwrap().token;
        (token.clone(), address_proven(sessions, token, id).await)
    }

    async fn address_proven(sessions: &Machine, token: Token, whose: &SessionId) -> Option<String> {
        let Ok(Actor::Session { id, address }) = sessions.prove(token).await else {
            panic!("the token proves no session")
        };
        assert_eq!(id, *whose);
        address.map(|address| address.to_string())
    }

    #[tokio::test]
    async fn a_session_that_tmux_renamed_without_saying_so_is_still_there_under_its_old_name() {
        use komrade_pty::{Pty as _, PtyBackend as _};

        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let sessions = sessions.with_token_key(Some(KEY));
        let place = api::Place::Workspace {
            workspace: "komrade/one".parse().unwrap(),
        };
        let start = api::StartSession {
            directory: dir.path().join("one"),
            place: Some(place),
            name: Some(name("claude")),
            prompt: None,
            command: None,
        };
        let id = sessions.start(AskedBy::Me, start).await.unwrap().id;
        let pty = sessions.client.pty().unwrap();
        let running = pty.connect(&"komrade/one/claude".into()).unwrap();

        running
            .rename(&"komrade/one/login".into(), id.as_str())
            .unwrap();

        let list = sessions.list().await.unwrap().sessions;
        let there = list.iter().find(|session| session.id == id).unwrap();
        assert_eq!(there.state, api::TerminalState::Live);
        assert_eq!(there.terminal, "komrade/one/login");
        let opened = sessions.open(by_id(id.as_str())).await;
        assert_eq!(opened, Ok(Opened::Shown), "no second terminal starts");
        let (_, address) = proven(&sessions, &id).await;
        assert_eq!(address.as_deref(), Some("claude@komrade/one"));

        let again = api::RenameSession {
            id: id.clone(),
            name: name("login"),
        };
        sessions.rename(again).await.unwrap();
        let (_, address) = proven(&sessions, &id).await;
        assert_eq!(address.as_deref(), Some("login@komrade/one"));
        let ended = sessions.end(AskedBy::Me, ending(id, None)).await;
        assert!(ended.is_ok(), "{ended:?}");
        assert!(
            !pty.alive()
                .unwrap()
                .iter()
                .any(|it| it.name == "komrade/one/login".into())
        );
    }

    #[tokio::test]
    async fn a_rename_that_tmux_did_not_answer_is_not_known_and_can_be_asked_again() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let start = api::StartSession {
            directory: dir.path().join("one"),
            place: None,
            name: Some(name("claude")),
            prompt: None,
            command: None,
        };
        let id = sessions.start(AskedBy::Me, start).await.unwrap().id;
        let login = || api::RenameSession {
            id: id.clone(),
            name: name("login"),
        };
        let pty = sessions.client.pty().unwrap();
        pty.next_rename_is_not_known("tmux hangs");

        let limit = std::time::Duration::from_secs(10);
        let renames = async {
            (
                sessions.rename(login()).await,
                sessions.rename(login()).await,
            )
        };
        let renames = tokio::time::timeout(limit, renames).await;
        let (first, again) = renames.expect("a rename is answered in time");

        let reason = "tmux hangs".to_owned();
        assert_eq!(first, Err(api::RenameSessionError::NotKnown { reason }));
        assert_eq!(again.unwrap().name, "login");
    }

    #[tokio::test]
    async fn a_token_holds_through_a_rename_and_a_restart_until_its_session_ends() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let sessions = sessions.with_token_key(Some(KEY));
        let started = sessions
            .start(
                AskedBy::Me,
                api::StartSession {
                    directory: dir.path().join("one"),
                    place: Some(api::Place::Workspace {
                        workspace: "komrade/0.19/one".parse().unwrap(),
                    }),
                    name: Some(name("claude")),
                    prompt: None,
                    command: None,
                },
            )
            .await
            .unwrap();

        let (token, address) = proven(&sessions, &started.id).await;
        assert_eq!(address.as_deref(), Some("claude@komrade/0.19/one"));

        let rename = api::RenameSession {
            id: started.id.clone(),
            name: name("login"),
        };
        sessions.rename(rename).await.unwrap();
        let (again, address) = proven(&sessions, &started.id).await;
        assert_eq!(again, token);
        assert_eq!(address.as_deref(), Some("login@komrade/0.19/one"));

        let restarted = Client::new(Sessions {
            config: Config::default(),
            registry: SessionFiles::open(dir.path().join("sessions")).unwrap(),
            pty: MockPtyBackend::new(),
            seat: MemorySeat::outside(),
            git: None,
            told: None,
        });
        let restarted: Machine = MachineSessions::new(
            Arc::new(restarted),
            in_no_repository(),
            MemoryCheckouts::default(),
        );
        let restarted = restarted.with_token_key(Some(KEY));
        let address = address_proven(&restarted, token.clone(), &started.id).await;
        assert_eq!(address.as_deref(), Some("login@komrade/0.19/one"));

        sessions
            .end(AskedBy::Me, ending(started.id.clone(), None))
            .await
            .unwrap();
        let ended = sessions.prove(token).await.unwrap_err();
        let reason = "this session ended".to_owned();
        assert_eq!(ended, NotProven::DoesNotHold { reason });
        assert_eq!(
            sessions.take_token(started.id).await,
            Err(api::TakeSessionTokenError::UnknownSession)
        );
    }

    #[tokio::test]
    async fn a_session_in_no_workspace_proves_who_it_is_and_has_no_address() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let sessions = sessions.with_token_key(Some(KEY));

        let (_, address) = proven(&sessions, &SessionId::from(SESSION)).await;

        assert_eq!(address, None);
    }

    #[tokio::test]
    async fn a_token_that_this_daemon_did_not_give_is_nobodys() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let sessions = sessions.with_token_key(Some(KEY));
        let id = SessionId::from(SESSION);
        let given = proven(&sessions, &id).await.0;
        let with_another_key = TokenKey::from_bytes([8; TokenKey::LENGTH]).token_of(&id);
        let changed = given.reveal().replacen(SESSION, "b1b2c3d4", 1);

        for text in [with_another_key, changed, SESSION.to_owned()] {
            let refused = sessions.prove(Token::new(text.clone()).unwrap()).await;
            let Err(NotProven::DoesNotHold { reason }) = refused else {
                panic!("it holds for nobody, and not {refused:?}")
            };
            assert!(!reason.contains(&text), "the reason repeats the token");
        }
    }

    #[tokio::test]
    async fn a_token_that_cannot_be_checked_is_not_refused_as_one_that_holds_for_nobody() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let sessions = sessions.with_token_key(Some(KEY));
        let id = SessionId::from(SESSION);
        let given = proven(&sessions, &id).await.0;

        // It runs, and its record was damaged before this daemon read it.
        let damaged = SessionId::from("b1b2c3d4");
        let record = dir.path().join("sessions").join(format!("{damaged}.toml"));
        std::fs::write(&record, "id = ").unwrap();
        let of_it = Token::new(KEY.token_of(&damaged)).unwrap();
        let not_read = sessions.prove(of_it.clone()).await;
        assert!(
            matches!(not_read, Err(NotProven::NotKnown { .. })),
            "{not_read:?}"
        );
        assert!(matches!(
            sessions.take_token(damaged).await,
            Err(api::TakeSessionTokenError::NotGiven { .. })
        ));
        std::fs::remove_file(record).unwrap();
        let gone = sessions.prove(of_it).await;
        assert!(
            matches!(gone, Err(NotProven::DoesNotHold { .. })),
            "{gone:?}"
        );

        let keyless = sessions.with_token_key(None);
        let no_key = keyless.prove(given).await;
        assert!(
            matches!(no_key, Err(NotProven::NotKnown { .. })),
            "{no_key:?}"
        );
        assert!(matches!(
            keyless.take_token(id).await,
            Err(api::TakeSessionTokenError::NotGiven { .. })
        ));
    }

    #[tokio::test]
    async fn a_session_is_started_renamed_and_ended_and_its_directory_stays() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let workspace = api::Place::Workspace {
            workspace: api::WorkspaceAddress {
                project: "komrade".parse().unwrap(),
                folders: Vec::new(),
                name: "one".parse().unwrap(),
            },
        };

        let started = sessions
            .start(
                AskedBy::Me,
                api::StartSession {
                    directory: dir.path().join("one"),
                    place: Some(workspace.clone()),
                    name: None,
                    prompt: Some("fix the login".to_owned()),
                    command: None,
                },
            )
            .await
            .unwrap();
        let renamed = sessions
            .rename(api::RenameSession {
                id: started.id.clone(),
                name: name("claude"),
            })
            .await
            .unwrap();
        let ended = sessions
            .end(AskedBy::Me, ending(started.id.clone(), None))
            .await
            .unwrap();

        assert_eq!(started.place, workspace);
        assert_eq!(started.prompt.as_deref(), Some("fix the login"));
        assert_eq!(started.branch, None);
        assert_eq!(started.terminal, "komrade/one/terminal");
        assert_eq!(started.state, api::TerminalState::Live);
        assert_eq!(renamed.terminal, "komrade/one/claude");
        assert_eq!(ended, renamed);
        assert_eq!(sessions.list().await.unwrap().sessions.len(), 1);
        assert!(dir.path().join("one").is_dir());
    }

    const CLIENT: &str = "/dev/ttys004";

    fn in_session(terminal: &str) -> api::Caller {
        api::Caller {
            terminal: tmux(terminal),
            lobby: api::Lobby {
                command: "komrade session pick".to_owned(),
                directory: "/home/me".into(),
            },
        }
    }

    fn open_in(of: api::TerminalOf, client: &str) -> api::OpenTerminal {
        api::OpenTerminal {
            of,
            client: Some(api::ClientName::new(client).unwrap()),
        }
    }

    fn by_name(name: &str) -> api::TerminalOf {
        api::TerminalOf::Terminal { name: tmux(name) }
    }

    fn tmux(name: &str) -> api::TerminalName {
        api::TerminalName::new(name).unwrap()
    }

    #[tokio::test]
    async fn the_terminal_of_a_session_is_started_again_once_and_no_client_is_switched() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let id = || SessionId::from(SESSION);

        let started = sessions.start_terminal(id()).await.unwrap();
        let again = sessions.start_terminal(id()).await.unwrap();
        let unknown = sessions.start_terminal(SessionId::from("e5f6a7b8")).await;

        assert_eq!(started.outcome, api::TerminalOutcome::Started);
        assert_eq!(started.session.terminal, TMUX);
        assert_eq!(started.session.state, api::TerminalState::Live);
        assert_eq!(again.outcome, api::TerminalOutcome::Ran);
        assert_eq!(unknown, Err(api::StartTerminalError::UnknownSession));
        let pty = sessions.client.pty().unwrap();
        assert_eq!(pty.spawns(), [PtyName::from(TMUX)]);
        assert!(shown(&sessions).is_empty());
    }

    #[tokio::test]
    async fn a_session_and_a_tmux_session_of_my_own_are_shown_in_the_client_that_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let pty = MockPtyBackend::new().with_alive("notes");
        let seat = MemorySeat::outside().with_seat(CLIENT);
        let sessions = machine_with(&dir, pty, seat).await;
        let of_session = || api::TerminalOf::Session {
            id: SessionId::from(SESSION),
        };

        let started = sessions.open(open_in(of_session(), CLIENT)).await;
        let of_my_own = sessions.open(open_in(by_name("notes"), CLIENT)).await;
        let no_client = sessions
            .open(open_in(by_name("notes"), "/dev/ttys009"))
            .await;
        let no_client_for_a_session = sessions.open(open_in(of_session(), "/dev/ttys009")).await;
        let not_there = sessions.open(open_in(by_name("gone"), CLIENT)).await;

        assert_eq!(started, Ok(Opened::Started));
        assert_eq!(of_my_own, Ok(Opened::Shown));
        assert!(matches!(
            no_client,
            Err(api::OpenTerminalError::NotShown { .. })
        ));
        assert!(matches!(
            no_client_for_a_session,
            Err(api::OpenTerminalError::NotShown { .. })
        ));
        assert_eq!(not_there, Err(api::OpenTerminalError::UnknownTerminal));
        assert_eq!(shown(&sessions)[..2], [TMUX, "notes"].map(at_client));
    }

    #[tokio::test]
    async fn a_shell_ends_once_its_own_directory_is_gone() {
        use komrade_machine::PtyBackend;

        let dir = tempfile::tempdir().unwrap();
        let one = dir.path().canonicalize().unwrap().join("one");
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let started = sessions.start_shell(one.clone()).await.unwrap();
        let pty = sessions.client.pty().unwrap();
        std::fs::remove_dir_all(&one).unwrap();

        sessions.end_shells(dir.path().join("other")).await.unwrap();
        let after_another = pty.alive().unwrap();
        sessions.end_shells(dir.path().join("one")).await.unwrap();

        let shell = PtyName::from(started.terminal.as_str());
        assert!(after_another.iter().any(|it| it.name == shell));
        assert!(pty.alive().unwrap().iter().all(|it| it.name != shell));
    }

    #[tokio::test]
    async fn the_shell_of_a_worktree_that_was_made_again_meanwhile_runs_on() {
        use komrade_machine::PtyBackend;

        let dir = tempfile::tempdir().unwrap();
        let one = dir.path().canonicalize().unwrap().join("one");
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        std::fs::remove_dir_all(&one).unwrap();
        std::fs::create_dir(&one).unwrap();
        let started = sessions.start_shell(one.clone()).await.unwrap();

        sessions.end_shells(one).await.unwrap();

        let shell = PtyName::from(started.terminal.as_str());
        let alive = sessions.client.pty().unwrap().alive().unwrap();
        assert!(alive.iter().any(|it| it.name == shell));
    }

    #[tokio::test]
    async fn a_shell_in_a_directory_is_started_once_shown_where_i_say_and_is_no_session() {
        let dir = tempfile::tempdir().unwrap();
        let seat = MemorySeat::outside().with_seat(CLIENT);
        let sessions = machine_with(&dir, MockPtyBackend::new(), seat).await;
        let directory = dir.path().canonicalize().unwrap().join("one");
        let shell = |client: Option<&str>| api::OpenTerminal {
            of: api::TerminalOf::Shell {
                directory: directory.clone(),
            },
            client: client.map(|client| api::ClientName::new(client).unwrap()),
        };

        let started = sessions.start_shell(directory.clone()).await.unwrap();
        let again = sessions.start_shell(directory.clone()).await.unwrap();
        let in_client = sessions.open(shell(Some(CLIENT))).await;
        let last_used = sessions.open(shell(None)).await;
        let no_directory = sessions.start_shell(dir.path().join("gone")).await;

        assert_eq!(started.outcome, api::TerminalOutcome::Started);
        assert_eq!(started.terminal, "one");
        assert_eq!(again.outcome, api::TerminalOutcome::Ran);
        assert_eq!(again.terminal, started.terminal);
        assert_eq!(
            [in_client, last_used],
            [Ok(Opened::Shown), Ok(Opened::Shown)]
        );
        assert!(matches!(
            no_directory,
            Err(api::StartShellError::DirectoryUnusable { .. })
        ));
        let pty = sessions.client.pty().unwrap();
        assert_eq!(pty.spawns(), [PtyName::from("one")]);
        assert_eq!(shown(&sessions), [at_client("one"), at_last_used("one")]);
        let seen = sessions.list().await.unwrap();
        assert_eq!(seen.sessions.len(), 1);
        assert!(matches!(
            seen.terminals,
            TerminalsSeen::Listed(terminals) if terminals.len() == 1 && terminals[0].name == "one"
        ));
    }

    #[tokio::test]
    async fn with_no_client_named_the_one_i_used_last_shows_it() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive("notes")).await;

        let opened = sessions
            .open(api::OpenTerminal {
                of: by_name("notes"),
                client: None,
            })
            .await;

        assert_eq!(opened, Ok(Opened::Shown));
        assert_eq!(shown(&sessions), [at_last_used("notes")]);
    }

    #[tokio::test]
    async fn the_clients_of_a_session_go_to_the_lobby_when_it_is_ended_from_inside_and_not_otherwise()
     {
        let to_the_lobby = (TerminalName::new(TMUX), Lobby::name());
        for (inside, sent) in [(TMUX, vec![to_the_lobby]), ("elsewhere", vec![])] {
            let dir = tempfile::tempdir().unwrap();
            let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;

            let ended = sessions
                .end(
                    AskedBy::Me,
                    ending(SessionId::from(SESSION), Some(in_session(inside))),
                )
                .await
                .unwrap();

            assert_eq!(ended.terminal, TMUX);
            assert_eq!(moved(&sessions), sent);
            assert!(sessions.list().await.unwrap().sessions.is_empty());
            assert!(dir.path().join("one").is_dir());
        }
    }

    #[tokio::test]
    async fn removing_the_workspace_i_am_in_sends_me_to_the_lobby() {
        let dir = tempfile::tempdir().unwrap();
        let worktree = dir.path().join("one");
        let pty = MockPtyBackend::new().with_alive_at(&worktree, TMUX);
        let sessions = machine(&dir, pty).await;
        let workspace: WorkspaceAddress = "widgets/one".parse().unwrap();
        let place = api::Place::Workspace {
            workspace: workspace.clone(),
        };

        let places = [(worktree, place)].into();
        let caller = Some(in_session(TMUX));
        let ended = sessions
            .end_all_of(
                AskedBy::Me,
                workspace,
                places,
                vec![],
                WhileWorking::Each,
                caller,
            )
            .await;

        assert_eq!(ended, Ok(()));
        assert_eq!(moved(&sessions), [(TerminalName::new(TMUX), Lobby::name())]);
        assert!(sessions.list().await.unwrap().sessions.is_empty());
    }

    #[tokio::test]
    async fn a_session_that_was_seen_and_whose_directory_is_gone_is_pruned_and_no_other() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;

        let seen = || vec![SessionId::from(SESSION), SessionId::from("e5f6a7b8")];

        let none = sessions.prune(AskedBy::Me, seen()).await.unwrap();
        std::fs::remove_dir(dir.path().join("one")).unwrap();
        let not_seen = sessions.prune(AskedBy::Me, Vec::new()).await.unwrap();
        let pruned = sessions.prune(AskedBy::Me, seen()).await.unwrap();

        assert!(none.sessions.is_empty());
        assert!(not_seen.sessions.is_empty());
        assert_eq!(pruned.sessions.len(), 1);
        assert_eq!(pruned.sessions[0].id, SessionId::from(SESSION));
        assert_eq!(pruned.sessions[0].state, api::TerminalState::Gone);
        let seen = sessions.list().await.unwrap();
        assert!(seen.sessions.is_empty());
        assert_eq!(seen.terminals, TerminalsSeen::Listed(Vec::new()));
    }

    #[tokio::test]
    async fn a_session_whose_disk_may_be_missing_is_neither_pruned_nor_started() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new()).await;
        let mounted = dir.path().join("disk/two");
        std::fs::create_dir_all(&mounted).unwrap();
        let started = sessions
            .start(
                AskedBy::Me,
                api::StartSession {
                    directory: mounted.clone(),
                    place: None,
                    name: None,
                    prompt: None,
                    command: None,
                },
            )
            .await
            .unwrap();
        let pty = sessions.client.pty().unwrap();
        pty.mark_dead(&PtyName::from(started.terminal.as_str()));
        std::fs::remove_dir(&mounted).unwrap();

        let pruned = sessions
            .prune(AskedBy::Me, vec![started.id.clone()])
            .await
            .unwrap();
        let opened = sessions.open(by_id(started.id.as_str())).await;
        let seen = sessions.list().await.unwrap().sessions;

        assert!(pruned.sessions.is_empty());
        assert!(matches!(
            opened,
            Err(api::OpenTerminalError::DirectoryUnreachable { .. })
        ));
        let state = seen.iter().find(|session| session.id == started.id);
        assert_eq!(state.unwrap().state, api::TerminalState::Unreachable);
    }

    #[tokio::test]
    async fn the_rows_are_told_when_a_session_changed_and_not_when_one_is_only_read() {
        let dir = tempfile::tempdir().unwrap();
        let (rows, _tree, mut told) = WorkspaceRows::told();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX))
            .await
            .next_to(Arc::new(Mounted::with_rows(rows)));

        sessions.list().await.unwrap();
        assert!(!told.has_changed().unwrap());
        let ended = sessions
            .end(AskedBy::Me, ending(SessionId::from(SESSION), None))
            .await;
        ended.unwrap();

        // It is told once the work is done, which may be a moment after the answer.
        let soon = std::time::Duration::from_secs(20);
        let told = tokio::time::timeout(soon, told.changed()).await;
        told.expect("they are told in time").unwrap();
    }

    #[tokio::test]
    async fn a_session_whose_tmux_session_does_not_end_stays_and_the_answer_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        let pty = sessions.client.pty().unwrap();
        pty.fail_to_kill(&PtyName::from(TMUX));
        let id = || SessionId::from(SESSION);

        let ended = sessions.end(AskedBy::Me, ending(id(), None)).await;
        let after_ending = sessions.list().await.unwrap();
        std::fs::remove_dir(dir.path().join("one")).unwrap();
        let pruned = sessions.prune(AskedBy::Me, vec![id()]).await;
        let after_pruning = sessions.list().await.unwrap();

        assert!(matches!(
            ended,
            Err(api::EndSessionError::TerminalLeft { terminal, .. }) if terminal == TMUX
        ));
        assert!(matches!(
            pruned,
            Err(api::PruneSessionsError::NotPruned { pruned, reason })
                if pruned.is_empty() && reason.contains(TMUX)
        ));
        for seen in [after_ending, after_pruning] {
            assert_eq!(seen.sessions.len(), 1);
            assert_eq!(seen.terminals, TerminalsSeen::Listed(Vec::new()));
        }
    }

    #[tokio::test]
    async fn nothing_is_pruned_while_tmux_cannot_say_what_runs() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
        std::fs::remove_dir(dir.path().join("one")).unwrap();
        sessions.client.pty().unwrap().fail_to_list("tmux crashed");

        let pruned = sessions
            .prune(AskedBy::Me, vec![SessionId::from(SESSION)])
            .await;

        assert!(matches!(
            pruned,
            Err(api::PruneSessionsError::NotPruned { pruned, reason })
                if pruned.is_empty() && reason.contains("tmux crashed")
        ));
        let seen = sessions.list().await.unwrap();
        assert_eq!(seen.sessions.len(), 1);
        assert_eq!(seen.terminals, TerminalsSeen::NotListed);
    }

    #[test]
    fn nothing_else_changes_a_session_while_one_starts_is_renamed_or_ends_for_nobody_any_more() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        runtime.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let sessions = machine(&dir, MockPtyBackend::new().with_alive(TMUX)).await;
            let soon = std::time::Duration::from_millis(50);
            for change in ["start", "rename", "end"] {
                // As a tmux that hangs: the one thread that may wait is taken.
                let (recovers, hangs) = std::sync::mpsc::channel::<()>();
                let hanging = tokio::task::spawn_blocking(move || hangs.recv());

                let is_over = if change == "start" {
                    let start = sessions.start(
                        AskedBy::Me,
                        api::StartSession {
                            directory: dir.path().join("one"),
                            place: None,
                            name: Some(name("notes")),
                            prompt: None,
                            command: None,
                        },
                    );
                    tokio::time::timeout(soon, start).await.is_ok()
                } else if change == "end" {
                    let end = sessions.end(AskedBy::Me, ending(SessionId::from(SESSION), None));
                    tokio::time::timeout(soon, end).await.is_ok()
                } else {
                    let rename = sessions.rename(api::RenameSession {
                        id: SessionId::from(SESSION),
                        name: name("two"),
                    });
                    tokio::time::timeout(soon, rename).await.is_ok()
                };
                let is_held = sessions.changing.try_lock().is_err();
                recovers.send(()).unwrap();
                hanging.await.unwrap().unwrap();
                // It waits for that thread too, so what was asked before is done.
                let seen = sessions.list().await.unwrap();

                assert!(!is_over, "{change}");
                assert!(is_held, "{change}");
                assert!(sessions.changing.try_lock().is_ok(), "{change}");
                let named = |name: &str| seen.sessions.iter().any(|it| it.name == name);
                assert!(named("notes"), "{change}");
                assert_eq!(named("two"), change == "rename", "{change}");
                let is_there = seen.sessions.iter().any(|it| it.id.as_str() == SESSION);
                assert_eq!(is_there, change != "end", "{change}");
            }
        });
    }

    #[tokio::test]
    async fn a_tmux_session_of_my_own_is_listed_wherever_it_runs_and_its_screen_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let pty = MockPtyBackend::new()
            .with_alive_at("/home/me/notes", "notes")
            .with_screen("notes", "$ ls\n");
        let sessions = machine(&dir, pty).await;

        let seen = sessions.list().await.unwrap();
        let screen = sessions.read_terminal(tmux("notes")).await;
        let not_there = sessions.read_terminal(tmux("gone")).await;

        assert_eq!(
            seen.terminals,
            TerminalsSeen::Listed(vec![api::Terminal {
                name: "notes".to_owned(),
                place: api::Place::Free,
                directory: "/home/me/notes".into(),
                started_by: api::StartedBy::NotKnown,
                is_shell: true,
                attached: false,
                windows: Vec::new(),
            }])
        );
        assert_eq!(
            screen,
            Ok(api::Screen {
                text: "$ ls\n".to_owned()
            })
        );
        assert_eq!(not_there, Err(api::ReadTerminalError::UnknownTerminal));
    }

    #[tokio::test]
    async fn what_cannot_be_done_is_refused_by_its_case() {
        let dir = tempfile::tempdir().unwrap();
        let sessions = machine(&dir, MockPtyBackend::new().with_alive("busy")).await;
        let unknown = || SessionId::from("e5f6a7b8");

        let not_started = sessions
            .start(
                AskedBy::Me,
                api::StartSession {
                    directory: dir.path().join("gone"),
                    place: None,
                    name: None,
                    prompt: None,
                    command: None,
                },
            )
            .await;
        let taken = sessions
            .rename(api::RenameSession {
                id: SessionId::from(SESSION),
                name: name("busy"),
            })
            .await;
        let not_renamed = sessions
            .rename(api::RenameSession {
                id: unknown(),
                name: name("two"),
            })
            .await;

        assert!(matches!(
            not_started,
            Err(api::StartSessionError::DirectoryUnusable { .. })
        ));
        assert_eq!(
            taken,
            Err(api::RenameSessionError::NameTaken { name: name("busy") })
        );
        assert_eq!(not_renamed, Err(api::RenameSessionError::UnknownSession));
        assert_eq!(
            sessions.end(AskedBy::Me, ending(unknown(), None)).await,
            Err(api::EndSessionError::UnknownSession)
        );
    }
}
