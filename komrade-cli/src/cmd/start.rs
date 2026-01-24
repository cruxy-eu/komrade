//! Start command - creates a new session with worktree.

use crate::Error;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use clap::Args;
use komrade_core::StartSessionOpts;
use komrade_tmux::{TmuxWindow, generate_window_name, set_window_option};
use komrade_tmux_layout::TemplateVars;

/// Arguments for the start command.
#[derive(Args)]
pub struct StartArgs {
    /// Description for the branch (e.g., "fixing api login-bug")
    #[arg(required = true, num_args = 1..)]
    pub description: Vec<String>,

    /// Override the branch name entirely
    #[arg(short, long)]
    pub branch: Option<String>,

    /// Skip tmux window creation
    #[arg(long)]
    pub no_tmux: bool,

    #[command(flatten)]
    pub global: GlobalArgs,
}

impl HasGlobalArgs for StartArgs {
    fn global(&self) -> &GlobalArgs {
        &self.global
    }
}

/// Execute the start command.
#[tracing::instrument(skip_all)]
pub fn start(args: StartArgs) -> Result<(), Error> {
    let prompt = args.description.join(" ");
    let client = args.client()?;

    let mut opts = StartSessionOpts::default();
    if let Some(branch) = args.branch {
        opts = opts.branch(branch);
    }
    if let Some(cwd) = std::env::current_dir().ok() {
        opts = opts.cwd(cwd);
    }

    let result = client
        .start_session(&prompt, opts)
        .map_err(|e| Error::RunCommand(format!("start: {}", e.current_value())))?;

    println!("Created session at: {}", result.session.path.display());
    println!("Session ID: {}", result.session.short_id());

    // TODO move to core
    if !args.no_tmux && TmuxWindow::is_inside_tmux() {
        let tmux = TmuxWindow::new(client.config().tmux());
        let window_name = generate_window_name(&result.session.prompt)?;

        // Check if a layout is configured
        let window_id = if let Some(layout) =
            tmux.load_layout(result.config.config_dir.as_deref())?
        {
            // Substitute template variables in layout commands
            let dir_name = result
                .session
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            let vars = TemplateVars::new(&result.session.prompt, &result.session.branch, dir_name);
            let layout = layout.substitute_variables(&vars);

            let window_id =
                tmux.create_with_layout(&window_name, &result.session.path, &layout)?;
            println!("Created tmux window: {}", window_name);
            window_id
        } else {
            let window_id = tmux.create(&window_name, &result.session.path)?;
            println!("Created tmux window: {}", window_name);
            window_id
        };

        // Store session ID on window for later lookup (e.g., by rm command)
        set_window_option(&window_id, "@komrade_session", result.session.id.as_str())?;
    } else if !args.no_tmux {
        println!("Not inside tmux session, skipping window creation");
    }

    Ok(())
}
