use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use crate::cmd::CmdError;
use crate::fmt::list::WriteList;
use clap::Args;
use komrade_core::prelude::*;

/// Arguments for the open command.
#[derive(Args)]
pub struct OpenArgs {
    /// Session query (id, directory name, branch, or prompt word)
    pub query: String,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for OpenArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

pub fn open(args: OpenArgs) -> Result<(), CmdError> {
    let client = args.client().or_raise(|| CmdError::failed("Failed to create client"))?;

    if let Err(e) = client.open_session(&args.query) {
        match e.current_value() {
            OpenSessionError::Ambiguous(q, sessions) => {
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
            OpenSessionError::NotFound(q) => {
                bail!(CmdError::failed(format!("No session found matching '{q}'")));
            }
            OpenSessionError::Stale(session) => {
                bail!(CmdError::failed(format!(
                    "Session '{}' is stale (worktree no longer exists at {})",
                    session.short_id(),
                    session.path.display()
                )));
            }
            OpenSessionError::NotInsideTmux => {
                bail!(CmdError::failed("Not inside tmux"));
            }
        }
    }

    Ok(())
}

// TODO: Move to komrade-core open_session
//
// // Check if we're inside tmux
// if !TmuxWindow::is_inside_tmux() {
//     bail!(OpenSessionError::NotInsideTmux);
// }
//
// // Try to find existing tmux window for this path
// if let Some(window_id) = find_window_by_path(&session.path) {
//     // Window exists, switch to it
//     select_window(&window_id)?;
//     println!(
//         "Switched to session {} ({})",
//         session.short_id(),
//         session.dir_name().unwrap_or("-")
//     );
// } else {
//     // Create a new window
//     let tmux = TmuxWindow::new(&config.tmux);
//     let name_source = if session.prompt.is_empty() {
//         session.dir_name().unwrap_or(session.short_id())
//     } else {
//         &session.prompt
//     };
//     let window_name = generate_window_name(name_source)?;
//
//     // Check if a layout is configured
//     if let Some(layout) = tmux.load_layout(config.config_dir.as_deref())? {
//         tmux.create_with_layout(&window_name, &session.path, &layout)?;
//     } else {
//         tmux.create(&window_name, &session.path)?;
//     }
//     println!(
//         "Opened session {} ({})",
//         session.short_id(),
//         session.dir_name().unwrap_or("-")
//     );
// }
