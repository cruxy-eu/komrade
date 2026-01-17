use komrade_core::config::TmuxConfig;
use std::path::Path;
use std::process::Command;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum TmuxError {
    #[error("Failed to execute tmux command: {0}")]
    CommandError(String),
    #[error("tmux is not available")]
    NotAvailable,
}

pub struct TmuxWindow<'a> {
    config: &'a TmuxConfig,
}

impl<'a> TmuxWindow<'a> {
    pub fn new(config: &'a TmuxConfig) -> Self {
        Self { config }
    }

    /// Check if we're running inside a tmux session
    pub fn is_inside_tmux() -> bool {
        std::env::var("TMUX").is_ok()
    }

    /// Check if tmux is available on the system
    pub fn is_available() -> bool {
        Command::new("tmux")
            .arg("-V")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    /// Create a new tmux window with the given name at the worktree path
    ///
    /// Returns the window ID on success
    pub fn create(&self, name: &str, worktree_path: &Path) -> Result<String, TmuxError> {
        if !Self::is_available() {
            return Err(TmuxError::NotAvailable);
        }

        // Create window and capture its ID
        let output = Command::new("tmux")
            .args([
                "new-window",
                "-n",
                name,
                "-c",
                &worktree_path.display().to_string(),
                "-P",
                "-F",
                "#{window_id}",
            ])
            .output()
            .map_err(|e| TmuxError::CommandError(e.to_string()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(TmuxError::CommandError(stderr.to_string()));
        }

        let window_id = String::from_utf8_lossy(&output.stdout).trim().to_string();

        // Execute configured on_create commands
        for cmd in &self.config.on_create {
            let expanded = cmd.replace("{worktree_path}", &worktree_path.display().to_string());
            self.send_keys(&expanded)?;
        }

        Ok(window_id)
    }

    fn send_keys(&self, keys: &str) -> Result<(), TmuxError> {
        let output = Command::new("tmux")
            .args(["send-keys", keys, "Enter"])
            .output()
            .map_err(|e| TmuxError::CommandError(e.to_string()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(TmuxError::CommandError(stderr.to_string()));
        }

        Ok(())
    }
}

/// Set a tmux window option (used for storing metadata)
pub fn set_window_option(window_id: &str, key: &str, value: &str) -> Result<(), TmuxError> {
    let output = Command::new("tmux")
        .args(["set-option", "-t", window_id, key, value])
        .output()
        .map_err(|e| TmuxError::CommandError(e.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(TmuxError::CommandError(stderr.to_string()));
    }

    Ok(())
}

/// Get a tmux window option
pub fn get_window_option(window_id: &str, key: &str) -> Result<Option<String>, TmuxError> {
    let output = Command::new("tmux")
        .args(["show-options", "-t", window_id, "-v", key])
        .output()
        .map_err(|e| TmuxError::CommandError(e.to_string()))?;

    // If the option doesn't exist, tmux returns non-zero
    if !output.status.success() {
        return Ok(None);
    }

    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if value.is_empty() {
        Ok(None)
    } else {
        Ok(Some(value))
    }
}

/// List all tmux windows with their IDs
pub fn list_windows() -> Result<Vec<String>, TmuxError> {
    let output = Command::new("tmux")
        .args(["list-windows", "-a", "-F", "#{window_id}"])
        .output()
        .map_err(|e| TmuxError::CommandError(e.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(TmuxError::CommandError(stderr.to_string()));
    }

    let windows = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|s| s.to_string())
        .collect();

    Ok(windows)
}
