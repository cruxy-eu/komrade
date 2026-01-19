use crate::Error;
use komrade_core::{ListOpts, Registry, SessionMatcher};
use std::path::Path;
use std::process::Command;

pub fn remove_session(query: &str, force: bool) -> Result<(), Error> {
    let registry = Registry::new()?;
    let sessions = registry.list(ListOpts::new().include_stale(true))?;

    let matches = SessionMatcher::find_matches(&sessions, query);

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

    // Check if worktree exists
    if session.path.exists() {
        // Check for uncommitted changes
        if !force && has_uncommitted_changes(&session.path)? {
            eprintln!(
                "Session '{}' has uncommitted changes. Use --force to remove anyway.",
                session.short_id()
            );
            std::process::exit(1);
        }

        // Check for unpushed commits
        if !force && has_unpushed_commits(&session.path)? {
            eprintln!(
                "Session '{}' has unpushed commits. Use --force to remove anyway.",
                session.short_id()
            );
            std::process::exit(1);
        }

        // Remove the git worktree
        remove_worktree(&session.path, force)?;
    }

    // Kill tmux window if it exists
    kill_tmux_window_by_path(&session.path);

    // Remove from registry
    registry.remove(&session.id)?;

    println!(
        "Removed session {} ({})",
        session.short_id(),
        session.dir_name().unwrap_or("-")
    );

    Ok(())
}

/// Check if the worktree has uncommitted changes
fn has_uncommitted_changes<P: AsRef<Path>>(path: P) -> Result<bool, Error> {
    let path = path.as_ref();
    let output = Command::new("git")
        .args(["-C", &path.display().to_string(), "status", "--porcelain"])
        .output()
        .map_err(|e| komrade_core::RegistryError::ReadError(e))?;

    Ok(!output.stdout.is_empty())
}

/// Check if the worktree has unpushed commits
fn has_unpushed_commits<P: AsRef<Path>>(path: P) -> Result<bool, Error> {
    let path = path.as_ref();
    // First check if there's an upstream configured
    let upstream = Command::new("git")
        .args([
            "-C",
            &path.display().to_string(),
            "rev-parse",
            "--abbrev-ref",
            "@{u}",
        ])
        .output();

    // If no upstream, we can't check for unpushed commits
    if upstream.is_err() || !upstream.as_ref().unwrap().status.success() {
        return Ok(false);
    }

    // Check for commits that are ahead of upstream
    let output = Command::new("git")
        .args([
            "-C",
            &path.display().to_string(),
            "log",
            "@{u}..",
            "--oneline",
        ])
        .output()
        .map_err(|e| komrade_core::RegistryError::ReadError(e))?;

    Ok(!output.stdout.is_empty())
}

/// Remove the git worktree
fn remove_worktree<P: AsRef<Path>>(path: P, force: bool) -> Result<(), Error> {
    let path_str = path.as_ref().display().to_string();
    let mut args = vec!["worktree", "remove", &path_str];

    if force {
        args.push("--force");
    }

    let output = Command::new("git")
        .args(&args)
        .output()
        .map_err(|e| komrade_core::RegistryError::ReadError(e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        eprintln!("Failed to remove worktree: {}", stderr);
        std::process::exit(1);
    }

    Ok(())
}

/// Kill tmux window associated with the worktree path
fn kill_tmux_window_by_path<P: AsRef<Path>>(path: P) {
    let path = path.as_ref();
    // List all tmux windows with their working directories
    let output = Command::new("tmux")
        .args(["list-windows", "-a", "-F", "#{window_id}:#{pane_current_path}"])
        .output();

    if let Ok(output) = output {
        if output.status.success() {
            let path_str = path.display().to_string();
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                if let Some((window_id, window_path)) = line.split_once(':') {
                    if window_path == path_str {
                        let _ = Command::new("tmux")
                            .args(["kill-window", "-t", window_id])
                            .output();
                        return;
                    }
                }
            }
        }
    }
}
