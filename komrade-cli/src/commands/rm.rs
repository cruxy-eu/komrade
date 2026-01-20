use crate::prompt;
use crate::Error;
use komrade_core::{remove_session, Registry, RegistryError, RemoveSessionInput};
use std::path::Path;
use std::process::Command;

pub fn remove_session_cmd(query: &str, yes: bool, force: bool) -> Result<(), Error> {
    let registry = Registry::new()?;

    // Find the session first to show details for confirmation
    let session = registry.find_one(query).map_err(|e| match e {
        RegistryError::Ambiguous(q, sessions) => {
            eprintln!("Multiple sessions match '{}'. Be more specific:", q);
            for s in sessions {
                eprintln!(
                    "  {} {} ({})",
                    s.short_id(),
                    s.dir_name().unwrap_or("-"),
                    s.branch
                );
            }
            std::process::exit(1);
        }
        other => Error::Registry(other),
    })?;

    // Ask for confirmation unless --yes
    if !yes {
        let message = format!(
            "Remove session {} ({})?\n  Branch: {}\n  Path: {}",
            session.short_id(),
            session.dir_name().unwrap_or("-"),
            session.branch,
            session.path.display()
        );
        if !prompt::confirm(&message) {
            println!("Aborted.");
            return Ok(());
        }
    }

    // Remove the session
    let result = remove_session(RemoveSessionInput { session, force })?;

    // Kill tmux window if it exists
    kill_tmux_window_by_path(&result.session.path);

    println!(
        "Removed session {} ({})",
        result.session.short_id(),
        result.session.dir_name().unwrap_or("-")
    );

    Ok(())
}

/// Kill tmux window associated with the worktree path.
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
