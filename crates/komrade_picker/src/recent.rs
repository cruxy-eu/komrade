//! What was opened from the picker before.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Something that was opened before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PickerRecent {
    /// The worktree at this path, or the session in it.
    Worktree(PathBuf),
    /// The tmux session of this name, one that is no session of komrade's.
    Tmux(String),
}
