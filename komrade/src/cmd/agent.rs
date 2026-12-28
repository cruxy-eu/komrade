//! `komrade agent claude`: an agent in the session I am in, with komrade's hooks.
//!
//! This process becomes the agent, so my shell, my keys, the size of the terminal and every signal reach the agent as
//! if komrade were not there, and so does its exit code my shell. What stays of komrade is [`agent_watch`], a process
//! next to it that the agent does not need: it holds the lock that says that the agent runs, and says when it exited.
//! It is no child of the agent and in no terminal, so neither has to wait for it.

use std::ffi::OsString;
use std::io::{ErrorKind, Write as _};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use backon::{ConstantBuilder, Retryable};
use clap::Args;
use komrade_agents::{AgentCli, AgentEvent};
use komrade_dirs::KomradeDirs;
use komrade_machine::agent_files::{AgentFiles, AgentFilesError, AgentRuns, now};
use komrade_machine::prelude::*;
use komrade_session::{AgentReport, AgentRun};
use komrade_sessions_client::{Session, SessionId, SessionList};
use rustix::io::Errno;
use rustix::process::{Pid, getppid, setsid, test_kill_process};

use crate::cmd::CmdError;
use crate::cmd::agent_report::Reports;
use crate::cmd::hook::HookCli;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs, daemon_socket};
use crate::cmd::tmux;

/// The ID of the session that an agent runs in, in its environment, where its hooks find it.
pub const SESSION: &str = "KOMRADE_SESSION";

/// The start of an agent, in its environment.
pub const RUN: &str = "KOMRADE_AGENT_RUN";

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

    /// More arguments for `claude`, as they are
    #[arg(last = true)]
    pub arguments: Vec<OsString>,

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
    pub cli: HookCli,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Becomes Claude Code, so it returns only why it did not.
pub async fn agent_claude(args: AgentClaudeArgs) -> Result<(), CmdError> {
    let cli = AgentCli::Claude;
    if let Some(brief) = &args.brief {
        check_brief(cli, brief)?;
    }
    let socket = daemon_socket(args.daemon.socket.clone())?;
    let session = session_here(&ControlPlane::at(args.daemon.clone())?).await?;
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let reports = Reports::to(&dirs, socket.clone());
    let runs = say_it_runs(&reports.files, &session.id).await?;
    let plugin = dirs.agent_plugin(cli.name());
    write_plugin(cli, &plugin).or_raise(|| {
        let plugin = plugin.display();
        CmdError::failed(format!("The hooks were not written to `{plugin}`"))
    })?;
    let komrade = std::env::current_exe()
        .or_raise(|| CmdError::failed("This program does not know where it is"))?;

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
        event: AgentEvent::Started,
    };
    reports.send(session.id.clone(), started).await;
    let watch = Command::new(&komrade)
        .args(["agent-watch", cli.name(), "--session", session.id.as_str()])
        .args([
            "--run",
            run.as_str(),
            "--process",
            &std::process::id().to_string(),
        ])
        .arg("--socket")
        .arg(&socket)
        .stdin(runs.as_input().or_raise(not_watched)?)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // A key that interrupts or suspends the agent is not for it.
        .process_group(0)
        .status();
    if !watch.or_raise(not_watched)?.success() {
        return Err(not_watched().into());
    }
    let error = Command::new(cli.program())
        .args(arguments(cli, &plugin, args))
        .env(SESSION, session.id.as_str())
        .env(RUN, run.as_str())
        .env(PROGRAM, komrade)
        .env("KOMRADE_SOCKET", socket)
        // It has a terminal, also when a session in the background was what started its shell.
        .env_remove(cli.background_variable())
        .exec();
    let program = cli.program();
    bail!(CmdError::failed(match error.kind() {
        ErrorKind::NotFound => format!("`{program}` is not on your PATH"),
        _ => format!("`{program}` did not run: {error}"),
    }))
}

