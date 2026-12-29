use crate::caller::Caller;
use crate::cmd::session::end_with_worktree::{Outcome, WhenWorkIsLost, end_with_worktree};
use crate::cmd::session::named::{dir_name, find, short_id};
use crate::error::CmdError;
use crate::local_daemon::SocketArgs;
use crate::local_daemon::asking::as_proven;
use crate::prompt;
use clap::Args;
use komrade_machine::prelude::*;
use komrade_session::Seat;
use komrade_sessions_client::{EndSession, Place, Session};

/// Arguments for the rm command.
#[derive(Args)]
pub struct RmArgs {
    /// Session query (address, id, directory name, branch, or prompt words)
    #[arg(required = true, num_args = 1..)]
    pub query: Vec<String>,

    /// Skip confirmation prompt
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Force removal even with uncommitted or unpushed changes
    #[arg(short, long)]
    pub force: bool,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Ends a session. The worktree that was made for it goes with it, unless somebody adopted that.
pub async fn rm<S: Seat>(args: RmArgs, seat: &S) -> Result<(), CmdError> {
    let daemon = as_proven(args.daemon.clone()).await?;
    let list = daemon.session_list().await?;
    let session = find(&list.sessions, &args.query.join(" "))?;

    if !args.yes && !prompt::confirm(&question(session)) {
        println!("Aborted.");
        return Ok(());
    }
    let caller = Caller::at(seat).await;
    let caller = caller.map(|it| it.of_sessions()).transpose()?;
    let mut worktree_stays = None;
    if matches!(session.place, Place::Free) && session.branch.is_some() {
        let when: WhenWorkIsLost<'_, S> = if args.force {
            WhenWorkIsLost::LoseIt
        } else {
            WhenWorkIsLost::Refuse
        };
        match end_with_worktree(&daemon, session, caller, when).await? {
            Outcome::Ended => {}
            Outcome::WorktreeStays { reason } => worktree_stays = Some(reason),
            Outcome::Spared => {
                println!("Aborted.");
                return Ok(());
            }
        }
    } else {
        let ended = daemon
            .sessions()
            .end_session(EndSession {
                id: session.id.clone(),
                caller,
            })
            .await
            .map_err(|error| daemon.unsent(&error))?;
        if let Err(refused) = ended {
            bail!(CmdError::failed(refused.to_string()));
        }
    }

    println!(
        "Removed session {} ({})",
        short_id(session),
        dir_name(session)
    );
    if let Some(reason) = worktree_stays {
        println!("Its worktree stays: {reason}");
    }
    Ok(())
}

fn question(session: &Session) -> String {
    format!(
        "Remove session {} ({})?\n  Branch: {}\n  Path: {}",
        short_id(session),
        dir_name(session),
        session.branch.as_deref().unwrap_or("-"),
        session.directory.display(),
    )
}
