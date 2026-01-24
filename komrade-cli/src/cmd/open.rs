use crate::Error;
use crate::cmd::global::{GlobalArgs, HasGlobalArgs, ToClient};
use clap::Args;
use komrade_core::OpenSessionError;
use komrade_tmux::{TmuxWindow, generate_window_name};
use std::path::Path;
use std::process::Command;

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

pub fn open(args: OpenArgs) -> Result<(), Error> {
    let client = args.client()?;

    let output = match client.open_session(&args.query) {
        Ok(output) => output,
        Err(e) => match e.current_value() {
            OpenSessionError::Ambiguous(q, sessions) => {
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
            OpenSessionError::Stale(session) => {
                return Err(Error::RunCommand(format!(
                    "Session '{}' is stale (worktree no longer exists at {})",
                    session.short_id(),
                    session.path.display()
                )));
            }
            OpenSessionError::NotFound(q) => {
                return Err(Error::RunCommand(format!(
                    "No session found matching '{}'",
                    q
                )));
            }
            _ => return Err(Error::RunCommand(format!("open: {}", e.current_value()))),
        },
    };

    let session = output.session;
    let config = output.config;

    // Check if we're inside tmux
    if !TmuxWindow::is_inside_tmux() {
        return Err(Error::RunCommand(
            "Not inside a tmux session. Cannot open window.".to_string(),
        ));
    }

    // Try to find existing tmux window for this path
    if let Some(window_id) = find_window_by_path(&session.path) {
        // Window exists, switch to it
        select_window(&window_id)?;
        println!(
            "Switched to session {} ({})",
            session.short_id(),
            session.dir_name().unwrap_or("-")
        );
    } else {
        // Create a new window
        let tmux = TmuxWindow::new(&config.tmux);
        let name_source = if session.prompt.is_empty() {
            session.dir_name().unwrap_or(session.short_id())
        } else {
            &session.prompt
        };
        let window_name = generate_window_name(name_source)?;

        // Check if a layout is configured
        if let Some(layout) = tmux.load_layout(config.config_dir.as_deref())? {
            tmux.create_with_layout(&window_name, &session.path, &layout)?;
        } else {
            tmux.create(&window_name, &session.path)?;
        }
        println!(
            "Opened session {} ({})",
            session.short_id(),
            session.dir_name().unwrap_or("-")
        );
    }

    Ok(())
}

/// Find a tmux window by its working directory path
fn find_window_by_path<P: AsRef<Path>>(path: P) -> Option<String> {
    let path = path.as_ref();
    let output = Command::new("tmux")
        .args([
            "list-windows",
            "-a",
            "-F",
            "#{window_id}:#{pane_current_path}",
        ])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let path_str = path.display().to_string();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if let Some((window_id, window_path)) = line.split_once(':') {
            if window_path == path_str {
                return Some(window_id.to_string());
            }
        }
    }

    None
}

/// Switch to a tmux window
fn select_window(window_id: &str) -> Result<(), Error> {
    let output = Command::new("tmux")
        .args(["select-window", "-t", window_id])
        .output()
        .map_err(|e| komrade_tmux::TmuxError::CommandError(e.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(komrade_tmux::TmuxError::CommandError(stderr.to_string()).into());
    }

    Ok(())
}
