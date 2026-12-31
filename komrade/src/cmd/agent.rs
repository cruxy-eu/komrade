//! `komrade agent claude`: an agent in the session I am in, with komrade's hooks.
//!
//! This process becomes the agent, so my shell, my keys, the size of the terminal and every signal reach the agent as
//! if komrade were not there, and so does its exit code my shell. What stays of komrade is [`agent_watch`], a process
//! next to it that the agent does not need: it holds the lock that says that the agent runs, and says when it exited.
//! It is no child of the agent and in no terminal, so neither has to wait for it.

mod dialog;
mod hook;
mod mail;
mod report;
mod waiting;
mod wake;

use std::convert::Infallible;
use std::ffi::{OsStr, OsString};
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use backon::{ConstantBuilder, Retryable};
use clap::{Args, ValueEnum};
use komrade_agent_status::{AgentReport, AgentRun};
use komrade_agents::environment::{ADDRESS, RUN, SESSION, TOKEN};
use komrade_agents::{AgentCli, AgentEvent, ConversationId};
use komrade_control_client::SendError;
use komrade_dirs::KomradeDirs;
use komrade_machine::agent_files::{AgentFiles, AgentFilesError, AgentRuns, now};
use komrade_machine::prelude::*;
use komrade_session::Seat;
use komrade_sessions_client::{
    AgentToStart, FirstMessage, ModelName, Place, Session, SessionId, SessionList, SessionName,
    SessionToken, StartSession, StartSessionError, StartSessionWithAgent, StartTicket,
    TakeAgentStart, TerminalState,
};
use rustix::io::Errno;
use rustix::process::{Pid, getppid, setsid, test_kill_process};

use crate::caller::Caller;
use crate::cmd::agent::report::{Reports, cli_as_told};
use crate::error::CmdError;
use crate::local_daemon::asking::Asks;
use crate::local_daemon::{ControlPlane, SocketArgs, daemon_socket};

pub use hook::{hook, hook_that_waits, hook_that_wakes};

/// An agent CLI, as a command names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum AgentCliArg {
    Claude,
}

impl From<AgentCliArg> for AgentCli {
    fn from(cli: AgentCliArg) -> Self {
        match cli {
            AgentCliArg::Claude => Self::Claude,
        }
    }
}

/// The agent that a session starts with.
#[derive(Debug, Clone, Default, Args)]
pub struct AgentArgs {
    /// Start this agent in the terminal, which stays when the agent exits
    #[arg(long, value_enum)]
    pub agent: Option<AgentCliArg>,

    /// The model of the agent, as its CLI names it [default: the one that the agent CLI takes]
    #[arg(long, requires = "agent")]
    pub model: Option<ModelName>,
}

impl AgentArgs {
    /// The agent that is asked for, which is told `message` first. One that it would not take for a prompt is refused,
    /// before anything is made for it.
    pub fn told(self, message: Option<FirstMessage>) -> Result<Option<AgentToStart>, CmdError> {
        let Some(agent) = self.agent else {
            return Ok(None);
        };
        let cli = agent.into();
        if let Some(message) = &message {
            refuse_a_command(cli, message.as_str())?;
        }
        Ok(Some(AgentToStart {
            cli: cli_as_told(cli),
            model: self.model,
            message,
        }))
    }
}

/// How often the watcher looks whether the agent is still there.
const LOOKED_FOR_EVERY: Duration = Duration::from_millis(200);

/// This komrade, in the environment of an agent: what its hooks run.
const PROGRAM: &str = "KOMRADE_BIN";

/// Arguments for `komrade agent claude`.
#[derive(Args)]
pub struct AgentClaudeArgs {
    /// What the agent is to do: its first prompt, of more than one word
    #[arg(allow_hyphen_values = true)]
    pub brief: Option<String>,

    /// The model, as Claude Code names it
    #[arg(long)]
    pub model: Option<String>,

