use crate::cmd::CmdError;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::fmt::list::WriteList;
use crate::prompt;
use clap::Args;
use komrade_machine::prelude::*;
use komrade_machine::{Caller, Client, DefaultContext, Lobby};
use std::path::Path;

/// Arguments for the rm command.
#[derive(Args)]
pub struct RmArgs {
    /// Session query (id, directory name, branch, or prompt words)
    #[arg(required = true, num_args = 1..)]
    pub query: Vec<String>,

    /// Skip confirmation prompt
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Force removal even with uncommitted or unpushed changes
    #[arg(short, long)]
    pub force: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for RmArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub fn rm(args: RmArgs) -> Result<(), CmdError> {
    let query = args.query.join(" ");

    let opts = RemoveSessionOpts::default().force(args.force);
    let opts = if args.yes {
        opts
    } else {
        opts.confirm(|info| {
            let session = &info.session;
            let message = format!(
                "Remove session {} ({})?\n  Branch: {}\n  Path: {}",
                session.short_id,
                session.dir_name.as_deref().unwrap_or("-"),
                session.branch,
                session.path,
            );
            prompt::confirm(&message)
        })
    };

    let client = args
        .client()
        .or_raise(|| CmdError::failed("Failed to create client"))?;
    let opts = opts.caller(caller(&client));

    let output = match client.remove_session(&query, opts) {
        Ok(o) => o,
        Err(e) => match &*e {
            RemoveSessionError::Cancelled => {
                println!("Aborted.");
                return Ok(());
            }
            RemoveSessionError::NotFound(q) => {
                bail!(CmdError::failed(format!("No session found matching '{q}'")));
            }
            RemoveSessionError::Ambiguous(q, sessions) => {
                if sessions.len() > 5 {
                    bail!(CmdError::failed(format!(
                        "Too many sessions match '{q}'. Be more specific."
                    )));
                }
                let mut buf = Vec::new();
                let _ = sessions.write_list(&mut buf);
                let list = String::from_utf8_lossy(&buf);
                bail!(CmdError::failed(format!(
                    "Multiple sessions match '{q}'. Be more specific:\n{list}"
                )));
            }
            RemoveSessionError::UncommittedChanges => {
                bail!(CmdError::failed(
                    "Uncommitted changes found. Please commit or stash them before removing the session."
                ));
            }
            RemoveSessionError::UnpushedCommits => {
                bail!(CmdError::failed(
                    "Unpushed commits found. Please push or stash them before removing the session."
                ));
            }
            _ => return Err(e.raise(CmdError::failed("Failed to remove session"))),
        },
    };

    println!(
        "Removed session {} ({})",
        output.session.short_id(),
        output.session.dir_name().unwrap_or("-")
    );

    Ok(())
}

/// Which tmux session this command runs in, and the lobby to go to when it
/// is the one removed: the session picker, as this binary runs it.
fn caller(client: &Client<DefaultContext>) -> Caller {
    let Some(pane) = std::env::var_os("TMUX_PANE") else {
        return Caller::Elsewhere;
    };
    let Some(tmux) = client.pty() else {
        return Caller::Elsewhere;
    };
    let session = match tmux.session_of_pane(&pane.to_string_lossy()) {
        Ok(session) => session,
        Err(error) => {
            tracing::debug!(%error, "could not tell which tmux session this is");
            return Caller::Elsewhere;
        }
    };
    let (Ok(komrade), Some(home)) = (std::env::current_exe(), std::env::home_dir()) else {
        return Caller::Elsewhere;
    };
    Caller::InSession {
        session,
        lobby: Lobby {
            command: format!("{} session pick", quoted(&komrade)),
            cwd: home,
        },
        now: chrono::Local::now().fixed_offset(),
    }
}

/// `path` as one word of a POSIX shell, which tmux runs a command in.
fn quoted(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_one_word_of_the_shell_whatever_it_holds() {
        assert_eq!(
            quoted(Path::new("/Users/me/.cargo/bin/komrade")),
            "'/Users/me/.cargo/bin/komrade'"
        );
        assert_eq!(
            quoted(Path::new("/opt/it's here/komrade")),
            r"'/opt/it'\''s here/komrade'"
        );
    }
}
