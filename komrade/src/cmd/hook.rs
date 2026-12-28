//! `komrade hook <cli>`: what every hook of an agent that komrade started runs.

use std::io::Read as _;
use std::process::ExitCode;
use std::time::Duration;

use clap::ValueEnum;
use komrade_agents::AgentCli;
use komrade_dirs::KomradeDirs;
use komrade_machine::agent_files::now;
use komrade_session::{AgentReport, AgentRun, Moment};
use komrade_sessions_client::SessionId;

use crate::cmd::agent::{RUN, SESSION};
use crate::cmd::agent_report::Reports;
use crate::cmd::local_daemon::daemon_socket;

/// How long a hook may take, with what it is told read. Claude Code waits for the one at an interrupt, and holds one
/// that runs in the background to no limit, not even to a `timeout` of its own, so this is the only one there is.
const DONE_WITHIN: Duration = Duration::from_secs(1);

/// An agent CLI, as a hook of it names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum HookCli {
    Claude,
}

impl From<HookCli> for AgentCli {
    fn from(cli: HookCli) -> Self {
        match cli {
            HookCli::Claude => Self::Claude,
        }
    }
}

/// Says what the agent does now, prints nothing and always succeeds: a hook never keeps an agent from going on.
pub async fn hook(cli: HookCli) -> ExitCode {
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
    let event = cli.read_hook(&told.await.ok()?.ok()?)?;
    let socket = daemon_socket(std::env::var_os("KOMRADE_SOCKET").map(Into::into)).ok()?;
    let reports = Reports::to(&KomradeDirs::from_env().ok()?, socket);
    let report = AgentReport {
        cli,
        run,
        process,
        moment,
        event,
    };
    reports.send(SessionId::from(session), report).await;
    Some(())
}