    /// Go on with the last conversation of this session
    #[arg(long)]
    pub resume: bool,

    /// More arguments for `claude`, as they are
    #[arg(last = true)]
    pub arguments: Vec<OsString>,

    /// Start with what the daemon was asked to start this session with. It types this into a new session, with a ticket
    /// that is good for that start alone
    #[arg(long, value_name = "TICKET", hide = true, conflicts_with_all = ["brief", "model", "resume", "arguments"])]
    pub asked: Option<String>,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for the process that watches an agent.
#[derive(Args)]
pub struct AgentWatchArgs {
    /// The session that the agent runs in
    #[arg(long)]
    pub session: String,

    /// The start of the agent
    #[arg(long)]
    pub run: String,

    /// The process ID of the agent
    #[arg(long)]
    pub process: u32,

    /// The agent CLI
    #[arg(value_enum)]
    pub cli: AgentCliArg,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Becomes Claude Code, so it returns only why it did not.
pub async fn agent_claude(args: AgentClaudeArgs, seat: &impl Seat) -> Result<(), CmdError> {
    let cli = AgentCli::Claude;
    if let Some(brief) = &args.brief {
        check_brief(cli, brief)?;
    }
    let socket = daemon_socket(args.daemon.socket.clone())?;
    let daemon = ControlPlane::at(args.daemon.clone())?;
    let (session, others) = session_here(&daemon, seat).await?;
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let reports = Reports::to(&dirs, socket.clone(), Asks::Me);
    // Whoever asked for it hears what is in the way, so all that can be is looked at first.
    let prepared = prepare(cli, &dirs, &reports.files, &session.id).await;
    let was_asked = args.asked.is_some();
    let conversation = if args.resume {
        Some(last_conversation(cli, &session)?)
    } else {
        None
    };
    let arguments = if let Some(ticket) = &args.asked {
        let in_the_way = prepared.as_ref().err().map(ToString::to_string);
        match asked_for(&daemon, &session.id, ticket, cli, in_the_way).await? {
            Some(asked) => asked_arguments(cli, &dirs.agent_plugin(cli.name()), &asked),
            None => Vec::new(),
        }
    } else {
        arguments(
            cli,
            &dirs.agent_plugin(cli.name()),
            conversation.as_ref(),
            args,
        )
    };
    let prepared = prepared?;
    if let Some(conversation) = conversation {
        // When it is gone, the agent CLI says that itself and exits, so what to do then is said before.
        println!(
            "Going on with the conversation {conversation}. `komrade agent {}` starts a new one.",
            cli.name()
        );
        if let Some(other) = open_in(&others, &session) {
            println!(
                "The agent in `{other}` may have it open too. Both then write into it, and what one of them said can be \
                 missing later."
            );
        }
    }
    let proof = proof_of(&daemon, &session.id).await;
    let started = become_agent(
        cli,
        &session.id,
        proof,
        socket,
        &reports,
        prepared,
        arguments,
    );
    let started = started.await;
    let Err(error) = started;
    // Whoever asked was told by then that it starts, so only this terminal says it.
    if was_asked {
        bail!(CmdError::failed(format!(
            "{error}. What it was to be told was not delivered, and is gone. {}",
            cli.by_hand()
        )));
    }
    Err(error)
}

/// The conversation that `cli` goes on with in `session`.
fn last_conversation(cli: AgentCli, session: &Session) -> Result<ConversationId, CmdError> {
    let last = session.conversation.as_ref();
    last.filter(|last| last.cli == cli_as_told(cli))
        .and_then(|last| ConversationId::new(&last.id).ok())
        .ok_or_raise(|| {
            CmdError::failed(format!(
                "No conversation of `{cli}` is known in this session. `komrade agent {cli}` starts one.",
                cli = cli.name()
            ))
        })
}

/// The terminal of one of `others` whose agent runs in the last conversation of `session`.
fn open_in<'a>(others: &'a [Session], session: &Session) -> Option<&'a str> {
    let is_open = |other: &&Session| {
        other.state == TerminalState::Live
            && other.agent.is_some()
            && other.conversation == session.conversation
    };
    others
        .iter()
        .find(is_open)
        .map(|other| other.terminal.as_str())
}