/// Whether `brief` is a prompt without a doubt.
fn check_brief(cli: AgentCli, brief: &str) -> Result<(), CmdError> {
    let program = cli.program();
    if brief.starts_with('-') && !brief.contains(char::is_whitespace) {
        bail!(CmdError::failed(format!(
            "`{brief}` is no option of komrade. What is for `{program}` comes after two dashes: `-- {brief}`."
        )));
    }
    if cli.may_be_a_command(brief) {
        bail!(CmdError::failed(format!(
            "`{program}` may take `{brief}` for a command of its own. Say it in more than one word."
        )));
    }
    Ok(())
}

fn not_watched() -> CmdError {
    CmdError::failed("Nothing would say when the agent exits, so it was not started")
}

/// Waits until the agent exited, and says so. Its standard input is the lock that says that the agent runs, which it
/// holds for as long as it is there.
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
    // It leaves the terminal, so closing that is neither held up by it nor its end.
    let _ = setsid();
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let reports = Reports::to(&dirs, daemon_socket(args.daemon.socket)?);
    exit_of(args.process).await;
    let ended = AgentReport {
        cli: args.cli.into(),
        run: AgentRun::new(args.run),
        process: None,
        moment: now(),
        event: AgentEvent::Ended,
    };
    reports.send(SessionId::from(args.session), ended).await;
    // The end of `main` would wait for a disk that does not answer.
    std::process::exit(0)
}

fn parent() -> Option<u32> {
    getppid().map(|it| it.as_raw_nonzero().get().unsigned_abs())
}

/// Returns once there is no process `process`.
async fn exit_of(process: u32) {
    let process = i32::try_from(process).ok().and_then(Pid::from_raw);
    let is_there = |process| test_kill_process(process) != Err(Errno::SRCH);
    while process.is_some_and(is_there) {
        tokio::time::sleep(LOOKED_FOR_EVERY).await;
    }
}

/// The arguments of the agent. The brief comes last, where it is never read as an option or as the value of one.
fn arguments(cli: AgentCli, plugin: &Path, args: AgentClaudeArgs) -> Vec<OsString> {
    let mut arguments = cli.arguments(plugin);
    if let Some(model) = args.model {
        arguments.extend(["--model".into(), model.into()]);
    }
    arguments.extend(args.arguments);
    if let Some(brief) = &args.brief {
        arguments.extend(cli.brief(brief));
    }
    arguments
}

/// The session that this command runs in.
async fn session_here(daemon: &ControlPlane) -> Result<Session, CmdError> {
    let here = tmux::Here::find().ok_or_raise(|| {
        CmdError::failed("You are in no tmux session. Start one with `komrade session start`.")
    })?;
    session_in(daemon.session_list().await?, here.terminal.as_str())
}

fn session_in(list: SessionList, terminal: &str) -> Result<Session, CmdError> {
    let mut sessions = list.sessions.into_iter();
    sessions
        .find(|session| session.terminal == terminal)
        .ok_or_raise(|| {
            CmdError::failed(format!(
                "The tmux session `{terminal}` is no session of komrade. Start one with `komrade session start`."
            ))
        })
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
    use crate::cmd::scripted_daemon::session_in as session_of;

    #[test]
    fn the_brief_comes_after_what_i_pass_on_and_is_no_option() {
        let args = AgentClaudeArgs {
            brief: Some("--bg: fix it".to_owned()),
            model: Some("opus".to_owned()),
            arguments: vec!["--allowedTools".into(), "Bash".into()],
            daemon: SocketArgs::default(),
        };

        assert_eq!(
            arguments(AgentCli::Claude, Path::new("/k"), args),
            [
                "--plugin-dir=/k",
                "--model",
                "opus",
                "--allowedTools",
                "Bash",
                "--",
                "--bg: fix it"
            ]
        );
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

        assert_eq!(session_in(list(), "login").unwrap().id.as_str(), "a1b2c3d4");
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
