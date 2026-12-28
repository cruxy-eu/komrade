//! `komrade hook <cli>`: what every hook of an agent that komrade started runs.

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::ValueEnum;
use komrade_agents::environment::{RUN, SESSION};
use komrade_agents::{AgentCli, MailMoment};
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

/// When a hook gives up on a daemon that does not answer, counted from its start, while the agent waits for it.
const ANSWERED_WITHIN: Duration = Duration::from_millis(200);

/// What a hook may do with the mail of its agent.
///
/// An agent reads its hooks as it starts, and goes on with them when komrade is updated. Those of before it handed over
/// mail throw away what this program prints, so it takes no mail unless they say that it reaches the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum MailOfHook {
    /// Hand it over: the agent reads what the hook prints, and waits for it.
    HandOver,
    /// Say that the agent went on after what it was handed before. What the hook prints reaches nobody.
    Confirm,
}

/// Says what the agent does now, does with its mail what `mail` says, and always succeeds: a hook never keeps an agent
/// from going on. It prints nothing but that mail.
pub async fn hook(cli: AgentCliArg, mail: Option<MailOfHook>) -> ExitCode {
    let moment = now();
    let since = Instant::now();
    let _ = tokio::time::timeout(DONE_WITHIN, say(cli.into(), mail, moment, since)).await;
    // The end of `main` would wait for a read of the input that nobody closes.
    std::process::exit(0)
}

/// `None` when there is nothing to say.
async fn say(
    cli: AgentCli,
    mail: Option<MailOfHook>,
    moment: Moment,
    since: Instant,
) -> Option<()> {
    // It is a copy of the agent, or was moved out of the terminal of the session.
    if std::env::var_os(cli.background_variable()).is_some() {
        return None;
    }
    let session = SessionId::from(std::env::var(SESSION).ok()?);
    let run = AgentRun::new(std::env::var(RUN).ok()?);
    let process = std::env::var(cli.process_variable()).ok();
    let process: Option<u32> = process.and_then(|process| process.parse().ok());
    let told = tokio::task::spawn_blocking(|| {
        let mut told = String::new();
        std::io::stdin().read_to_string(&mut told).map(|_| told)
    });
    let told = told.await.ok()?.ok()?;
    let socket = daemon_socket(std::env::var_os("KOMRADE_SOCKET").map(Into::into)).ok()?;
    let reports = Reports::to(&KomradeDirs::from_env().ok()?, socket.clone());
    let answered_by = since
        + match mail {
            Some(MailOfHook::HandOver) => ANSWERED_WITHIN,
            Some(MailOfHook::Confirm) | None => DONE_WITHIN,
        };
    let hook = process.and_then(|process| {
        let agent = AgentProcess {
            run: run.as_str().to_owned(),
            process,
        };
        hook_of_mail(cli, mail, agent, &told, moment)
    });
    let event = cli.read_hook(&told);
    let report = async {
        if let Some(event) = event {
            let report = AgentReport {
                cli,
                run,
                process,
                moment,
                conversation: cli.read_conversation(&told),
                event,
            };
            let sent = reports.send_and_tell_until(session, report, answered_by);
            sent.await;
        }
    };
    let mail = async {
        if let Some(hook) = hook {
            hand_over(hook, socket).await;
        }
    };
    side_by_side(report, mail, answered_by).await;
    Some(())
}

/// The hook that asks for the mail of `agent`, when it is told of a moment at which it `may`.
fn hook_of_mail(
    cli: AgentCli,
    may: Option<MailOfHook>,
    agent: AgentProcess,
    told: &str,
    moment: Moment,
) -> Option<Hook> {
    let at = cli.read_mail_moment(told)?;
    match (may?, at.moment) {
        (MailOfHook::HandOver, _) | (MailOfHook::Confirm, MailMoment::TurnEnd) => Some(Hook {
            cli,
            agent,
            at,
            order: moment.order,
        }),
        (MailOfHook::Confirm, MailMoment::Prompt | MailMoment::ToolBoundary) => None,
    }
}

/// Neither waits for the other, or the agent would wait for both. The mail is given up at `mail_by` and comes with a later
/// hook, and the report goes on: nothing says it again.
async fn side_by_side(
    report: impl Future<Output = ()>,
    mail: impl Future<Output = ()>,
    mail_by: Instant,
) {
    let _ = tokio::join!(report, tokio::time::timeout_at(mail_by, mail));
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

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use tokio::sync::Barrier;

    use super::*;

    fn told(event: &str) -> String {
        format!(
            r#"{{ "hook_event_name": "{event}", "session_id": "7c41e0b2", "prompt_id": "550e8400" }}"#
        )
    }

    fn asks(may: impl Into<Option<MailOfHook>>, event: &str) -> bool {
        let agent = AgentProcess {
            run: "one".to_owned(),
            process: 31,
        };
        hook_of_mail(AgentCli::Claude, may.into(), agent, &told(event), now()).is_some()
    }

    #[test]
    fn a_hook_takes_mail_only_when_what_it_prints_reaches_the_agent() {
        for event in ["UserPromptSubmit", "PostToolBatch"] {
            assert!(asks(MailOfHook::HandOver, event), "{event}");
            assert!(!asks(MailOfHook::Confirm, event), "{event}");
            // The hooks of an agent that was started by a komrade of before.
            assert!(!asks(None, event), "{event}");
        }
        assert!(asks(MailOfHook::Confirm, "Stop"));
        assert!(!asks(MailOfHook::HandOver, "Interrupt"));
    }

    #[tokio::test(start_paused = true)]
    async fn mail_that_does_not_come_is_given_up_and_the_report_is_not() {
        let start = Instant::now();
        let reported = Cell::new(false);
        let report = async {
            tokio::time::sleep(Duration::from_millis(700)).await;
            reported.set(true);
        };
        side_by_side(report, std::future::pending(), start + ANSWERED_WITHIN).await;
        assert!(reported.get());
        assert_eq!(start.elapsed(), Duration::from_millis(700));

        let start = Instant::now();
        side_by_side(async {}, std::future::pending(), start + ANSWERED_WITHIN).await;
        assert_eq!(start.elapsed(), ANSWERED_WITHIN);
    }

    #[tokio::test(start_paused = true)]
    async fn the_report_and_the_mail_go_side_by_side() {
        let start = Instant::now();
        let both = Barrier::new(2);
        let meets = async || {
            both.wait().await;
        };
        let done = side_by_side(meets(), meets(), start + ANSWERED_WITHIN);
        let done = tokio::time::timeout(DONE_WITHIN, done).await;
        assert!(done.is_ok(), "one waits for the other");
        assert_eq!(start.elapsed(), Duration::ZERO);
    }
}
