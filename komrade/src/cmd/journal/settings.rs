//! `[journal]` in the user's `config.toml`. No repository's `.komrade.toml` is read for it.

use std::path::Path;

use komrade_journal::{JournalConfig, TailLimit};
use komrade_machine::prelude::*;
use serde::Deserialize;

use crate::cmd::CmdError;
use crate::cmd::config::user_config_text;

#[derive(Default, Deserialize)]
struct JournalSettings {
    /// How many entries the daemon holds.
    tail: Option<usize>,
}

/// What the file at `config_file` says of the journal. A file that is not there, or has no `[journal]`, has the defaults.
pub fn journal_config(config_file: &Path) -> Result<JournalConfig, CmdError> {
    #[derive(Default, Deserialize)]
    struct UserConfig {
        #[serde(default)]
        journal: JournalSettings,
    }
    let config: UserConfig = toml::from_str(&user_config_text(config_file)?)
        .or_raise(|| CmdError::failed("`[journal]` in the config cannot be read"))?;
    let tail = match config.journal.tail {
        None => TailLimit::default(),
        Some(entries) => TailLimit::new(entries).map_err(|error| {
            CmdError::failed(format!("`journal.tail` in the config is wrong: {error}"))
        })?,
    };
    Ok(JournalConfig { tail })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tail_is_read_has_a_default_and_is_refused_when_nothing_or_too_much_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let config_file = dir.path().join("config.toml");
        let read = |text: &str| {
            std::fs::write(&config_file, text).unwrap();
            journal_config(&config_file)
        };

        assert_eq!(
            journal_config(&config_file).unwrap(),
            JournalConfig::default()
        );
        assert_eq!(
            read("[review]\npull_request_limit = 50\n").unwrap(),
            JournalConfig::default()
        );
        assert_eq!(read("[journal]\ntail = 50\n").unwrap().tail.get(), 50);
        for wrong in ["0", "20001"] {
            let error = read(&format!("[journal]\ntail = {wrong}\n")).unwrap_err();
            assert!(error.to_string().contains("`journal.tail`"), "{error}");
        }
        let error = read("[journal]\ntail = -1\n").unwrap_err();
        assert!(error.to_string().contains("`[journal]`"), "{error}");
    }
}
