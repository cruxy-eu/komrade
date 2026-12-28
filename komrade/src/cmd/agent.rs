//! `komrade agent claude`: an agent in the session I am in, with komrade's hooks.
//!
//! This process stays the parent of the agent, so it sees the agent exit, however it does, and says so. It holds the
//! lock that says that the agent runs, which goes with this process too.

use std::ffi::OsString;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

use backon::{ConstantBuilder, Retryable};
use chrono::Utc;
use clap::Args;
use komrade_agents::{AgentCli, AgentEvent};
use komrade_dirs::KomradeDirs;
use komrade_machine::agent_files::{AgentFiles, AgentFilesError, AgentRuns};
use komrade_machine::prelude::*;
use komrade_session::AgentReport;
use komrade_sessions_client::{Session, SessionId, SessionList};
use rustix::process::{Pid, Signal, WaitOptions, getpid, kill_process, waitpid};
use tokio::signal::unix::{SignalKind, signal};

use crate::cmd::CmdError;
use crate::cmd::agent_report::Reports;
use crate::cmd::local_daemon::{ControlPlane, SocketArgs, daemon_socket};
use crate::cmd::tmux;

/// The ID of the session that an agent runs in, in its environment, where its hooks find it.
pub const SESSION: &str = "KOMRADE_SESSION";

/// This komrade, in the environment of an agent: what its hooks run.
const PROGRAM: &str = "KOMRADE_BIN";

/// Arguments for `komrade agent claude`.
#[derive(Args)]
pub struct AgentClaudeArgs {
    /// What the agent is to do: its first prompt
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

/// Runs Claude Code until it exits, and exits as it did.
pub async fn agent_claude(args: AgentClaudeArgs) -> Result<ExitCode, CmdError> {
    let cli = AgentCli::Claude;
    let socket = daemon_socket(args.daemon.socket.clone())?;
    let session = session_here(&ControlPlane::at(args.daemon.clone())?).await?;
    let dirs = KomradeDirs::from_env().or_raise(|| CmdError::failed("No home directory"))?;
    let reports = Reports::to(&dirs, socket.clone());
    let _runs = say_it_runs(&reports.files, &session.id).await?;
    let plugin = dirs.agent_plugin(cli.name());
    write_plugin(cli, &plugin).or_raise(|| {
        let plugin = plugin.display();
        CmdError::failed(format!("The hooks were not written to `{plugin}`"))
    })?;
    let komrade = std::env::current_exe()
        .or_raise(|| CmdError::failed("This program does not know where it is"))?;

    let mut command = Command::new(cli.program());
    command
        .args(arguments(cli, &plugin, args))
        .env(SESSION, session.id.as_str())
        .env(PROGRAM, komrade)
        .env("KOMRADE_SOCKET", socket);
    let report = |event| AgentReport {
        cli,
        at: Utc::now(),
        event,
    };
    let started = report(AgentEvent::Started);
    reports.send(session.id.clone(), started).await;
    let code = run(command).await;
    reports.send(session.id, report(AgentEvent::Ended)).await;
    code.map_err(|error| {
        let program = cli.program();
        CmdError::failed(match error.kind() {
            ErrorKind::NotFound => format!("`{program}` is not on your PATH"),
            _ => format!("`{program}` did not run: {error}"),
        })
        .into()
    })
}

/// The arguments of the agent. The brief comes before mine: one of those may take every word that follows it.
fn arguments(cli: AgentCli, plugin: &Path, args: AgentClaudeArgs) -> Vec<OsString> {
    let mut arguments = cli.arguments(plugin);
    if let Some(model) = args.model {
        arguments.extend(["--model".into(), model.into()]);
    }
    arguments.extend(args.brief.map(OsString::from));
    arguments.extend(args.arguments);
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

/// Holds that the agent of `session` runs. A daemon that looks whether one does is in the way for a moment.
async fn say_it_runs(files: &AgentFiles, session: &SessionId) -> Result<AgentRuns, CmdError> {
    let again = ConstantBuilder::default()
        .with_delay(Duration::from_millis(50))
        .with_max_times(5);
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

/// Runs `command` in the foreground of my shell, and returns the code it exits with.
async fn run(mut command: Command) -> std::io::Result<ExitCode> {
    // A key that interrupts reaches both, and it is the agent that decides what it does. An agent starts with neither
    // of these handled.
    let _interrupt = signal(SignalKind::interrupt())?;
    let _quit = signal(SignalKind::quit())?;
    let child = command.spawn()?;
    let agent = Pid::from_child(&child);
    let waited = tokio::task::spawn_blocking(move || wait_for(agent)).await;
    waited.map_err(std::io::Error::other)?
}

/// Waits until `agent` exits. When it is suspended this process is too, so that my shell is back at its prompt.
fn wait_for(agent: Pid) -> std::io::Result<ExitCode> {
    loop {
        let status = match waitpid(Some(agent), WaitOptions::UNTRACED) {
            Ok(Some((_, status))) => status,
            Ok(None) | Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        };
        if status.stopped() {
            kill_process(getpid(), Signal::STOP)?;
            continue;
        }
        let code = status
            .exit_status()
            .or_else(|| status.terminating_signal().map(|signal| 128 + signal));
        let code = code.and_then(|code| u8::try_from(code).ok());
        return Ok(code.map_or(ExitCode::FAILURE, ExitCode::from));
    }
}

#[cfg(test)]
mod tests {
    use komrade_sessions_client::Place;

    use super::*;
    use crate::cmd::scripted_daemon::session_in as session_of;

    #[test]
    fn the_brief_comes_before_what_i_pass_on() {
        let args = AgentClaudeArgs {
            brief: Some("fix the inbox".to_owned()),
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
                "fix the inbox",
                "--allowedTools",
                "Bash"
            ]
        );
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
    async fn it_exits_as_the_agent_does() {
        let mut exits = Command::new("sh");
        exits.args(["-c", "exit 7"]);
        assert_eq!(run(exits).await.unwrap(), ExitCode::from(7));

        let mut killed = Command::new("sh");
        killed.args(["-c", "kill -TERM $$"]);
        assert_eq!(run(killed).await.unwrap(), ExitCode::from(143));

        let gone = run(Command::new("/no/such/agent")).await;
        assert_eq!(gone.unwrap_err().kind(), ErrorKind::NotFound);
    }
}