/// Starts what watches the agent, and becomes the agent, so it returns only why it did not.
async fn become_agent(
    cli: AgentCli,
    session: &SessionId,
    proof: Option<SessionToken>,
    socket: PathBuf,
    reports: &Reports,
    prepared: Prepared,
    arguments: Vec<OsString>,
) -> Result<Infallible, CmdError> {
    let Prepared { runs, komrade } = prepared;
    let moment = now();
    let run = AgentRun::new(format!(
        "{:x}-{:x}",
        std::process::id(),
        moment.at.timestamp_micros()
    ));
    let started = AgentReport {
        cli,
        run: run.clone(),
        process: None,
        moment,
        conversation: None,
        wants: None,
        event: AgentEvent::Started,
    };
    let asks = match &proof {
        Some(proof) => Asks::WithToken(proof.token.clone()),
        None => Asks::Me,
    };
    let reports = Reports {
        asks,
        ..reports.clone()
    };
    // What still writes it ends as this becomes the agent, whose first hook then says that it started.
    let _ = reports.send_start_or_end(session.clone(), started).await;
    let mut watch = Command::new(&komrade);
    prove_with(&mut watch, proof.as_ref());
    let watch = watch
        .args(["agent-watch", cli.name(), "--session", session.as_str()])
        .args([
            "--run",
            run.as_str(),
            "--process",
            &std::process::id().to_string(),
        ])
        .arg("--socket")
        .arg(&socket)
        .env(SESSION, session.as_str())
        .stdin(runs.into_input())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // A key that interrupts or suspends the agent is not for it.
        .process_group(0)
        .status();
    if !watch.or_raise(not_watched)?.success() {
        return Err(not_watched().into());
    }
    let mut agent = Command::new(cli.program());
    prove_with(&mut agent, proof.as_ref());
    let error = agent
        .args(arguments)
        .env(SESSION, session.as_str())
        .env(RUN, run.as_str())
        .env(PROGRAM, komrade)
        .env("KOMRADE_SOCKET", socket)
        // It has a terminal, also when a session in the background was what started its shell.
        .env_remove(cli.background_variable())
        .exec();
    let program = cli.program();
    bail!(CmdError::failed(format!(
        "`{program}` did not run: {error}"
    )))
}

/// What `session` proves with that its commands come from it. An agent also starts without: its commands then ask for it
/// themselves.
async fn proof_of(daemon: &ControlPlane, session: &SessionId) -> Option<SessionToken> {
    let taken = daemon.sessions().take_session_token(session.clone()).await;
    let reason = match taken {
        Ok(Ok(proof)) => return Some(proof),
        Ok(Err(refused)) => refused.to_string(),
        Err(error) => daemon.unread_answer(&error).to_string(),
    };
    eprintln!("The agent starts without what proves who it is: {reason}");
    None
}

/// Has `agent` start with `proof`. What this shell may have of another session, as in one that an agent started, is
/// never handed on.
fn prove_with(agent: &mut Command, proof: Option<&SessionToken>) {
    agent.env_remove(TOKEN).env_remove(ADDRESS);
    if let Some(SessionToken { token, address }) = proof {
        agent.env(TOKEN, token.reveal());
        if let Some(address) = address {
            agent.env(ADDRESS, address.to_string());
        }
    }
}

/// What an agent needs before it is started.
struct Prepared {
    /// Says that it runs.
    runs: AgentRuns,
    /// This program.
    komrade: PathBuf,
}

