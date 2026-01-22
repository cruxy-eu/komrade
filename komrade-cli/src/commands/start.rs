//! Start command - creates a new session with worktree.

use crate::Error;
use komrade_core::{Client, StartSessionOpts};
use komrade_tmux::{set_window_option, TmuxWindow};
use komrade_tmux_layout::TemplateVars;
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
    let prompt = args.description.join(" ");

    let mut opts = StartSessionOpts::default();
    if let Some(branch) = args.branch_override {
        opts = opts.branch(branch);
    }
    if let Some(config_path) = args.config_path {
        opts = opts.config_path(config_path);
    }
    if let Some(cwd) = std::env::current_dir().ok() {
        opts = opts.cwd(cwd);
    }

    let client = Client::new()?;
    let result = client.start_session(&prompt, opts)?;

    println!("Created session at: {}", result.session.path.display());
    println!("Session ID: {}", result.session.short_id());

    if !args.no_tmux && TmuxWindow::is_inside_tmux() {
        let tmux = TmuxWindow::new(&result.config.tmux);

        // Check if a layout is configured
        let window_id =
            if let Some(layout) = tmux.load_layout(result.config.config_dir.as_deref())? {
                // Substitute template variables in layout commands
                let dir_name = result
                    .session
                    .path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                let vars =
                    TemplateVars::new(&result.session.prompt, &result.session.branch, dir_name);
                let layout = layout.substitute_variables(&vars);

                let window_id =
                    tmux.create_with_layout(&result.session.branch, &result.session.path, &layout)?;
                println!("Created tmux window with layout: {}", result.session.branch);
                window_id
            } else {
                let window_id = tmux.create(&result.session.branch, &result.session.path)?;
                println!("Created tmux window: {}", result.session.branch);
                window_id
            };

        // Store session ID on window for later lookup (e.g., by rm command)
        set_window_option(&window_id, "@komrade_session", result.session.id.as_str())?;
    } else if !args.no_tmux {
        println!("Not inside tmux session, skipping window creation");
    }

    Ok(())
}
