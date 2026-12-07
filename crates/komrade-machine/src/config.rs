use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use komrade_dirs::{KomradeDirs, RepoDir};
use komrade_git::GitRepoUrl;
use komrade_pty::PtyColor;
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

# Projects: the directories that group the machine's worktrees, by name.
# `*` matches one directory level, so "~/git/work/*" keeps picking up new
# directories, each a project named after its own directory: "work/api".
# A match that is itself a worktree is not a project.
# The name is shown instead of the path; aliases are found by search too.
# Read from the user config only.
# [projects.gmq]
# paths = ["~/git/gaslightmq"]
# aliases = ["gaslightmq"]
# # When the project is one repository, its name and aliases are codes for
# # it, as in "gmq#12"; the daemon writes them to
# # ~/.local/state/komrade/repo-codes.
# repo = "https://github.com/cruxy/gaslightmq"
# # The colour of the project's tmux sessions: a name such as "teal",
# # "colour33" or #2aa198 (quoted). komrade sets it as the session option
# # @komrade_color, for status-style and the like in your tmux.conf to read
# # as #{@komrade_color}.
# color = "teal"
#
# [projects.work]
# paths = ["~/git/work", "~/git/work/*"]

[daemon]
# How long after the last read of the overview the daemon goes idle.
# Read from the user config only.
# idle_after = "15m"

# The relay other machines find this one through.
# Machines that pair should use the same one.
# Without one the daemon stays local: it connects to no machine and none
# connects to it.
# relay_url = "https://relay.example.com"

[picker]
# How many of the sessions and worktrees opened last `komrade session pick`
# lists on top. 0 lists none.
# Read from the user config only.
# recent = 5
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
    /// Terminal configuration
    #[serde(default)]
    pub terminal: TerminalConfig,
    /// Where the machine's worktrees live. User config only.
    #[serde(default)]
    pub projects: ProjectsConfig,
    /// How the daemon behaves. User config only.
    #[serde(default)]
    pub daemon: DaemonConfig,
    /// How `komrade session pick` lists things. User config only.
    #[serde(default)]
    pub picker: PickerConfig,
    /// Directory where the config file was loaded from (not serialized)
    #[serde(skip)]
    pub config_dir: Option<PathBuf>,
}

/// The projects grouping the machine's worktrees across repositories, by
/// name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(transparent)]
pub struct ProjectsConfig(pub BTreeMap<String, ProjectConfig>);

/// A project: directories grouping worktrees, under one name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ProjectConfig {
    /// Directory patterns, `~/...` or absolute. `*` matches within one
    /// directory level. Every matching directory is a project, unless it
    /// is itself a worktree.
    pub paths: Vec<String>,
    /// More names the project is found by.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// The project's repository on a forge, when the project is one
    /// repository. Its name and aliases are then codes for it, as in
    /// `kp#12`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<GitRepoUrl>,
    /// The colour the project's tmux sessions say they are shown in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<PtyColor>,
}

/// How the daemon behaves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonConfig {
    /// How long after the last read of the overview the daemon goes idle
    /// and stops refreshing it, such as `15m`, `90s` or `1h 30m`.
    #[serde(default = "DaemonConfig::default_idle_after", with = "humantime_serde")]
    pub idle_after: Duration,

    /// The relay other machines find this one through. Machines that pair
    /// should use the same one. Without one the daemon stays local: it
    /// connects to no machine and none connects to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_url: Option<String>,
}

impl DaemonConfig {
    fn default_idle_after() -> Duration {
        Duration::from_secs(15 * 60)
    }
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            idle_after: Self::default_idle_after(),
            relay_url: None,
        }
    }
}

/// How `komrade session pick` lists things.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PickerConfig {
    /// How many of the sessions, worktrees and tmux sessions opened last
    /// are listed on top. `0` lists none.
    #[serde(default = "PickerConfig::default_recent")]
    pub recent: usize,
}

impl PickerConfig {
    fn default_recent() -> usize {
        5
    }
}

impl Default for PickerConfig {
    fn default() -> Self {
        Self {
            recent: Self::default_recent(),
        }
    }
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
    /// The user config (in `dirs`) merged with the repository's (in `repo`),
    /// the repository's winning; defaults where neither exists.
    pub fn load(dirs: &KomradeDirs, repo: &RepoDir) -> Result<Self, ConfigError> {
        let user_config = Self::load_config_from_path(&dirs.config_file())?;
        let repo_config = Self::load_config_from_path(&repo.config_file())?;
        Ok(Self::merge(user_config, repo_config))
    }

    pub fn from_reader(reader: impl Read) -> Result<Self, ConfigError> {
        let mut content = String::new();
        std::io::BufReader::new(reader).read_to_string(&mut content)?;
        let config: Config = toml::from_str(&content)?;
        Ok(config)
    }

    fn load_config_from_path(path: &Path) -> Result<Option<Config>, ConfigError> {
        if !path.exists() {
            return Ok(None);
        }

        let content = std::fs::read_to_string(path)?;
        let mut config: Config = toml::from_str(&content)?;
        config.config_dir = path.parent().map(|p| p.to_path_buf());
        Ok(Some(config))
    }

