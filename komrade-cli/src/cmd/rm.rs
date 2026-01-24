use crate::Error;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::prompt;
use clap::Args;
use komrade_core::{RemoveSessionError, RemoveSessionOpts};
use komrade_tmux::Window;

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

pub fn rm(args: RmArgs) -> Result<(), Error> {
    let query = args.query.join(" ");

    let opts = RemoveSessionOpts::default().force(args.force);
    let opts = if args.yes {
        opts
    } else {
        opts.confirm(|session| {
            let message = format!(
                "Remove session {} ({})?\n  Branch: {}\n  Path: {}",
                session.short_id(),
                session.dir_name().unwrap_or("-"),
                session.branch,
                session.path.display()
            );
            prompt::confirm(&message)
        })
    };

    let client = args.client()?;
    let output = match client.remove_session(&query, opts) {
        Ok(output) => output,
        Err(e) => match e.current_value() {
            RemoveSessionError::NotFound(q) => {
                return Err(Error::RunCommand(format!("No session found matching '{}'", q)));
            }
            RemoveSessionError::Ambiguous(q, sessions) => {
                let mut msg = format!("Multiple sessions match '{}'. Be more specific:", q);
                for s in sessions {
                    msg.push_str(&format!(
                        "\n  {} {} ({})",
                        s.short_id(),
                        s.dir_name().unwrap_or("-"),
                        s.branch
                    ));
                }
                return Err(Error::RunCommand(msg));
            }
            RemoveSessionError::Cancelled => {
                println!("Aborted.");
                return Ok(());
            }
            _ => return Err(Error::RunCommand(format!("rm: {}", e.current_value()))),
        },
    };

    // Kill tmux window if it exists
    if let Ok(Some(window)) = Window::find_by("@komrade_session", output.session.id.as_str()) {
        let _ = window.kill();
    }

    println!(
        "Removed session {} ({})",
        output.session.short_id(),
        output.session.dir_name().unwrap_or("-")
    );

    Ok(())
}
