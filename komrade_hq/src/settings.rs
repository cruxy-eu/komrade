//! The settings of the app, as it keeps them in `hq.toml`: what it reads at its start, and what it writes when one
//! changes. The file is the app's own: review knows none of it.
//!
//! ```toml
//! [display]
//! changed_in = "last-month"
//! unread_counts = "here"
//! show = "with-pull-request"
//! ```
//!
//! A line that is missing has its default, so a file of an earlier build reads.

use exn::ResultExt;
use komrade_hq_inbox::{ChangedIn, DisplayOptions, Show};
use komrade_hq_shell::UnreadCounts;
use serde::{Deserialize, Serialize};

/// Every setting of the app that it keeps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Settings {
    /// The lines of Display options.
    pub display: DisplayOptions,
}

/// Why the settings were not read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    /// The text is no settings that this build reads.
    #[error("the settings of komrade HQ cannot be read")]
    Unreadable,
    /// The settings could not be written as text.
    #[error("the settings of komrade HQ cannot be written")]
    Unwritable,
}

impl Settings {
    /// The settings that `text`, the content of `hq.toml`, holds.
    ///
    /// # Errors
    ///
    /// [`SettingsError::Unreadable`] when the text is no TOML, or a line holds no value of its setting.
    pub fn read(text: &str) -> exn::Result<Self, SettingsError> {
        let kept: Kept = toml::from_str(text).or_raise(|| SettingsError::Unreadable)?;
        Ok(Self {
            display: DisplayOptions {
                changed_in: match kept.display.changed_in {
                    KeptChangedIn::LastDay => ChangedIn::LastDay,
                    KeptChangedIn::LastWeek => ChangedIn::LastWeek,
                    KeptChangedIn::LastMonth => ChangedIn::LastMonth,
                    KeptChangedIn::AnyTime => ChangedIn::AnyTime,
                },
                unread_counts: match kept.display.unread_counts {
                    KeptUnreadCounts::Pushed => UnreadCounts::Pushed,
                    KeptUnreadCounts::Here => UnreadCounts::Here,
                },
                show: match kept.display.show {
                    KeptShow::Everything => Show::Everything,
                    KeptShow::WithPullRequest => Show::WithPullRequest,
                },
            },
        })
    }

    /// The settings as the text of `hq.toml`.
    ///
    /// # Errors
    ///
    /// [`SettingsError::Unwritable`] when they cannot be written as TOML.
    pub fn write(&self) -> exn::Result<String, SettingsError> {
        let kept = Kept {
            display: KeptDisplay {
                changed_in: match self.display.changed_in {
                    ChangedIn::LastDay => KeptChangedIn::LastDay,
                    ChangedIn::LastWeek => KeptChangedIn::LastWeek,
                    ChangedIn::LastMonth => KeptChangedIn::LastMonth,
                    ChangedIn::AnyTime => KeptChangedIn::AnyTime,
                },
                unread_counts: match self.display.unread_counts {
                    UnreadCounts::Pushed => KeptUnreadCounts::Pushed,
                    UnreadCounts::Here => KeptUnreadCounts::Here,
                },
                show: match self.display.show {
                    Show::Everything => KeptShow::Everything,
                    Show::WithPullRequest => KeptShow::WithPullRequest,
                },
            },
        };
        toml::to_string(&kept).or_raise(|| SettingsError::Unwritable)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    display: KeptDisplay,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct KeptDisplay {
    changed_in: KeptChangedIn,
    unread_counts: KeptUnreadCounts,
    show: KeptShow,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptChangedIn {
    LastDay,
    #[default]
    LastWeek,
    LastMonth,
    AnyTime,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptUnreadCounts {
    #[default]
    Pushed,
    Here,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptShow {
    #[default]
    Everything,
    WithPullRequest,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here_with_pull_requests() -> Settings {
        Settings {
            display: DisplayOptions {
                changed_in: ChangedIn::LastMonth,
                unread_counts: UnreadCounts::Here,
                show: Show::WithPullRequest,
            },
        }
    }

    #[test]
    fn the_settings_are_written_as_toml_and_read_back() {
        let settings = here_with_pull_requests();

        let text = settings.write().unwrap();

        assert_eq!(
            text,
            "[display]\nchanged_in = \"last-month\"\nunread_counts = \"here\"\nshow = \"with-pull-request\"\n"
        );
        assert_eq!(Settings::read(&text).unwrap(), settings);
    }

    #[test]
    fn a_line_that_is_missing_has_its_default_and_one_that_holds_no_value_is_refused() {
        assert_eq!(Settings::read("").unwrap(), Settings::default());
        assert_eq!(
            Settings::read("[display]\nshow = \"with-pull-request\"\n")
                .unwrap()
                .display
                .unread_counts,
            UnreadCounts::Pushed
        );
        let refused = Settings::read("[display]\nunread_counts = \"somewhere\"\n");
        assert_eq!(refused.err().as_deref(), Some(&SettingsError::Unreadable));
    }
}
