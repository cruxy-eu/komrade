use crate::config::TmuxConfig;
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

pub struct Tmux<'a> {
    config: &'a TmuxConfig,
}

impl<'a> Tmux<'a> {
    pub fn new(config: &'a TmuxConfig) -> Self {
        Self { config }
    }

    pub fn is_inside_tmux() -> bool {
        std::env::var("TMUX").is_ok()
    }

    pub fn is_available() -> bool {
        Command::new("tmux")
            .arg("-V")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    pub fn create_window(&self, name: &str, worktree_path: &Path) -> Result<(), TmuxError> {
        if !Self::is_available() {
            return Err(TmuxError::NotAvailable);
        }

        let output = Command::new("tmux")
            .args([
                "new-window",
                "-n",
                name,
                "-c",
                &worktree_path.display().to_string(),
            ])
            .output()
            .map_err(|e| TmuxError::CommandError(e.to_string()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(TmuxError::CommandError(stderr.to_string()));
        }

        for cmd in &self.config.on_create {
            let expanded = cmd.replace("{worktree_path}", &worktree_path.display().to_string());
            self.send_keys(&expanded)?;
        }

        Ok(())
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