async fn prepare(
    cli: AgentCli,
    dirs: &KomradeDirs,
    files: &AgentFiles,
    session: &SessionId,
) -> Result<Prepared, CmdError> {
    let program = cli.program();
    if !is_on(std::env::var_os("PATH").as_deref(), program) {
        bail!(CmdError::failed(format!(
            "`{program}` is not on the PATH of this shell. Install it, or add its directory to your PATH."
        )));
    }
    let runs = say_it_runs(files, session).await?;
    let plugin = dirs.agent_plugin(cli.name());
    write_plugin(cli, &plugin).or_raise(|| {
        let plugin = plugin.display();
        CmdError::failed(format!("The plugin was not written to `{plugin}`"))
    })?;
    let komrade = std::env::current_exe()
        .or_raise(|| CmdError::failed("This program does not know where it is"))?;
    Ok(Prepared { runs, komrade })
}

/// Whether one of the directories of `path` has a `program` that can be run.
fn is_on(path: Option<&OsStr>, program: &str) -> bool {
    let is_program = |file: PathBuf| {
        file.metadata()
            .is_ok_and(|it| it.is_file() && it.permissions().mode() & 0o111 != 0)
    };
    path.is_some_and(|path| {
        std::env::split_paths(path).any(|directory| is_program(directory.join(program)))
    })
}

/// What the daemon was asked to start the agent of the new session `session` with, or `None` when something is
/// `in_the_way`, which it is told.
async fn asked_for(
    daemon: &ControlPlane,
    session: &SessionId,
    ticket: &str,
    cli: AgentCli,
    in_the_way: Option<String>,
) -> Result<Option<AgentToStart>, CmdError> {
    let take = TakeAgentStart {
        session: session.clone(),
        ticket: StartTicket::new(ticket),
        cli: cli_as_told(cli),
        refused: in_the_way.clone(),
    };
    let taken = daemon.sessions().take_agent_start(take).await;
    match taken.map_err(|error| daemon.unsent(&error))? {
        Ok(taken) => Ok(taken.agent),
        // It does not start without what it was to be told: I would take it for one that works on that.
        Err(refused) => {
            let too = in_the_way.map(|reason| format!(" This is in the way too: {reason}"));
            bail!(CmdError::failed(format!(
                "{refused}: it was started before, or this shell was not ready in time, and then what it was to be \
                 told is gone. {}{}",
                cli.by_hand(),
                too.unwrap_or_default()
            )))
        }
    }
}

/// Starts a session in `directory`, called `name`, or else after its `agent` when there is one.
pub async fn start_session(
    daemon: &ControlPlane,
    directory: PathBuf,
    place: Option<Place>,
    name: Option<SessionName>,
    agent: Option<AgentToStart>,
) -> Result<std::result::Result<Session, StartSessionError>, SendError> {
    let sessions = daemon.sessions();
    let Some(agent) = agent else {
        let start = StartSession {
            directory,
            place,
            name,
            prompt: None,
            command: None,
        };
        return sessions.start_session(start).await;
    };
    let start = StartSessionWithAgent {
        directory,
        place,
        name,
        agent,
    };
    sessions.start_session_with_agent(start).await
}

const LOOK_FOR_THE_COMMAND: &str = "Look in its terminal whether it ran before you type it.";

/// Why no session started, or why one is there without its agent, and what I do then.
pub fn not_started(refused: &StartSessionError) -> CmdError {
    CmdError::failed(match refused {
        StartSessionError::AgentNotStarted { .. } => {
            format!("{refused}. {}", AgentCli::Claude.by_hand())
        }
        StartSessionError::NotKnown { .. } => {
            format!("{refused}. Look with `komrade session list` before you start another.")
        }
        StartSessionError::CommandNotKnown { .. } => {
            format!("{refused}. {LOOK_FOR_THE_COMMAND}")
        }
        StartSessionError::DirectoryUnusable { .. }
        | StartSessionError::WorktreeNotMade { .. }
        | StartSessionError::NotStarted { .. }
        | StartSessionError::CommandNotStarted { .. } => refused.to_string(),
    })
}

