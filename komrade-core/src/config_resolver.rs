use crate::config::{Config, ConfigError};
use std::path::PathBuf;

/// Resolves and loads config.
pub struct ConfigResolver;

impl ConfigResolver {
    /// Load config with resolution logic:
    /// 1. CLI --config flag (if provided)
    /// 2. .komrade.toml in current directory
    /// 3. ~/.config/komrade/config.toml (user defaults)
    #[tracing::instrument(skip_all)]
    pub fn load(config_path: Option<PathBuf>) -> Result<Config, ConfigError> {
        if let Some(path) = config_path {
            return Config::try_from(path);
        }
        Config::load()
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

        let config = ConfigResolver::load(Some(config_path)).unwrap();
        assert_eq!(config.branch.default_type, "fix");
    }

    #[test]
    fn test_load_returns_default_when_no_config() {
        let config = ConfigResolver::load(None).unwrap();
        assert_eq!(config.branch.default_type, "feat");
    }
}
