//! `komrade hook <cli>`: what every hook of an agent that komrade started runs.

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use komrade_agents::AgentCli;
use komrade_agents::environment::{RUN, SESSION};
use komrade_dirs::KomradeDirs;
use komrade_machine::agent_files::now;
use komrade_session::{AgentReport, AgentRun, Moment};
use komrade_sessions_client::SessionId;
use komrade_walkie_talkie_client::AgentProcess;
use tokio::time::Instant;

use crate::cmd::agent::AgentCliArg;
use crate::cmd::agent::mail::Hook;
use crate::cmd::agent::report::Reports;
use crate::local_daemon::asking::{Asks, as_who_asks};
use crate::local_daemon::daemon_socket;

/// How long a hook may take, with what it is told read. Claude Code waits for the one at an interrupt, and holds one
/// that runs in the background to no limit, not even to a `timeout` of its own, so this is the only one there is.
const DONE_WITHIN: Duration = Duration::from_secs(1);

/// The same for a hook that may hand over mail, its report included: the agent stands still until it ended, at each
/// batch of its tools.
const MAIL_WITHIN: Duration = Duration::from_millis(200);

/// Says what the agent does now, hands it its mail when it can take some, and always succeeds: a hook never keeps an
/// agent from going on. It prints nothing but that mail.
pub async fn hook(cli: AgentCliArg) -> ExitCode {
    let moment = now();
    let since = Instant::now();
    let _ = tokio::time::timeout(DONE_WITHIN, say(cli.into(), moment, since)).await;
    // The end of `main` would wait for a read of the input that nobody closes.
    std::process::exit(0)
}

/// `None` when there is nothing to say.
async fn say(cli: AgentCli, moment: Moment, since: Instant) -> Option<()> {
    // It is a copy of the agent, or was moved out of the terminal of the session.
    if std::env::var_os(cli.background_variable()).is_some() {
        return None;
    }
    let session = std::env::var(SESSION).ok()?;
    let run = AgentRun::new(std::env::var(RUN).ok()?);
    let process = std::env::var(cli.process_variable()).ok();
    let process: Option<u32> = process.and_then(|process| process.parse().ok());
    let told = tokio::task::spawn_blocking(|| {
        let mut told = String::new();
        std::io::stdin().read_to_string(&mut told).map(|_| told)
    });
    let told = told.await.ok()?.ok()?;
    let at = cli.read_mail_moment(&told);
    let limit = match cli.holds_the_agent_up(&told) {
        true => MAIL_WITHIN,
        false => DONE_WITHIN,
    };
    let event = cli.read_hook(&told)?;
    let socket = daemon_socket(std::env::var_os("KOMRADE_SOCKET").map(Into::into)).ok()?;
    let reports = Reports::to(&KomradeDirs::from_env().ok()?, socket.clone());
    let hook = at.zip(process).map(|(at, process)| Hook {
        cli,
        agent: AgentProcess {
            run: run.as_str().to_owned(),
            process,
        },
        at,
        order: moment.order,
    });
    let report = AgentReport {
        cli,
        run,
        process,
        moment,
        conversation: cli.read_conversation(&told),
        event,
    };
    let report = reports.send(SessionId::from(session), report);
    let mail = async {
        if let Some(hook) = hook {
            hand_over(hook, socket).await;
        }
    };
    // Neither waits for the other, or the agent would wait for both.
    let both = async { tokio::join!(report, mail) };
    let _ = tokio::time::timeout_at(since + limit, both).await;
    Some(())
}

/// `None` when the daemon does not say what mail there is.
async fn hand_over(hook: Hook, socket: PathBuf) -> Option<()> {
    let asks = Asks::from_env().ok()?;
    // Whoever shows no token is the user, whose mail is not for an agent.
    if asks == Asks::Me {
        return None;
    }
    let daemon = as_who_asks(Some(socket).into(), asks).await.ok()?;
    let print = |answer: &str| {
        let mut out = std::io::stdout().lock();
        out.write_all(answer.as_bytes())?;
        out.flush()
    };
    let radio = daemon.walkie_talkie();
    hook.hand_over(&radio, print, || now().order).await
}
