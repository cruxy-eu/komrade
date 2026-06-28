use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use thiserror::Error;

// Re-export TmuxConfig from komrade-tmux
pub use komrade_tmux::TmuxConfig;

#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("Failed to read config file: {0}")]
    ReadError(#[from] std::io::Error),
    #[error("Failed to parse config file: {0}")]
    ParseError(#[from] toml::de::Error),
}

#[derive(Error, Debug)]
pub enum InitError {
    #[error("Config file already exists: {0}")]
    AlreadyExists(PathBuf),
    #[error("Failed to write config file: {0}")]
    WriteError(#[source] std::io::Error),
}

/// Options for initializing a config file.
pub struct InitOpts {
    /// Overwrite existing config file if it exists.
    pub force: bool,
}

/// Output from initializing a config file.
pub struct InitOutput {
    /// Path to the config file.
    pub path: PathBuf,
    /// Whether the file was created (false if it already existed and force was not set).
    pub created: bool,
}

/// The default configuration template.
pub const DEFAULT_CONFIG: &str = r#"# Komrade configuration
# See https://github.com/cruxy-eu/komrade for documentation

[branch]
# Valid component names for branch naming (e.g., "api", "ui", "core")
# components = []

# Default branch type when none specified
# default_type = "feat"

[tmux]
# Inline KDL layout (mutually exclusive with layout_file)
# layout = """
# layout {
#     pane split_direction="vertical" {
#         pane command="npm run dev" size="30%"
#         pane
#     }
# }
# """

# Path to external KDL layout file
# layout_file = "layout.kdl"

# Scrollback buffer size (lines)
# scrollback = 10000

[worktree]
# Default directory for new worktrees (relative to current worktree)
# default_target = ".."

# Rules for placing worktrees based on branch patterns
# [[worktree.rules]]
# pattern = "release/*"
# target = "~/releases"

# Copy files from source worktree to new worktrees
# [worktree.copy]
# include = [".envrc", ".env.local"]
# exclude = []

[git]
# Git config options passed via -c flags during worktree creation
# Useful for disabling hooks that slow down worktree creation
# "core.hooksPath" = "/dev/null"
# "core.autocrlf" = "false"

[pty]
# PTY backend: "dtach" (default) or "tmux"
# backend = "dtach"
"#;

/// Initialize a config file at the specified path.
///
/// This is a standalone function (not a `Client` method) because `init`
/// doesn't require git repository access, session registry, or config resolution.
pub fn init_config(path: impl Into<PathBuf>, opts: InitOpts) -> Result<InitOutput, InitError> {
    let path = path.into();

    if path.exists() && !opts.force {
        return Ok(InitOutput {
            path,
            created: false,
        });
    }

    std::fs::write(&path, DEFAULT_CONFIG).map_err(InitError::WriteError)?;

    Ok(InitOutput {
        path,
        created: true,
    })
}

/// Git configuration options for worktree operations.
///
/// Allows setting arbitrary git config values that are passed via `-c` flags
/// to git commands (e.g., `git -c core.hooksPath=/dev/null worktree add`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GitConfig {
    /// Key-value pairs of git config options (e.g., "core.hooksPath" = "/dev/null")
    #[serde(flatten)]
    pub options: HashMap<String, String>,
}

impl GitConfig {
    /// Merge CLI overrides with config file options.
    /// CLI options take precedence for the same keys.
    pub fn merge(&self, overrides: &[(String, String)]) -> Self {
        let mut merged = self.options.clone();
        for (k, v) in overrides {
            merged.insert(k.clone(), v.clone());
        }
        Self { options: merged }
    }

    /// Check if there are any config options set.
    pub fn is_empty(&self) -> bool {
        self.options.is_empty()
    }

    /// Generate `-c key=value` args for git commands.
    pub fn to_args(&self) -> Vec<String> {
        self.options
            .iter()
            .flat_map(|(k, v)| vec!["-c".to_string(), format!("{}={}", k, v)])
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    #[serde(default)]
    pub branch: BranchConfig,
    #[serde(default)]
    pub tmux: TmuxConfig,
    #[serde(default)]
    pub worktree: WorktreeConfig,
    /// Git configuration options for worktree operations
    #[serde(default)]
    pub git: GitConfig,
    /// PTY configuration
    #[serde(default)]
    pub pty: PtyConfig,
    /// Terminal configuration
    #[serde(default)]
    pub terminal: TerminalConfig,
    /// Directory where the config file was loaded from (not serialized)
    #[serde(skip)]
    pub config_dir: Option<PathBuf>,
}

/// Terminal integration configuration.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TerminalConfig {
    /// Shell command that brings the terminal window to the foreground
    /// (e.g. `open -a Alacritty` on macOS). Optional.
    #[serde(default)]
    pub focus: Option<String>,
}

impl TerminalConfig {
    /// Bring the terminal window to the foreground using the configured `focus`
    /// command, if one is set. Best-effort: failures are ignored.
    pub fn bring_to_front(&self) {
        if let Some(command) = &self.focus {
            let _ = std::process::Command::new("sh")
                .arg("-c")
                .arg(command)
                .status();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorktreeConfig {
    #[serde(default = "default_worktree_target")]
    pub default_target: String,
    #[serde(default)]
    pub rules: Vec<WorktreeRule>,
    /// Configuration for copying files to new worktrees
    #[serde(default)]
    pub copy: WorktreeCopyConfig,
}

/// Configuration for copying files from the source worktree to new worktrees
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorktreeCopyConfig {
    /// Glob patterns for files/directories to include (if empty, nothing is copied)
    #[serde(default)]
    pub include: Vec<String>,
    /// Glob patterns for files/directories to exclude (applied after include)
    #[serde(default)]
    pub exclude: Vec<String>,
}

impl WorktreeConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_default_target(mut self, target: impl Into<String>) -> Self {
        self.default_target = target.into();
        self
    }

    pub fn with_rule(mut self, pattern: impl Into<String>, target: impl Into<String>) -> Self {
        self.rules.push(WorktreeRule {
            pattern: pattern.into(),
            target: target.into(),
        });
        self
    }

    pub fn with_copy_include(mut self, pattern: impl Into<String>) -> Self {
        self.copy.include.push(pattern.into());
        self
    }

    pub fn with_copy_exclude(mut self, pattern: impl Into<String>) -> Self {
        self.copy.exclude.push(pattern.into());
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeRule {
    pub pattern: String,
    pub target: String,
}

fn default_worktree_target() -> String {
    "..".to_string()
}

/// The PTY backend to use for session terminals.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PtyBackendKind {
    #[default]
    Dtach,
    Tmux,
}

/// Configuration for PTY sessions.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PtyConfig {
    /// Which PTY backend to use.
    #[serde(default)]
    pub backend: PtyBackendKind,
}

/// Behavior when a branch already exists during session creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OnConflict {
    /// Fail with an error (default)
    #[default]
    Error,
    /// Add a numeric suffix to create a unique branch (e.g., feat/fix-bug-2)
    Suffix,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchConfig {
    #[serde(default = "default_components")]
    pub components: Vec<String>,
    #[serde(default = "default_branch_type")]
    pub default_type: String,
    /// Behavior when branch already exists
    #[serde(default)]
    pub on_conflict: OnConflict,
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
            on_conflict: OnConflict::default(),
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

    fn load_config_from_path(path: &PathBuf) -> Result<Option<Config>, ConfigError> {
        if !path.exists() {
            return Ok(None);
        }

        let content = std::fs::read_to_string(path)?;
        let mut config: Config = toml::from_str(&content)?;
        config.config_dir = path.parent().map(|p| p.to_path_buf());
        Ok(Some(config))
    }

    fn load_user_config() -> Result<Option<Config>, ConfigError> {
        let Some(path) = Self::user_config_path() else {
            return Ok(None);
        };
        Self::load_config_from_path(&path)
    }

    fn load_repo_config() -> Result<Option<Config>, ConfigError> {
        let Some(path) = Self::repo_config_path() else {
            return Ok(None);
        };
        Self::load_config_from_path(&path)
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
                    on_conflict: if repo.branch.on_conflict == OnConflict::default() {
                        user.branch.on_conflict
                    } else {
                        repo.branch.on_conflict
                    },
                },
                tmux: TmuxConfig {
                    layout: repo.tmux.layout.or(user.tmux.layout),
                    layout_file: repo.tmux.layout_file.or(user.tmux.layout_file),
                    scrollback: repo.tmux.scrollback.or(user.tmux.scrollback),
                },
                worktree: WorktreeConfig {
                    default_target: if repo.worktree.default_target == default_worktree_target() {
                        user.worktree.default_target
                    } else {
                        repo.worktree.default_target
                    },
                    rules: if repo.worktree.rules.is_empty() {
                        user.worktree.rules
                    } else {
                        repo.worktree.rules
                    },
                    copy: WorktreeCopyConfig {
                        include: if repo.worktree.copy.include.is_empty() {
                            user.worktree.copy.include
                        } else {
                            repo.worktree.copy.include
                        },
                        exclude: if repo.worktree.copy.exclude.is_empty() {
                            user.worktree.copy.exclude
                        } else {
                            repo.worktree.copy.exclude
                        },
                    },
                },
                // PTY config: repo overrides user
                pty: PtyConfig {
                    backend: if repo.pty.backend == PtyBackendKind::default() {
                        user.pty.backend
                    } else {
                        repo.pty.backend
                    },
                },
                // Merge git config: user as base, repo overrides
                git: GitConfig {
                    options: {
                        let mut merged = user.git.options;
                        merged.extend(repo.git.options);
                        merged
                    },
                },
                // Terminal config: repo overrides user
                terminal: TerminalConfig {
                    focus: repo.terminal.focus.or(user.terminal.focus),
                },
                // Use repo's config_dir if available, otherwise user's
                config_dir: repo.config_dir.or(user.config_dir),
            },
        }
    }

    pub fn tmux(&self) -> &TmuxConfig {
        &self.tmux
    }
}

