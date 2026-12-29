//! `komrade hook <cli>`: what every hook of an agent that komrade started runs.

use std::io::Read as _;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Args, ValueEnum};
use komrade_agents::AgentCli;
use komrade_agents::environment::{RUN, SESSION};
use komrade_dirs::KomradeDirs;
use komrade_machine::agent_files::now;
use komrade_machine::prelude::Result;
use komrade_session::{AgentReport, AgentRun, Moment};
use komrade_sessions_client::{AgentToStart, FirstMessage, ModelName, SessionId};

use crate::cmd::CmdError;
use crate::cmd::agent::refuse_a_command;
use crate::cmd::agent::report::{Reports, cli_as_told};
use crate::cmd::local_daemon::daemon_socket;

/// How long a hook may take, with what it is told read. Claude Code waits for the one at an interrupt, and holds one
/// that runs in the background to no limit, not even to a `timeout` of its own, so this is the only one there is.
const DONE_WITHIN: Duration = Duration::from_secs(1);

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

/// Says what the agent does now, prints nothing and always succeeds: a hook never keeps an agent from going on.
pub async fn hook(cli: AgentCliArg) -> ExitCode {
    let moment = now();
    let _ = tokio::time::timeout(DONE_WITHIN, say(cli.into(), moment)).await;
    // The end of `main` would wait for a read of the input that nobody closes.
    std::process::exit(0)
}

/// `None` when there is nothing to say.
async fn say(cli: AgentCli, moment: Moment) -> Option<()> {
    // It is a copy of the agent, or was moved out of the terminal of the session.
    if std::env::var_os(cli.background_variable()).is_some() {
        return None;
    }
    let session = std::env::var(SESSION).ok()?;
    let run = AgentRun::new(std::env::var(RUN).ok()?);
    let process = std::env::var(cli.process_variable()).ok();
    let process = process.and_then(|process| process.parse().ok());
    let told = tokio::task::spawn_blocking(|| {
        let mut told = String::new();
        std::io::stdin().read_to_string(&mut told).map(|_| told)
    });
    let told = told.await.ok()?.ok()?;
    let event = cli.read_hook(&told)?;
    let socket = daemon_socket(std::env::var_os("KOMRADE_SOCKET").map(Into::into)).ok()?;
    let reports = Reports::to(&KomradeDirs::from_env().ok()?, socket);
    let report = AgentReport {
        cli,
        run,
        process,
        moment,
        conversation: cli.read_conversation(&told),
        event,
    };
    reports.send(SessionId::from(session), report).await;
    Some(())
}
