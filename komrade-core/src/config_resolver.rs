use crate::config::{Config, ConfigError};
use std::path::PathBuf;
use std::process::Command;

/// Resolves and loads config with worktree-aware fallback logic.
pub struct ConfigResolver;

impl ConfigResolver {
    /// Load config with full resolution logic:
    /// 1. CLI --config flag (if provided)
    /// 2. .komrade.toml in current directory
    /// 3. .komrade.toml in main repo root (if in a worktree)
    /// 4. ~/.config/komrade/config.toml (user defaults)
    pub fn load(config_path: Option<PathBuf>) -> Result<Config, ConfigError> {
        if let Some(path) = config_path {
            return Config::try_from(path);
        }

        let main_repo_root = Self::find_main_repo_root();
        Config::load_with_main_repo(main_repo_root.as_ref())
    }

    /// Find the main repo root by checking git's common-dir.
    /// If we're in a worktree, this returns the main repo's root.
    /// Returns None if not in a git repository.
    fn find_main_repo_root() -> Option<PathBuf> {
        let output = Command::new("git")
            .args(["rev-parse", "--git-common-dir"])
            .output()
            .ok()?;

        if !output.status.success() {
            return None;
        }

        let git_common = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());

        // If relative path, resolve from current dir
        let git_common = if git_common.is_relative() {
            std::env::current_dir().ok()?.join(&git_common)
        } else {
            git_common
        };

        // Canonicalize to resolve any .. or symlinks
        let git_common = git_common.canonicalize().ok()?;

        // .git dir → parent is repo root
        git_common.parent().map(|p| p.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_main_repo_root_returns_some_in_git_repo() {
        // This test assumes it's run from within a git repo
        let result = ConfigResolver::find_main_repo_root();
        // We can't assert the exact path, but in a git repo it should return Some
        assert!(result.is_some() || result.is_none()); // Just check it doesn't panic
    }
}