    fn merge(user: Option<Config>, repo: Option<Config>) -> Config {
        match (user, repo) {
            (None, None) => Config::default(),
            (Some(user), None) => user,
            (None, Some(repo)) => Config {
                projects: ProjectsConfig::default(),
                daemon: DaemonConfig::default(),
                picker: PickerConfig::default(),
                ..repo
            },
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
                projects: user.projects,
                daemon: user.daemon,
                picker: user.picker,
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
            terminal: TerminalConfig::default(),
            projects: ProjectsConfig::default(),
            daemon: DaemonConfig::default(),
            picker: PickerConfig::default(),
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
            terminal: TerminalConfig::default(),
            projects: ProjectsConfig::default(),
            daemon: DaemonConfig::default(),
            picker: PickerConfig::default(),
            config_dir: None,
        };

        let merged = Config::merge(Some(user), Some(repo));
        assert_eq!(merged.branch.components, vec!["backend"]);
    }

    #[test]
    fn projects_parse_by_name_with_their_patterns_and_aliases() {
        let toml_str = r#"
[projects.kp]
paths = ["~/git/cymo/kp", "~/git/cymo/kp/*"]
aliases = ["kannika-platform"]

[projects.code]
paths = ["/srv/code/*"]
"#;
        let config: Config = toml::from_str(toml_str).unwrap();
        assert_eq!(
            config.projects.0["kp"],
            ProjectConfig {
                paths: vec!["~/git/cymo/kp".to_string(), "~/git/cymo/kp/*".to_string()],
                aliases: vec!["kannika-platform".to_string()],
                repo: None,
                color: None,
            }
        );
        assert_eq!(config.projects.0["code"].paths, vec!["/srv/code/*"]);
        assert!(config.projects.0["code"].aliases.is_empty());
    }

    #[test]
    fn a_project_may_have_a_colour_tmux_reads() {
        let config: Config = toml::from_str(
            "[projects.gmq]\npaths = [\"~/git/gmq\"]\ncolor = \"#2aa198\"\n\n[projects.kp]\npaths = [\"~/git/kp\"]\n",
        )
        .unwrap();

        assert_eq!(
            config.projects.0["gmq"].color,
            Some("#2aa198".parse().unwrap())
        );
        assert_eq!(config.projects.0["kp"].color, None);
        assert!(
            toml::from_str::<Config>(
                "[projects.gmq]\npaths = [\"~/git/gmq\"]\ncolor = \"#{session_name}\"\n"
            )
            .is_err()
        );
    }

    #[test]
    fn projects_come_from_the_user_config_only() {
        let projects = |pattern: &str| {
            ProjectsConfig(BTreeMap::from([(
                "code".to_string(),
                ProjectConfig {
                    paths: vec![pattern.to_string()],
                    aliases: Vec::new(),
                    repo: None,
                    color: None,
                },
            )]))
        };
        let user = Config {
            projects: projects("~/git"),
            ..Default::default()
        };
        let repo = Config {
            projects: projects("/elsewhere"),
            ..Default::default()
        };

        let merged = Config::merge(Some(user), Some(repo.clone()));
        assert_eq!(merged.projects, projects("~/git"));

        let repo_only = Config::merge(None, Some(repo));
        assert_eq!(repo_only.projects, ProjectsConfig::default());
    }

    #[test]
    fn the_daemon_goes_idle_after_fifteen_minutes_unless_configured() {
        let default: Config = toml::from_str("").unwrap();
        let empty: Config = toml::from_str("[daemon]\n").unwrap();
        let configured: Config = toml::from_str("[daemon]\nidle_after = \"1h 30m\"\n").unwrap();

        assert_eq!(default.daemon.idle_after, Duration::from_secs(900));
        assert_eq!(empty.daemon.idle_after, Duration::from_secs(900));
        assert_eq!(configured.daemon.idle_after, Duration::from_secs(5400));
        assert!(toml::from_str::<Config>("[daemon]\nidle_after = \"soon\"\n").is_err());
    }

    #[test]
    fn the_daemon_config_comes_from_the_user_config_only() {
        let idle_after = |secs| DaemonConfig {
            idle_after: Duration::from_secs(secs),
            ..DaemonConfig::default()
        };
        let user = Config {
            daemon: idle_after(60),
            ..Default::default()
        };
        let repo = Config {
            daemon: idle_after(5),
            ..Default::default()
        };

        let merged = Config::merge(Some(user), Some(repo.clone()));
        assert_eq!(merged.daemon, idle_after(60));

        let repo_only = Config::merge(None, Some(repo));
        assert_eq!(repo_only.daemon, DaemonConfig::default());
    }

    #[test]
    fn the_daemon_has_no_relay_unless_configured() {
        let default: Config = toml::from_str("").unwrap();
        let configured: Config =
            toml::from_str("[daemon]\nrelay_url = \"https://relay.example\"\n").unwrap();

        assert_eq!(default.daemon.relay_url, None);
        assert_eq!(
            configured.daemon.relay_url.as_deref(),
            Some("https://relay.example")
        );
        assert_eq!(configured.daemon.idle_after, Duration::from_secs(900));
    }

    #[test]
    fn the_picker_lists_five_recently_opened_unless_configured() {
        let default: Config = toml::from_str("").unwrap();
        let configured: Config = toml::from_str("[picker]\nrecent = 0\n").unwrap();

        assert_eq!(default.picker.recent, 5);
        assert_eq!(configured.picker.recent, 0);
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