/// Whether `brief` is a prompt without a doubt.
fn check_brief(cli: AgentCli, brief: &str) -> Result<(), CmdError> {
    let program = cli.program();
    if brief.starts_with('-') && !brief.contains(char::is_whitespace) {
        bail!(CmdError::failed(format!(
            "`{brief}` is no option of komrade. What is for `{program}` comes after two dashes: `-- {brief}`."
        )));
    }
    refuse_a_command(cli, brief)
}

/// Refuses a `brief` that `cli` may take for a command of its own.
pub fn refuse_a_command(cli: AgentCli, brief: &str) -> Result<(), CmdError> {
    if cli.may_be_a_command(brief) {
        let program = cli.program();
        bail!(CmdError::failed(format!(
            "`{program}` may take `{brief}` for a command of its own. Say it in more than one word."
        )));
    }
    Ok(())
}

fn not_watched() -> CmdError {
    CmdError::failed("Nothing would say when the agent exits, so it was not started")
}

/// How long what watched an agent stays for a slow disk to take that the agent exited. Nobody waits for it.
const KEPT_WITHIN: Duration = Duration::from_secs(60);

/// Waits until the agent exited, and says so. Its standard input is the lock that says that the agent runs, which it
/// holds until it said so.
///
/// As a child of the agent it only starts itself again and leaves. The second one is a child of the system, which clears
/// it away when it exits: the agent would not, since it does not know that it has a child.
pub async fn agent_watch(args: AgentWatchArgs) -> Result<(), CmdError> {
    if parent() == Some(args.process) {
        let komrade = std::env::current_exe().or_raise(not_watched)?;
        let mut again = Command::new(komrade);
        again.args(std::env::args_os().skip(1));
        again.spawn().or_raise(not_watched)?;
        return Ok(());
    }
    let runs = AgentRuns::from_input();
    // It leaves the terminal, so closing that is neither held up by it nor its end.
    let _ = setsid();
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let asks = Asks::from_env().unwrap_or(Asks::Me);
    let reports = Reports::to(&dirs, daemon_socket(args.daemon.socket)?, asks);
    exit_of(args.process).await;
    let ended = AgentReport {
        cli: args.cli.into(),
        run: AgentRun::new(args.run),
        process: None,
        moment: now(),
        conversation: None,
        wants: None,
        event: AgentEvent::Ended,
    };
    let writing = reports
        .send_start_or_end(SessionId::from(args.session), ended)
        .await;
    // Another agent may start here now, however slow the disk is: what is written of this one changes nothing of that.
    drop(runs);
    if let Some(writing) = writing {
        let _ = tokio::time::timeout(KEPT_WITHIN, writing).await;
    }
    // The end of `main` would wait for a disk that does not answer.
    std::process::exit(0)
}

fn parent() -> Option<u32> {
    getppid().map(|it| it.as_raw_nonzero().get().unsigned_abs())
}

/// Returns once there is no process `process`.
pub(super) async fn exit_of(process: u32) {
    let process = i32::try_from(process).ok().and_then(Pid::from_raw);
    let is_there = |process| test_kill_process(process) != Err(Errno::SRCH);
    while process.is_some_and(is_there) {
        tokio::time::sleep(LOOKED_FOR_EVERY).await;
    }
}

/// The arguments of the agent. The brief comes last, where it is never read as an option or as the value of one.
fn arguments(
    cli: AgentCli,
    plugin: &Path,
    conversation: Option<&ConversationId>,
    args: AgentClaudeArgs,
) -> Vec<OsString> {
    let AgentClaudeArgs {
        brief,
        model,
        arguments,
        ..
    } = args;
    let mine = conversation
        .map(|conversation| cli.resume(conversation))
        .into_iter()
        .flatten()
        .chain(arguments)
        .collect();
    arguments_of(cli, plugin, model.as_deref(), mine, brief.as_deref())
}

