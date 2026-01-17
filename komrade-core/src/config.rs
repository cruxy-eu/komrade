use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::PathBuf;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("Failed to read config file: {0}")]
    ReadError(#[from] std::io::Error),
    #[error("Failed to parse config file: {0}")]
    ParseError(#[from] toml::de::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    #[serde(default)]
    pub branch: BranchConfig,
    #[serde(default)]
    pub tmux: TmuxConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchConfig {
    #[serde(default = "default_components")]
    pub components: Vec<String>,
    #[serde(default = "default_branch_type")]
    pub default_type: String,
}

fn default_components() -> Vec<String> {
    vec![]
}

fn default_branch_type() -> String {
    "feat".to_string()
}

impl Default for BranchConfig {
    fn default() -> Self {
        Self {
            components: default_components(),
            default_type: default_branch_type(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TmuxConfig {
    #[serde(default = "default_on_create")]
    pub on_create: Vec<String>,
}

fn default_on_create() -> Vec<String> {
    vec![]
}

impl Default for TmuxConfig {
    fn default() -> Self {
        Self {
            on_create: default_on_create(),
        }
    }
}

impl Config {
    pub fn load() -> Result<Self, ConfigError> {
        let user_config = Self::load_user_config()?;
        let repo_config = Self::load_repo_config()?;

        Ok(Self::merge(user_config, repo_config))
    }

    pub fn from_reader(reader: impl Read) -> Result<Self, ConfigError> {
        let mut content = String::new();
        std::io::BufReader::new(reader).read_to_string(&mut content)?;
        let config: Config = toml::from_str(&content)?;
        Ok(config)
    }

    fn user_config_path() -> Option<PathBuf> {
        dirs_path().map(|p| p.join("config.toml"))
    }

    fn repo_config_path() -> Option<PathBuf> {
        std::env::current_dir()
            .ok()
            .map(|p| p.join(".komrade.toml"))
    }

    fn load_user_config() -> Result<Option<Config>, ConfigError> {
        let Some(path) = Self::user_config_path() else {
            return Ok(None);
        };

        if !path.exists() {
            return Ok(None);
        }

        let content = std::fs::read_to_string(&path)?;
        let config: Config = toml::from_str(&content)?;
        Ok(Some(config))
    }

    fn load_repo_config() -> Result<Option<Config>, ConfigError> {
        let Some(path) = Self::repo_config_path() else {
            return Ok(None);
        };

        if !path.exists() {
            return Ok(None);
        }

        let content = std::fs::read_to_string(&path)?;
        let config: Config = toml::from_str(&content)?;
        Ok(Some(config))
    }

    fn merge(user: Option<Config>, repo: Option<Config>) -> Config {
        match (user, repo) {
            (None, None) => Config::default(),
            (Some(user), None) => user,
            (None, Some(repo)) => repo,
            (Some(user), Some(repo)) => Config {
                branch: BranchConfig {
                    components: if repo.branch.components.is_empty() {
                        user.branch.components
                    } else {
                        repo.branch.components
                    },
                    default_type: if repo.branch.default_type == default_branch_type() {
                        user.branch.default_type
                    } else {
                        repo.branch.default_type
                    },
                },
                tmux: TmuxConfig {
                    on_create: if repo.tmux.on_create.is_empty() {
                        user.tmux.on_create
                    } else {
                        repo.tmux.on_create
                    },
                },
            },
        }
    }
}

impl TryFrom<PathBuf> for Config {
    type Error = ConfigError;

    fn try_from(path: PathBuf) -> Result<Self, Self::Error> {
        let file = std::fs::File::open(path)?;
        Self::from_reader(file)
    }
}

impl TryFrom<&std::path::Path> for Config {
    type Error = ConfigError;

    fn try_from(path: &std::path::Path) -> Result<Self, Self::Error> {
        let file = std::fs::File::open(path)?;
        Self::from_reader(file)
    }
}

fn dirs_path() -> Option<PathBuf> {
    std::env::var("XDG_CONFIG_HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".config")))
        .map(|p| p.join("komrade"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert_eq!(config.branch.default_type, "feat");
        assert!(config.branch.components.is_empty());
        assert!(config.tmux.on_create.is_empty());
    }

    #[test]
    fn test_parse_config() {
        let toml_str = r#"
[branch]
components = ["api", "ui", "core"]
default_type = "fix"

[tmux]
on_create = ["nvim ."]
"#;
        let config: Config = toml::from_str(toml_str).unwrap();
        assert_eq!(config.branch.default_type, "fix");
        assert_eq!(config.branch.components, vec!["api", "ui", "core"]);
        assert_eq!(config.tmux.on_create, vec!["nvim ."]);
    }

    #[test]
    fn test_merge_configs() {
        let user = Config {
            branch: BranchConfig {
                components: vec!["api".to_string(), "ui".to_string()],
                default_type: "feat".to_string(),
            },
            tmux: TmuxConfig {
                on_create: vec!["nvim .".to_string()],
            },
        };

        let repo = Config {
            branch: BranchConfig {
                components: vec!["backend".to_string()],
                default_type: "feat".to_string(),
            },
            tmux: TmuxConfig {
                on_create: vec![],
            },
        };

        let merged = Config::merge(Some(user), Some(repo));
        assert_eq!(merged.branch.components, vec!["backend"]);
        assert_eq!(merged.tmux.on_create, vec!["nvim ."]);
    }
}