impl TryFrom<PathBuf> for Config {
    type Error = ConfigError;

    fn try_from(path: PathBuf) -> Result<Self, Self::Error> {
        let config_dir = path.parent().map(|p| p.to_path_buf());
        let file = std::fs::File::open(&path)?;
        let mut config = Self::from_reader(file)?;
        config.config_dir = config_dir;
        Ok(config)
    }
}

impl TryFrom<&std::path::Path> for Config {
    type Error = ConfigError;

    fn try_from(path: &std::path::Path) -> Result<Self, Self::Error> {
        let config_dir = path.parent().map(|p| p.to_path_buf());
        let file = std::fs::File::open(path)?;
        let mut config = Self::from_reader(file)?;
        config.config_dir = config_dir;
        Ok(config)
    }
}

fn dirs_path() -> Option<PathBuf> {
    std::env::var("XDG_CONFIG_HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| PathBuf::from(h).join(".config"))
        })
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
    }

    #[test]
    fn default_config_is_valid_toml() {
        toml::from_str::<Config>(DEFAULT_CONFIG)
            .expect("DEFAULT_CONFIG should be valid TOML that parses into Config");
    }

    #[test]
    fn test_parse_config() {
        let toml_str = r#"
[branch]
components = ["api", "ui", "core"]
default_type = "fix"
"#;
        let config: Config = toml::from_str(toml_str).unwrap();
        assert_eq!(config.branch.default_type, "fix");
        assert_eq!(config.branch.components, vec!["api", "ui", "core"]);
    }

    #[test]
    fn test_merge_configs() {
        let user = Config {
            branch: BranchConfig {
                components: vec!["api".to_string(), "ui".to_string()],
                default_type: "feat".to_string(),
                on_conflict: OnConflict::default(),
            },
            tmux: TmuxConfig::default(),
            worktree: WorktreeConfig::default(),
            git: GitConfig::default(),
            pty: PtyConfig::default(),
            terminal: TerminalConfig::default(),
            config_dir: None,
        };

        let repo = Config {
            branch: BranchConfig {
                components: vec!["backend".to_string()],
                default_type: "feat".to_string(),
                on_conflict: OnConflict::default(),
            },
            tmux: TmuxConfig::default(),
            worktree: WorktreeConfig::default(),
            git: GitConfig::default(),
            pty: PtyConfig::default(),
            terminal: TerminalConfig::default(),
            config_dir: None,
        };

        let merged = Config::merge(Some(user), Some(repo));
        assert_eq!(merged.branch.components, vec!["backend"]);
    }

    #[test]
    fn test_git_config_merge() {
        let mut options = HashMap::new();
        options.insert("core.hooksPath".to_string(), "/dev/null".to_string());
        options.insert("core.autocrlf".to_string(), "true".to_string());
        let config = GitConfig { options };

        let overrides = vec![
            ("core.autocrlf".to_string(), "false".to_string()),
            ("user.name".to_string(), "Test".to_string()),
        ];

        let merged = config.merge(&overrides);

        assert_eq!(
            merged.options.get("core.hooksPath"),
            Some(&"/dev/null".to_string())
        );
        assert_eq!(
            merged.options.get("core.autocrlf"),
            Some(&"false".to_string())
        );
        assert_eq!(merged.options.get("user.name"), Some(&"Test".to_string()));
    }

    #[test]
    fn test_parse_git_config() {
        let toml_str = r#"
[git]
"core.hooksPath" = "/dev/null"
"core.autocrlf" = "false"
"#;
        let config: Config = toml::from_str(toml_str).unwrap();
        assert_eq!(
            config.git.options.get("core.hooksPath"),
            Some(&"/dev/null".to_string())
        );
        assert_eq!(
            config.git.options.get("core.autocrlf"),
            Some(&"false".to_string())
        );
    }

    #[test]
    fn test_merge_git_configs() {
        let mut user_git = HashMap::new();
        user_git.insert("core.hooksPath".to_string(), "/user/hooks".to_string());
        user_git.insert("user.email".to_string(), "user@example.com".to_string());

        let mut repo_git = HashMap::new();
        repo_git.insert("core.hooksPath".to_string(), "/dev/null".to_string());

        let user = Config {
            git: GitConfig { options: user_git },
            ..Default::default()
        };

        let repo = Config {
            git: GitConfig { options: repo_git },
            ..Default::default()
        };

        let merged = Config::merge(Some(user), Some(repo));

        // Repo value should override user value
        assert_eq!(
            merged.git.options.get("core.hooksPath"),
            Some(&"/dev/null".to_string())
        );
        // User value should be preserved when not in repo
        assert_eq!(
            merged.git.options.get("user.email"),
            Some(&"user@example.com".to_string())
        );
    }

    #[test]
    fn test_git_config_to_args() {
        let mut options = HashMap::new();
        options.insert("core.hooksPath".to_string(), "/dev/null".to_string());
        let config = GitConfig { options };

        let args = config.to_args();

        assert_eq!(args.len(), 2);
        assert_eq!(args[0], "-c");
        assert_eq!(args[1], "core.hooksPath=/dev/null");
    }

    #[test]
    fn test_git_config_to_args_empty() {
        let config = GitConfig::default();
        let args = config.to_args();
        assert!(args.is_empty());
    }
}
