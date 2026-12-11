use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TmuxConfig {
    /// Scrollback buffer size in lines.
    #[serde(default)]
    pub scrollback: Option<usize>,
}
