use crate::config::{Config, ConfigError};
use komrade_dirs::{KomradeDirs, RepoDir};
use std::path::PathBuf;

/// Resolves and loads config.
pub struct ConfigResolver;

impl ConfigResolver {
    /// Load config with resolution logic:
    /// 1. CLI --config flag (if provided)
    /// 2. `.komrade.toml` in `repo`
    /// 3. the user's `config.toml` in `dirs` (user defaults)
    #[tracing::instrument(skip_all)]
    pub fn load(
        config_path: Option<PathBuf>,
        dirs: &KomradeDirs,
        repo: &RepoDir,
    ) -> Result<Config, ConfigError> {
        if let Some(path) = config_path {
            return Config::try_from(path);
        }
        Config::load(dirs, repo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_load_from_explicit_path() {
        let dir = tempdir().unwrap();
        let config_path = dir.path().join("test.toml");
        std::fs::write(
            &config_path,
            r#"
[branch]
default_type = "fix"
"#,
        )
        .unwrap();

        let config = ConfigResolver::load(
            Some(config_path),
            &KomradeDirs::at(dir.path()),
            &RepoDir::new(dir.path()),
        )
        .unwrap();
        assert_eq!(config.branch.default_type, "fix");
    }

    #[test]
    fn test_load_returns_default_when_no_config() {
        let dir = tempdir().unwrap();
        let config = ConfigResolver::load(
            None,
            &KomradeDirs::at(dir.path()),
            &RepoDir::new(dir.path()),
        )
        .unwrap();
        assert_eq!(config.branch.default_type, "feat");
    }
}