/// The same for an agent that a session starts with.
fn asked_arguments(cli: AgentCli, plugin: &Path, asked: &AgentToStart) -> Vec<OsString> {
    let model = asked.model.as_ref().map(ModelName::as_str);
    let message = asked.message.as_ref().map(FirstMessage::as_str);
    arguments_of(cli, plugin, model, Vec::new(), message)
}

fn arguments_of(
    cli: AgentCli,
    plugin: &Path,
    model: Option<&str>,
    mine: Vec<OsString>,
    brief: Option<&str>,
) -> Vec<OsString> {
    let mut arguments = cli.arguments(plugin);
    if let Some(model) = model {
        arguments.extend(["--model".into(), model.into()]);
    }
    arguments.extend(mine);
    if let Some(brief) = brief {
        arguments.extend(cli.brief(brief));
    }
    arguments
}

/// The session that this command runs in, and the others.
async fn session_here(
    daemon: &ControlPlane,
    seat: &impl Seat,
) -> Result<(Session, Vec<Session>), CmdError> {
    let caller = Caller::at(seat).await.ok_or_raise(|| {
        CmdError::failed("You are in no tmux session. Start one with `komrade session start`.")
    })?;
    session_in(daemon.session_list().await?, caller.terminal.as_str())
}

fn session_in(list: SessionList, terminal: &str) -> Result<(Session, Vec<Session>), CmdError> {
    let mut sessions = list.sessions;
    let at = sessions
        .iter()
        .position(|session| session.terminal == terminal);
    let at = at.ok_or_raise(|| {
        CmdError::failed(format!(
            "The tmux session `{terminal}` is no session of komrade. Start one with `komrade session start`."
        ))
    })?;
    Ok((sessions.remove(at), sessions))
}

/// Holds that the agent of `session` runs. One that just exited is in the way until its watcher said so, and a daemon
/// that looks whether one runs is for a moment.
async fn say_it_runs(files: &AgentFiles, session: &SessionId) -> Result<AgentRuns, CmdError> {
    let again = ConstantBuilder::default()
        .with_delay(Duration::from_millis(100))
        .with_max_times(20);
    let runs = (|| async { files.run(session) })
        .retry(again)
        .when(|error| *error == AgentFilesError::AgentRuns)
        .await;
    runs.map_err(|error| {
        CmdError::failed(match error {
            AgentFilesError::AgentRuns => "An agent runs in this session already.".to_owned(),
            other => other.to_string(),
        })
        .into()
    })
}

