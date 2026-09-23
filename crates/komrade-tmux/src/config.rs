use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TmuxConfig {
    /// Inline KDL layout configuration
    #[serde(default)]
    pub layout: Option<String>,
    /// Path to a KDL layout file (relative to config dir)
    #[serde(default)]
    pub layout_file: Option<String>,
    /// Scrollback buffer size in lines.
    #[serde(default)]
    pub scrollback: Option<usize>,
}
