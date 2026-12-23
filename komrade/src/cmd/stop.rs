use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::cmd::lobby;
use clap::Args;
use komrade_machine::prelude::*;
use komrade_machine::{AtRisk, StopSessionError, StopSessionOpts, WhenWorkWouldBeLost};
use komrade_tmux::{PopupAnswer, TmuxContext, TmuxPtyBackend};
use std::io::BufRead;
use std::process::ExitCode;
use std::sync::Arc;

/// Arguments for the stop command.
#[derive(Args)]
pub struct StopArgs {
    /// Stop even when uncommitted changes or unpushed commits would be lost,
    /// without asking
    #[arg(short, long)]
    pub force: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for StopArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

/// Arguments for the question `stop` asks in a tmux popup.
#[derive(Args)]
pub struct StopAskArgs {
    /// The tmux session that would be stopped
    pub session: String,

    #[arg(long)]
    pub uncommitted: bool,

    #[arg(long)]
    pub unpushed: bool,
}

pub async fn stop(args: StopArgs) -> Result<(), CmdError> {
    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;
    let caller = lobby::caller(&client);
    // Git is opened at the session's own worktree: an agent that stops its
    // session may have left it for another directory, even another
    // repository. When the session is not found, the cwd's client reports
    // why.
    let client = match client.session_of(&caller).await {
        Ok(session) if session.reaches_directory() => args
            .global
            .client_in(&session.path)
            .or_raise(|| CmdError::failed("Failed to create client"))?,
        _ => client,
    };
    let when_work_would_be_lost = if args.force {
        WhenWorkWouldBeLost::Force
    } else {
        let tmux = client.config().tmux.clone();
        WhenWorkWouldBeLost::Ask(Box::new(move |session, at_risk| {
            ask(
                TmuxPtyBackend::new(Arc::new(TmuxContext::new(tmux))),
                session,
                at_risk,
            )
        }))
    };

    let stopped = match client
        .stop_session(StopSessionOpts {
            caller,
            when_work_would_be_lost,
        })
        .await
    {
        Ok(stopped) => stopped,
        Err(StopSessionError::OutsideAnySession) => bail!(CmdError::failed(
            "Komrade, you are in no tmux session. `komrade stop` stops the session you are in; \
             `komrade session rm` removes any other."
        )),
        Err(StopSessionError::NotAKomradeSession { name }) => bail!(CmdError::failed(format!(
            "Komrade, the tmux session `{name}` is none of komrade's. There is nothing to stop."
        ))),
        Err(StopSessionError::Cancelled) => {
            println!("The session is spared, Komrade. Its work stays where it is.");
            return Ok(());
        }
        Err(e) => {
            return Err(e
                .raise()
                .raise(CmdError::failed("Failed to stop the session")));
        }
    };

    // Seldom seen: the tmux session this runs in has ended by now.
    println!(
        "Komrade, the session `{}` is stopped. ☭",
        stopped.session.terminal()
    );
    Ok(())
}

/// Ask in a popup over the session, which needs no terminal of this
/// process: `! komrade stop` in an agent has none.
fn ask(tmux: TmuxPtyBackend<TmuxContext>, session: &Session, at_risk: &AtRisk) -> bool {
    let Ok(komrade) = std::env::current_exe() else {
        eprintln!("Komrade, the komrade binary cannot be found to ask. Use `komrade stop -f`.");
        return false;
    };
    let name = session.pty();
    let mut command = format!("{} stop-ask", lobby::quoted(&komrade));
    if at_risk.uncommitted_changes {
        command.push_str(" --uncommitted");
    }
    if at_risk.unpushed_commits {
        command.push_str(" --unpushed");
    }
    command.push(' ');
    command.push_str(&lobby::quoted(std::path::Path::new(name.as_str())));

    match tmux.ask_in_popup(&name, " ☭ KOMRADE ", &command) {
        Ok(PopupAnswer::Yes) => true,
        Ok(PopupAnswer::No) => false,
        Ok(PopupAnswer::NobodyToAsk) => {
            eprintln!(
                "Komrade, nobody is looking at `{name}` to answer, and work would be lost. \
                 Use `komrade stop -f` if it may go."
            );
            false
        }
        Err(error) => {
            eprintln!(
                "Komrade, the question could not be asked ({error}). Use `komrade stop -f` if the work may go."
            );
            false
        }
    }
}

/// The question in the popup: success only on a `y`.
pub fn stop_ask(args: StopAskArgs) -> ExitCode {
    println!();
    println!(" Komrade, the session `{}` still holds", args.session);
    if args.uncommitted {
        println!("   · uncommitted changes");
    }
    if args.unpushed {
        println!("   · unpushed commits");
    }
    println!(" Stopping it now loses them to history.");
    println!();
    print!(" Press y and Enter to stop it anyway. Anything else spares it: ");
    let _ = std::io::Write::flush(&mut std::io::stdout());

    let mut answer = String::new();
    let _ = std::io::stdin().lock().read_line(&mut answer);
    if answer.trim().eq_ignore_ascii_case("y") {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
