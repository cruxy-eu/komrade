//! Start command - creates a new session with worktree.

use crate::Error;
use komrade_core::{start_session, StartSessionInput};
use komrade_tmux::TmuxWindow;
use std::path::PathBuf;

/// Arguments for the start command.
pub struct StartArgs {
    pub description: Vec<String>,
    pub branch_override: Option<String>,
    pub config_path: Option<PathBuf>,
    pub no_tmux: bool,
}

/// Execute the start command.
pub fn start(args: StartArgs) -> Result<(), Error> {
    let result = start_session(StartSessionInput {
        description: args.description.join(" "),
        branch_override: args.branch_override,
        config_path: args.config_path,
        cwd: std::env::current_dir().ok(),
    })?;

    println!("Created session at: {}", result.session.path.display());
    println!("Session ID: {}", result.session.short_id());

    if !args.no_tmux && TmuxWindow::is_inside_tmux() {
        let tmux = TmuxWindow::new(&result.config.tmux);
        tmux.create(&result.session.branch, &result.session.path)?;
        println!("Created tmux window: {}", result.session.branch);
    } else if !args.no_tmux {
        println!("Not inside tmux session, skipping window creation");
    }

    Ok(())
}