/// Writes the files of the plugin of `cli` below `directory`, each replaced whole when it is another one.
fn write_plugin(cli: AgentCli, directory: &Path) -> std::io::Result<()> {
    for file in cli.plugin() {
        let path = directory.join(file.path);
        if std::fs::read_to_string(&path).is_ok_and(|text| text == file.text) {
            continue;
        }
        std::fs::create_dir_all(path.parent().unwrap_or(directory))?;
        let next = PathBuf::from(format!("{}.{}", path.display(), std::process::id()));
        std::fs::File::create(&next)?.write_all(file.text.as_bytes())?;
        std::fs::rename(&next, &path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use komrade_sessions_client::Place;

    use super::*;
    use crate::local_daemon::fake::{Answers, FakeDaemon, session_in as session_of};
    use crate::local_daemon::tests::soon;

    #[test]
    fn the_brief_comes_after_what_i_pass_on_and_is_no_option() {
        let args = AgentClaudeArgs {
            brief: Some("--bg: fix it".to_owned()),
            model: Some("opus".to_owned()),
            arguments: vec!["--allowedTools".into(), "Bash".into()],
            resume: true,
            asked: None,
            daemon: SocketArgs::default(),
        };
        let last = ConversationId::new("7c41e0b2").unwrap();

        assert_eq!(
            arguments(AgentCli::Claude, Path::new("/k"), Some(&last), args),
            [
                "--plugin-dir=/k",
                "--model",
                "opus",
                "--resume",
                "7c41e0b2",
                "--allowedTools",
                "Bash",
                "--",
                "--bg: fix it"
            ]
        );
    }

    #[test]
    fn an_agent_goes_on_only_with_a_conversation_that_is_known() {
        let mut session = session_of(Place::Free);
        let last = |session: &Session| last_conversation(AgentCli::Claude, session);
        let refused = last(&session).unwrap_err().to_string();
        assert!(
            refused.contains("`komrade agent claude` starts one"),
            "{refused}"
        );

        for (id, is_one) in [("7c41e0b2", true), ("--bg", false)] {
            session.conversation = Some(komrade_sessions_client::Conversation {
                cli: komrade_sessions_client::AgentCli::Claude,
                id: id.to_owned(),
            });
            assert_eq!(last(&session).is_ok(), is_one, "{id}");
        }
    }

    #[test]
    fn a_conversation_that_is_open_in_another_session_is_told_from_one_that_was() {
        let conversation = |id: &str| komrade_sessions_client::Conversation {
            cli: komrade_sessions_client::AgentCli::Claude,
            id: id.to_owned(),
        };
        let agent = komrade_sessions_client::Agent {
            cli: komrade_sessions_client::AgentCli::Claude,
            status: komrade_sessions_client::AgentState::Working,
            since: komrade_sessions_client::Timestamp::UNIX_EPOCH,
        };
        let mine = Session {
            conversation: Some(conversation("7c41e0b2")),
            state: TerminalState::Live,
            ..session_of(Place::Free)
        };
        let other = Session {
            terminal: "fix/claude".to_owned(),
            agent: Some(agent),
            ..mine.clone()
        };
        let in_another = Session {
            conversation: Some(conversation("5f0c")),
            ..other.clone()
        };
        let exited = Session {
            agent: None,
            ..other.clone()
        };

        assert_eq!(open_in(&[in_another, exited], &mine), None);
        assert_eq!(open_in(&[other], &mine), Some("fix/claude"));
    }

    #[test]
    fn what_a_session_starts_with_reaches_the_agent_whole() {
        let message = "- say \"hi\"\n\t'there' $(rm x) `y`; #z";
        let asked = AgentToStart {
            cli: komrade_sessions_client::AgentCli::Claude,
            model: Some(ModelName::new("opus").unwrap()),
            message: Some(FirstMessage::new(message).unwrap()),
        };
        assert_eq!(
            asked_arguments(AgentCli::Claude, Path::new("/k"), &asked),
            ["--plugin-dir=/k", "--model", "opus", "--", message]
        );
    }

    #[test]
    fn a_program_is_found_on_the_path_when_it_can_be_run() {
        let dir = tempfile::tempdir().unwrap();
        let (empty, bin) = (dir.path().join("empty"), dir.path().join("bin"));
        std::fs::create_dir_all(bin.join("claude-is-a-directory")).unwrap();
        for (name, mode) in [("claude", 0o755), ("notes", 0o644)] {
            std::fs::write(bin.join(name), "").unwrap();
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(bin.join(name), mode).unwrap();
        }
        let path = std::env::join_paths([empty, bin]).unwrap();

        assert!(is_on(Some(&path), "claude"));
        for not_there in ["codex", "notes", "claude-is-a-directory"] {
            assert!(!is_on(Some(&path), not_there), "{not_there}");
        }
        assert!(!is_on(None, "claude"));
    }

    #[tokio::test]
    async fn a_session_that_nobody_asked_an_agent_for_has_none_to_start() {
        let daemon = FakeDaemon::with(Answers::default());
        let session = SessionId::from("a1b2c3d4");
        let asked = asked_for(
            &daemon.plane,
            &session,
            "5f0c",
            AgentCli::Claude,
            Some("no claude".to_owned()),
        );

        let refused = soon(asked).await.unwrap_err().to_string();
        assert!(refused.contains("no agent waits"), "{refused}");
        assert!(refused.contains("in the way too: no claude"), "{refused}");
        assert!(refused.contains("`komrade agent claude \""), "{refused}");
        let told = r#"{"session":"a1b2c3d4","ticket":"5f0c","cli":"claude","refused":"no claude"}"#;
        assert_eq!(daemon.asked(), [told]);
    }

    #[test]
    fn an_agent_starts_with_the_proof_of_its_own_session_or_with_none() {
        let set = |proof: Option<SessionToken>| {
            let mut agent = Command::new("claude");
            // What the shell of another agent has.
            agent
                .env(TOKEN, "b1b2c3d4.77")
                .env(ADDRESS, "claude@kp/other");
            prove_with(&mut agent, proof.as_ref());
            [TOKEN, ADDRESS].map(|name| {
                let (_, value) = agent.get_envs().find(|(it, _)| *it == name).unwrap();
                value.map(|value| value.to_str().unwrap().to_owned())
            })
        };
        let proof = |address: Option<&str>| SessionToken {
            token: komrade_sessions_client::Token::new("a1b2c3d4.5f0c").unwrap(),
            address: address.map(|address| address.parse().unwrap()),
        };
        let token = Some("a1b2c3d4.5f0c".to_owned());

        let address = "claude@kp/authz";
        assert_eq!(
            set(Some(proof(Some(address)))),
            [token.clone(), Some(address.to_owned())]
        );
        assert_eq!(set(Some(proof(None))), [token, None]);
        assert_eq!(set(None), [None, None]);
    }

    #[test]
    fn a_word_that_may_be_no_prompt_is_refused() {
        let check = |brief| check_brief(AgentCli::Claude, brief);
        for brief in ["fix the inbox", "- fix the inbox", "/review"] {
            assert!(check(brief).is_ok(), "{brief}");
        }
        for (brief, why) in [
            ("--continue", "`-- --continue`"),
            ("-c", "`-- -c`"),
            ("update", "a command of its own"),
        ] {
            let refused = check(brief).unwrap_err().to_string();
            assert!(refused.contains(why), "{refused}");
        }
    }

    #[test]
    fn an_agent_runs_in_a_session_of_komrade_alone() {
        let list = || SessionList {
            sessions: vec![session_of(Place::Free)],
            ..SessionList::default()
        };

        assert_eq!(
            session_in(list(), "login").unwrap().0.id.as_str(),
            "a1b2c3d4"
        );
        let refused = session_in(list(), "scratch").unwrap_err().to_string();
        assert!(refused.contains("`scratch` is no session"), "{refused}");
    }

    #[test]
    fn the_plugin_is_written_whole_and_again_when_it_is_another_one() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = dir.path().join("agent-plugins/claude");
        let hooks = plugin.join("hooks/hooks.json");
        write_plugin(AgentCli::Claude, &plugin).unwrap();
        std::fs::write(&hooks, "{}").unwrap();
        write_plugin(AgentCli::Claude, &plugin).unwrap();

        for file in AgentCli::Claude.plugin() {
            let written = std::fs::read_to_string(plugin.join(file.path)).unwrap();
            assert_eq!(written, file.text);
        }
        let in_hooks = std::fs::read_dir(hooks.parent().unwrap()).unwrap();
        assert_eq!(in_hooks.count(), 1);
    }

    #[tokio::test]
    async fn an_agent_is_waited_for_until_it_exits() {
        let moment = Duration::from_millis(50);
        let mut agent = Command::new("sleep").arg("600").spawn().unwrap();
        let waited = tokio::time::timeout(moment, exit_of(agent.id())).await;
        agent.kill().unwrap();
        agent.wait().unwrap();

        assert!(waited.is_err());
        let limit = Duration::from_secs(10);
        let gone = tokio::time::timeout(limit, exit_of(agent.id())).await;
        assert!(gone.is_ok());
    }
}
