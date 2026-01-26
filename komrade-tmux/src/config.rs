use serde::{Deserialize, Serialize};

fn default_on_create() -> Vec<String> {
    vec![]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TmuxConfig {
    #[serde(default = "default_on_create")]
    pub on_create: Vec<String>,
    /// Inline KDL layout configuration
    #[serde(default)]
    pub layout: Option<String>,
    /// Path to a KDL layout file (relative to config dir)
    #[serde(default)]
    pub layout_file: Option<String>,
}

impl Default for TmuxConfig {
    fn default() -> Self {
        Self {
            on_create: default_on_create(),
            layout: None,
            layout_file: None,
        }
    }
}
