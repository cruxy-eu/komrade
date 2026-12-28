//! `komrade hook <cli>`: what every hook of an agent that komrade started runs.

use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::ValueEnum;
use komrade_agents::environment::{RUN, SESSION};
use komrade_agents::{AgentCli, MailOfHook};
use komrade_dirs::KomradeDirs;
use komrade_machine::agent_files::now;
use komrade_session::{AgentReport, AgentRun, Moment};
use komrade_sessions_client::SessionId;
use komrade_walkie_talkie_client::{AgentProcess, WalkieTalkieClient};
use tokio::time::Instant;

use crate::cmd::agent::AgentCliArg;
use crate::cmd::agent::mail::{Hook, Printed};
use crate::cmd::agent::report::Reports;
use crate::local_daemon::asking::{Asks, as_who_asks};
use crate::local_daemon::daemon_socket;

/// How long a hook may take, with what it is told read. Claude Code waits for the one at an interrupt, and holds one
/// that runs in the background to no limit, not even to a `timeout` of its own, so this is the only one there is.
const DONE_WITHIN: Duration = Duration::from_secs(1);

/// When a hook gives up on a daemon that does not answer while the agent waits for it: from its start, and once more for
/// saying that the mail was printed.
const ANSWERED_WITHIN: Duration = Duration::from_millis(200);

/// What a hook may do with the mail of its agent, as `hooks.json` writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum MailOfHookArg {
    /// Hand it over: the agent reads what the hook prints
    HandOver,
    /// Only say that the agent went on after what it was handed before
    Confirm,
}

impl From<MailOfHookArg> for MailOfHook {
    fn from(mail: MailOfHookArg) -> Self {
        match mail {
            MailOfHookArg::HandOver => Self::HandOver,
            MailOfHookArg::Confirm => Self::Confirm,
        }
    }
}

/// Says what the agent does now, does with its mail what `mail` says, and always succeeds: a hook never keeps an agent
/// from going on. It prints nothing but that mail.
pub async fn hook(cli: AgentCliArg, mail: Option<MailOfHookArg>) -> ExitCode {
    let moment = now();
    let since = Instant::now();
    let mail = mail.map(MailOfHook::from);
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
        match hook {
            Some(hook) => hand_over(hook, socket).await,
            None => None,
        }
    };
    if let Some((radio, printed)) = side_by_side(report, mail, answered_by).await {
        let said = printed.say(&radio, now().order);
        let _ = tokio::time::timeout(ANSWERED_WITHIN, said).await;
    }
    Some(())
}

/// The hook that asks for the mail of `agent`. One that was not told what it `may` do with it asks for none: it is of an
/// agent that an older komrade started, and what it prints is thrown away.
fn hook_of_mail(
    cli: AgentCli,
    may: Option<MailOfHook>,
    agent: AgentProcess,
    told: &str,
    moment: Moment,
) -> Option<Hook> {
    let may = may?;
    Some(Hook {
        cli,
        agent,
        at: cli.read_mail_moment(told, may)?,
        may,
        order: moment.order,
    })
}

/// Neither waits for the other, or the agent would wait for both. The mail is given up at `mail_by` and comes with a later
/// hook, and the report goes on: nothing says it again. What the mail brought is there once both are done.
async fn side_by_side<T>(
    report: impl Future<Output = ()>,
    mail: impl Future<Output = Option<T>>,
    mail_by: Instant,
) -> Option<T> {
    let ((), mail) = tokio::join!(report, tokio::time::timeout_at(mail_by, mail));
    mail.ok().flatten()
}

/// The mail that was printed, with whom to tell. `None` when there is none to tell of.
async fn hand_over(hook: Hook, socket: PathBuf) -> Option<(WalkieTalkieClient, Printed)> {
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
    let printed = hook.hand_over(&radio, print).await?;
    Some((radio, printed))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use tokio::sync::Barrier;

    use super::*;

    #[test]
    fn a_hook_of_an_agent_that_an_older_komrade_started_asks_for_no_mail() {
        let asks = |may: Option<MailOfHook>, event: &str| {
            let agent = AgentProcess {
                run: "one".to_owned(),
                process: 31,
            };
            let told = format!(
                r#"{{ "hook_event_name": "{event}", "session_id": "7c41e0b2", "prompt_id": "550e8400" }}"#
            );
            hook_of_mail(AgentCli::Claude, may, agent, &told, now()).is_some()
        };
        for (event, does) in [
            ("UserPromptSubmit", MailOfHook::HandOver),
            ("PostToolBatch", MailOfHook::HandOver),
            ("Stop", MailOfHook::Confirm),
        ] {
            assert!(!asks(None, event), "{event}");
            assert!(asks(Some(does), event), "{event}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn mail_that_does_not_come_is_given_up_and_the_report_is_not() {
        let start = Instant::now();
        let reported = Cell::new(false);
        let report = async {
            tokio::time::sleep(Duration::from_millis(700)).await;
            reported.set(true);
        };
        let never = std::future::pending::<Option<()>>();
        let mail = side_by_side(report, never, start + ANSWERED_WITHIN).await;
        assert_eq!(mail, None);
        assert!(reported.get());
        assert_eq!(start.elapsed(), Duration::from_millis(700));

        let start = Instant::now();
        let never = std::future::pending::<Option<()>>();
        side_by_side(async {}, never, start + ANSWERED_WITHIN).await;
        assert_eq!(start.elapsed(), ANSWERED_WITHIN);
    }

    #[tokio::test(start_paused = true)]
    async fn that_mail_was_printed_is_known_only_once_the_report_is_done() {
        let start = Instant::now();
        let report = tokio::time::sleep(Duration::from_millis(700));
        let mail = async { Some("printed") };
        let mail = side_by_side(report, mail, start + ANSWERED_WITHIN).await;
        assert_eq!(mail, Some("printed"));
        assert_eq!(start.elapsed(), Duration::from_millis(700));
    }

    #[tokio::test(start_paused = true)]
    async fn the_report_and_the_mail_go_side_by_side() {
        let start = Instant::now();
        let both = Barrier::new(2);
        let meets = async || {
            both.wait().await;
        };
        let mail = async {
            meets().await;
            Some(())
        };
        let done = side_by_side(meets(), mail, start + ANSWERED_WITHIN);
        let done = tokio::time::timeout(DONE_WITHIN, done).await;
        assert!(done.is_ok(), "one waits for the other");
        assert_eq!(start.elapsed(), Duration::ZERO);
    }
}
