use komrade_core::config::TmuxConfig;
use komrade_tmux_layout::{Layout, Pane, SplitDirection};
use std::path::Path;
use std::process::Command;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum TmuxError {
    #[error("Failed to execute tmux command: {0}")]
    CommandError(String),
    #[error("tmux is not available")]
    NotAvailable,
    #[error("Failed to parse layout: {0}")]
    LayoutError(#[from] komrade_tmux_layout::LayoutError),
    #[error("Failed to read layout file: {0}")]
    LayoutFileError(String),
    #[error("Layout configuration is empty. Either remove the 'layout' setting or provide a valid KDL layout")]
    EmptyLayout,
    #[error("Layout file is empty: {0}. Either remove the 'layout_file' setting or provide a valid KDL layout")]
    EmptyLayoutFile(String),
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

    /// Create a new tmux window with a KDL layout.
    ///
    /// Returns the window ID on success.
    pub fn create_with_layout(
        &self,
        name: &str,
        worktree_path: &Path,
        layout: &Layout,
    ) -> Result<String, TmuxError> {
        if !Self::is_available() {
            return Err(TmuxError::NotAvailable);
        }

        // Create window and capture its pane ID
        let output = Command::new("tmux")
            .args([
                "new-window",
                "-n",
                name,
                "-c",
                &worktree_path.display().to_string(),
                "-P",
                "-F",
                "#{pane_id}:#{window_id}",
            ])
            .output()
            .map_err(|e| TmuxError::CommandError(e.to_string()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(TmuxError::CommandError(stderr.to_string()));
        }

        let output_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let parts: Vec<&str> = output_str.split(':').collect();
        let initial_pane_id = parts.first().unwrap_or(&"").to_string();
        let window_id = parts.get(1).unwrap_or(&"").to_string();

        // Track created panes and which one should be focused
        let mut created_panes: Vec<String> = Vec::new();
        let mut focused_pane: Option<String> = None;

        // Apply layout: create panes recursively
        self.apply_layout_panes(
            &initial_pane_id,
            worktree_path,
            &layout.panes,
            SplitDirection::Horizontal,
            &mut created_panes,
            &mut focused_pane,
        )?;

        // Select the focused pane, or fall back to the first pane
        let pane_to_select = focused_pane.as_ref().or(created_panes.first());
        if let Some(pane_id) = pane_to_select {
            select_pane(pane_id)?;
        }

        Ok(window_id)
    }

    /// Apply a list of panes in a given direction, splitting from the base pane.
    fn apply_layout_panes(
        &self,
        base_pane_id: &str,
        worktree_path: &Path,
        panes: &[Pane],
        direction: SplitDirection,
        created_panes: &mut Vec<String>,
        focused_pane: &mut Option<String>,
    ) -> Result<(), TmuxError> {
        if panes.is_empty() {
            return Ok(());
        }

        // The first pane reuses the base pane
        let first_pane = &panes[0];
        self.setup_pane(
            base_pane_id,
            worktree_path,
            first_pane,
            created_panes,
            focused_pane,
        )?;

        // Subsequent panes are created by splitting
        let mut current_pane_id = base_pane_id.to_string();
        for (i, pane) in panes.iter().enumerate().skip(1) {
            // Calculate percentage for this split
            // When we have N panes remaining (including current), we give current 1/N of space
            let remaining = panes.len() - i;
            let percent = 100 / remaining;

            let new_pane_id = split_pane(&current_pane_id, worktree_path, direction, percent)?;
            self.setup_pane(
                &new_pane_id,
                worktree_path,
                pane,
                created_panes,
                focused_pane,
            )?;
            current_pane_id = new_pane_id;
        }

        Ok(())
    }

    /// Set up a pane: handle its children if container, or send command if leaf.
    fn setup_pane(
        &self,
        pane_id: &str,
        worktree_path: &Path,
        pane: &Pane,
        created_panes: &mut Vec<String>,
        focused_pane: &mut Option<String>,
    ) -> Result<(), TmuxError> {
        if pane.is_container() {
            // Recursively apply children
            self.apply_layout_panes(
                pane_id,
                worktree_path,
                &pane.children,
                pane.split_direction,
                created_panes,
                focused_pane,
            )?;
        } else {
            // Leaf pane: track it and send command if specified
            created_panes.push(pane_id.to_string());
            if pane.focus {
                *focused_pane = Some(pane_id.to_string());
            }
            if let Some(cmd) = pane.full_command() {
                send_keys_to_pane(pane_id, &cmd)?;
            }
        }
        Ok(())
    }

    /// Load a layout from config, checking inline first, then file.
    pub fn load_layout(&self, config_dir: Option<&Path>) -> Result<Option<Layout>, TmuxError> {
        // Check for inline layout first
        if let Some(inline) = &self.config.layout {
            if inline.trim().is_empty() {
                return Err(TmuxError::EmptyLayout);
            }
            let layout = komrade_tmux_layout::parse(inline)?;
            return Ok(Some(layout));
        }

        // Check for layout file
        if let Some(layout_file) = &self.config.layout_file {
            let layout_path = if let Some(dir) = config_dir {
                dir.join(layout_file)
            } else {
                Path::new(layout_file).to_path_buf()
            };

            let content = std::fs::read_to_string(&layout_path).map_err(|e| {
                TmuxError::LayoutFileError(format!("{}: {}", layout_path.display(), e))
            })?;

            if content.trim().is_empty() {
                return Err(TmuxError::EmptyLayoutFile(layout_path.display().to_string()));
            }

            let layout = komrade_tmux_layout::parse(&content)?;
            return Ok(Some(layout));
        }

        Ok(None)
    }
}

/// Split a pane and return the new pane ID.
fn split_pane(
    target_pane_id: &str,
    worktree_path: &Path,
    direction: SplitDirection,
    percent: usize,
) -> Result<String, TmuxError> {
    let direction_flag = match direction {
        SplitDirection::Horizontal => "-h",
        SplitDirection::Vertical => "-v",
    };

    let output = Command::new("tmux")
        .args([
            "split-window",
            direction_flag,
            "-c",
            &worktree_path.display().to_string(),
            "-t",
            target_pane_id,
            "-p",
            &percent.to_string(),
            "-P",
            "-F",
            "#{pane_id}",
        ])
        .output()
        .map_err(|e| TmuxError::CommandError(e.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(TmuxError::CommandError(stderr.to_string()));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Send keys to a specific pane.
fn send_keys_to_pane(pane_id: &str, keys: &str) -> Result<(), TmuxError> {
    let output = Command::new("tmux")
        .args(["send-keys", "-t", pane_id, keys, "Enter"])
        .output()
        .map_err(|e| TmuxError::CommandError(e.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(TmuxError::CommandError(stderr.to_string()));
    }

    Ok(())
}

/// Select a specific pane.
fn select_pane(pane_id: &str) -> Result<(), TmuxError> {
    let output = Command::new("tmux")
        .args(["select-pane", "-t", pane_id])
        .output()
        .map_err(|e| TmuxError::CommandError(e.to_string()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(TmuxError::CommandError(stderr.to_string()));
    }

    Ok(())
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

/// A handle to a specific tmux window.
pub struct Window {
    window_id: String,
}

impl Window {
    /// Create a Window handle from an existing window ID.
    pub fn from_id(window_id: impl Into<String>) -> Self {
        Self {
            window_id: window_id.into(),
        }
    }

    /// Get the window ID.
    pub fn id(&self) -> &str {
        &self.window_id
    }

    /// Find a window by a custom option value (e.g., @komrade_session).
    ///
    /// Searches all tmux windows for one with the specified option set to the given value.
    /// Returns `Ok(None)` if no matching window is found.
    pub fn find_by(key: &str, value: &str) -> Result<Option<Self>, TmuxError> {
        for window_id in list_windows()? {
            if let Some(v) = get_window_option(&window_id, key)?
                && v == value
            {
                return Ok(Some(Self::from_id(window_id)));
            }
        }
        Ok(None)
    }

    /// Kill this window.
    pub fn kill(&self) -> Result<(), TmuxError> {
        let output = Command::new("tmux")
            .args(["kill-window", "-t", &self.window_id])
            .output()
            .map_err(|e| TmuxError::CommandError(e.to_string()))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(TmuxError::CommandError(stderr.to_string()));
        }

        Ok(())
    }

    /// Set a custom option on this window.
    pub fn set_option(&self, key: &str, value: &str) -> Result<(), TmuxError> {
        set_window_option(&self.window_id, key, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with_layout(layout: Option<String>, layout_file: Option<String>) -> TmuxConfig {
        TmuxConfig {
            on_create: vec![],
            layout,
            layout_file,
        }
    }

    #[test]
    fn test_load_layout_returns_none_when_no_layout_configured() {
        let config = config_with_layout(None, None);
        let tmux = TmuxWindow::new(&config);
        let result = tmux.load_layout(None).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_load_layout_errors_on_empty_inline_layout() {
        let config = config_with_layout(Some("".to_string()), None);
        let tmux = TmuxWindow::new(&config);
        let result = tmux.load_layout(None);
        assert!(matches!(result, Err(TmuxError::EmptyLayout)));
    }

    #[test]
    fn test_load_layout_errors_on_whitespace_only_inline_layout() {
        let config = config_with_layout(Some("   \n\t  ".to_string()), None);
        let tmux = TmuxWindow::new(&config);
        let result = tmux.load_layout(None);
        assert!(matches!(result, Err(TmuxError::EmptyLayout)));
    }

    #[test]
    fn test_load_layout_parses_valid_inline_layout() {
        let layout_kdl = r#"layout { pane command="nvim" }"#;
        let config = config_with_layout(Some(layout_kdl.to_string()), None);
        let tmux = TmuxWindow::new(&config);
        let result = tmux.load_layout(None).unwrap();
        assert!(result.is_some());
        let layout = result.unwrap();
        assert_eq!(layout.panes.len(), 1);
        assert_eq!(layout.panes[0].command, Some("nvim".to_string()));
    }

    #[test]
    fn test_load_layout_errors_on_empty_layout_file() {
        let temp_dir = tempfile::tempdir().unwrap();
        let layout_path = temp_dir.path().join("layout.kdl");
        std::fs::write(&layout_path, "").unwrap();

        let config = config_with_layout(None, Some("layout.kdl".to_string()));
        let tmux = TmuxWindow::new(&config);
        let result = tmux.load_layout(Some(temp_dir.path()));
        assert!(matches!(result, Err(TmuxError::EmptyLayoutFile(_))));
    }

    #[test]
    fn test_load_layout_parses_valid_layout_file() {
        let temp_dir = tempfile::tempdir().unwrap();
        let layout_path = temp_dir.path().join("layout.kdl");
        std::fs::write(&layout_path, r#"layout { pane command="cargo test" }"#).unwrap();

        let config = config_with_layout(None, Some("layout.kdl".to_string()));
        let tmux = TmuxWindow::new(&config);
        let result = tmux.load_layout(Some(temp_dir.path())).unwrap();
        assert!(result.is_some());
        let layout = result.unwrap();
        assert_eq!(layout.panes[0].command, Some("cargo test".to_string()));
    }
}
