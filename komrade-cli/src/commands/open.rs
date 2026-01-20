use crate::Error;
use komrade_core::{ConfigResolver, ListOpts, Registry, SessionMatch};
use komrade_tmux::TmuxWindow;
use std::path::Path;
use std::process::Command;

pub fn open_session(query: &str) -> Result<(), Error> {
    let registry = Registry::new()?;
    let sessions = registry.list(ListOpts::new())?;

    if sessions.is_empty() {
        eprintln!("No sessions found");
        std::process::exit(1);
    }

    let matches = sessions.find_matches(query);

    if matches.is_empty() {
        eprintln!("No session found matching '{}'", query);
        std::process::exit(1);
    }

    if matches.len() > 1 {
        eprintln!("Multiple sessions match '{}'. Be more specific:", query);
        for session in matches {
            eprintln!(
                "  {} {} ({})",
                session.short_id(),
                session.dir_name().unwrap_or("-"),
                session.branch
            );
        }
        std::process::exit(1);
    }

    let session = matches[0];

    // Check if we're inside tmux
    if !TmuxWindow::is_inside_tmux() {
        eprintln!("Not inside a tmux session. Cannot open window.");
        std::process::exit(1);
    }

    if session.is_stale() {
        eprintln!(
            "Session '{}' is stale (worktree no longer exists at {})",
            session.short_id(),
            session.path.display()
        );
        std::process::exit(1);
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
        let config = ConfigResolver::load(None)?;
        let tmux = TmuxWindow::new(&config.tmux);
        let name = session.dir_name().unwrap_or(&session.short_id());

        // Check if a layout is configured
        if let Some(layout) = tmux.load_layout(config.config_dir.as_deref())? {
            tmux.create_with_layout(name, &session.path, &layout)?;
        } else {
            tmux.create(name, &session.path)?;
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
