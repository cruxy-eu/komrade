//! `[journal]` in the user's `config.toml`. No repository's `.komrade.toml` is read for it.

use std::num::NonZeroU32;
use std::path::Path;

use komrade_journal::{JournalConfig, Keep, TailLimit};
use komrade_machine::prelude::*;
use serde::Deserialize;

use crate::cmd::config::user_config_text;
use crate::error::CmdError;

#[derive(Default, Deserialize)]
struct JournalSettings {
    /// How many entries the daemon holds.
    tail: Option<usize>,
    /// For how many days an entry is kept.
    keep_days: Option<u32>,
    /// How many entries are kept, whatever their age.
    keep_entries: Option<u32>,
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
    let default = Keep::default();
    let keep = Keep {
        days: one_or_more("keep_days", config.journal.keep_days, default.days)?,
        entries: one_or_more("keep_entries", config.journal.keep_entries, default.entries)?,
    };
    Ok(JournalConfig { tail, keep })
}

/// What the key `key` of `[journal]` says, or `default` when it is not there.
fn one_or_more(key: &str, said: Option<u32>, default: NonZeroU32) -> Result<NonZeroU32, CmdError> {
    let Some(said) = said else {
        return Ok(default);
    };
    let wrong = || {
        format!(
            "`journal.{key}` in the config is wrong: it is 1 at least, because the newest entry stays"
        )
    };
    Ok(NonZeroU32::new(said).ok_or_else(|| CmdError::failed(wrong()))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_setting_is_read_has_a_default_and_is_refused_when_nothing_or_too_much_is_held() {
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
        let kept = read("[journal]\nkeep_days = 7\nkeep_entries = 500\n").unwrap();
        assert_eq!((kept.keep.days.get(), kept.keep.entries.get()), (7, 500));
        for key in ["keep_days", "keep_entries"] {
            let error = read(&format!("[journal]\n{key} = 0\n")).unwrap_err();
            assert!(
                error.to_string().contains(&format!("`journal.{key}`")),
                "{error}"
            );
        }
        let error = read("[journal]\ntail = -1\n").unwrap_err();
        assert!(error.to_string().contains("`[journal]`"), "{error}");
    }
}
