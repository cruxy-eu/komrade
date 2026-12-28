//! The settings of the app, as it keeps them in `hq.toml`: what it reads at its start, and what it writes when one
//! changes. The file is the app's own: review knows none of it.
//!
//! ```toml
//! version = 2
//!
//! [display]
//! changed_in = "last-month"
//! unread_counts = "here"
//! show = "with-pull-request"
//!
//! [change]
//! file_tree = "hidden"
//! files = "all-files"
//! zoom = 110
//!
//! [terminal]
//! zoom = 125
//!
//! [start]
//! first_session = "command"
//! command = "npm run dev"
//! ```
//!
//! A line that is missing has its default, so a file of an earlier build reads. A file with no version is of a build that
//! wrote every line when I changed one, and in which "Changed in" started on the last week: that value was not chosen in it.

use exn::ResultExt;
use komrade_hq_change::{ChangeOptions, DiffScope, FileTree};
use komrade_hq_inbox::{ChangedIn, DisplayOptions, Show};
use komrade_hq_shell::{UnreadCounts, Zoom};
use komrade_hq_start::{FirstSession, StartPreferences};
use serde::{Deserialize, Serialize};

/// The version of the file that this build writes.
const VERSION: u32 = 2;

/// Every setting of the app that it keeps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// The lines of Display options.
    pub display: DisplayOptions,
    /// How the files of a change are shown: with the file tree or without, one file or every file.
    pub change: ChangeOptions,
    /// How large the text of the terminals is.
    pub terminal_zoom: Zoom,
    /// What the dialog that starts work starts with: what I chose for the last workspace that I made.
    pub start: StartPreferences,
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
        let mut kept: Kept = toml::from_str(text).or_raise(|| SettingsError::Unreadable)?;
        if kept.version.is_none() && kept.display.changed_in == KeptChangedIn::LastWeek {
            kept.display.changed_in = KeptChangedIn::default();
        }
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
            change: ChangeOptions {
                file_tree: match kept.change.file_tree {
                    KeptFileTree::Shown => FileTree::Shown,
                    KeptFileTree::Hidden => FileTree::Hidden,
                },
                scope: match kept.change.files {
                    KeptFiles::OneFile => DiffScope::OneFile,
                    KeptFiles::AllFiles => DiffScope::AllFiles,
                },
                zoom: Zoom::try_from(kept.change.zoom).or_raise(|| SettingsError::Unreadable)?,
            },
            terminal_zoom: Zoom::try_from(kept.terminal.zoom)
                .or_raise(|| SettingsError::Unreadable)?,
            start: kept.start.into(),
        })
    }

    /// The settings as the text of `hq.toml`.
    ///
    /// # Errors
    ///
    /// [`SettingsError::Unwritable`] when they cannot be written as TOML.
    pub fn write(&self) -> exn::Result<String, SettingsError> {
        let kept = Kept {
            version: Some(VERSION),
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
            change: KeptChange {
                file_tree: match self.change.file_tree {
                    FileTree::Shown => KeptFileTree::Shown,
                    FileTree::Hidden => KeptFileTree::Hidden,
                },
                files: match self.change.scope {
                    DiffScope::OneFile => KeptFiles::OneFile,
                    DiffScope::AllFiles => KeptFiles::AllFiles,
                },
                zoom: self.change.zoom.percent(),
            },
            terminal: KeptTerminal {
                zoom: self.terminal_zoom.percent(),
            },
            start: KeptStart::from(&self.start),
        };
        toml::to_string(&kept).or_raise(|| SettingsError::Unwritable)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// None in a file from before "Changed in" started on any time.
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<u32>,
    display: KeptDisplay,
    change: KeptChange,
    terminal: KeptTerminal,
    start: KeptStart,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct KeptDisplay {
    changed_in: KeptChangedIn,
    unread_counts: KeptUnreadCounts,
    show: KeptShow,
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct KeptChange {
    file_tree: KeptFileTree,
    files: KeptFiles,
    /// How large the code is, in percent of the size of the mockup.
    zoom: u16,
}

impl Default for KeptChange {
    fn default() -> Self {
        Self {
            file_tree: KeptFileTree::default(),
            files: KeptFiles::default(),
            zoom: Zoom::ACTUAL.percent(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct KeptTerminal {
    /// How large the text is, in percent of the size of the mockup.
    zoom: u16,
}

impl Default for KeptTerminal {
    fn default() -> Self {
        Self {
            zoom: Zoom::ACTUAL.percent(),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct KeptStart {
    first_session: KeptFirstSession,
    #[serde(skip_serializing_if = "String::is_empty")]
    command: String,
}

impl From<KeptStart> for StartPreferences {
    fn from(kept: KeptStart) -> Self {
        Self {
            session: match kept.first_session {
                KeptFirstSession::Shell => FirstSession::Shell,
                KeptFirstSession::Command => FirstSession::Command,
                KeptFirstSession::None => FirstSession::None,
            },
            command: kept.command,
        }
    }
}

impl From<&StartPreferences> for KeptStart {
    fn from(preferences: &StartPreferences) -> Self {
        Self {
            first_session: match preferences.session {
                FirstSession::Shell => KeptFirstSession::Shell,
                FirstSession::Command => KeptFirstSession::Command,
                FirstSession::None => KeptFirstSession::None,
            },
            command: preferences.command.clone(),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptFirstSession {
    #[default]
    Shell,
    Command,
    None,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptFileTree {
    #[default]
    Shown,
    Hidden,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptFiles {
    #[default]
    OneFile,
    AllFiles,
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptChangedIn {
    LastDay,
    LastWeek,
    LastMonth,
    #[default]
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
            change: ChangeOptions {
                file_tree: FileTree::Hidden,
                scope: DiffScope::AllFiles,
                zoom: Zoom::try_from(ZOOMED).unwrap(),
            },
            terminal_zoom: Zoom::try_from(90).unwrap(),
            start: StartPreferences {
                session: FirstSession::None,
                command: "npm run dev".to_owned(),
            },
        }
    }

    /// A size of the code that is not the one it starts at.
    const ZOOMED: u16 = 125;

    #[test]
    fn the_settings_are_written_as_toml_and_read_back() {
        let settings = here_with_pull_requests();

        let text = settings.write().unwrap();

        assert_eq!(
            text,
            "version = 2\n\n[display]\nchanged_in = \"last-month\"\nunread_counts = \"here\"\nshow = \"with-pull-request\"\n\n\
             [change]\nfile_tree = \"hidden\"\nfiles = \"all-files\"\nzoom = 125\n\n\
             [terminal]\nzoom = 90\n\n\
             [start]\nfirst_session = \"none\"\ncommand = \"npm run dev\"\n"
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
        assert_eq!(
            Settings::read("[display]\nshow = \"with-pull-request\"\n")
                .unwrap()
                .change,
            ChangeOptions::default(),
            "a file of an earlier build shows the files as they start"
        );
        let no_size = Settings::read("[change]\nzoom = 105\n");
        assert_eq!(no_size.err().as_deref(), Some(&SettingsError::Unreadable));
        let no_size = Settings::read("[terminal]\nzoom = 105\n");
        assert_eq!(no_size.err().as_deref(), Some(&SettingsError::Unreadable));
        let refused = Settings::read("[display]\nunread_counts = \"somewhere\"\n");
        assert_eq!(refused.err().as_deref(), Some(&SettingsError::Unreadable));
    }

    #[test]
    fn the_last_week_in_a_file_with_no_version_was_not_chosen_and_in_a_later_one_it_was() {
        let before = |changed_in: &str| {
            let text =
                format!("[display]\nchanged_in = \"{changed_in}\"\nunread_counts = \"here\"\n");
            Settings::read(&text).unwrap().display
        };
        assert_eq!(before("last-week").changed_in, ChangedIn::AnyTime);
        assert_eq!(before("last-week").unread_counts, UnreadCounts::Here);
        assert_eq!(before("last-day").changed_in, ChangedIn::LastDay);

        let mut chosen = Settings::default();
        chosen.display.changed_in = ChangedIn::LastWeek;
        let kept = chosen.write().unwrap();
        assert_eq!(Settings::read(&kept).unwrap(), chosen);
    }
}
