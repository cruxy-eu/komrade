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
//! overview = "in-place-of-the-code"
//! zoom = 110
//!
//! [terminal]
//! zoom = 125
//!
//! [start]
//! first_session = "claude"
//! model = "largest"
//! first_message = "nothing"
//! command = "npm run dev"
//! ```
//!
//! A line that is missing has its default, so a file of an earlier build reads, and so has one whose value is none of its
//! setting: the other lines stay as they are. A file with no version is of a build that
//! wrote every line when I changed one, and in which "Changed in" started on the last week: that value was not chosen in it.

use exn::ResultExt;
use komrade_hq_change::{ChangeOptions, DiffScope, FileTree, OpensOn, OverviewLayout};
use komrade_hq_inbox::{ChangedIn, DisplayOptions, Show};
use komrade_hq_shell::{UnreadCounts, Zoom, ZoomError};
use komrade_hq_start::{FirstSession, Model, StartPreferences, Told};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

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
    /// The text is no TOML.
    #[error("the settings of komrade HQ cannot be read")]
    Unreadable,
    /// The settings could not be written as text.
    #[error("the settings of komrade HQ cannot be written")]
    Unwritable,
}

impl Settings {
    /// The settings that `text`, the content of `hq.toml`, holds. One whose value is none of its own has its default.
    ///
    /// # Errors
    ///
    /// [`SettingsError::Unreadable`] when the text is no TOML.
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
                opens_on: match kept.change.open_on {
                    KeptOpenOn::SinceMyLastLook => OpensOn::SinceMyLastLook,
                    KeptOpenOn::AllFiles => OpensOn::AllFiles,
                    KeptOpenOn::Overview => OpensOn::Overview,
                },
                overview: match kept.change.overview {
                    KeptOverview::OverTheCode => OverviewLayout::OverTheCode,
                    KeptOverview::InPlaceOfTheCode => OverviewLayout::InPlaceOfTheCode,
                },
                zoom: kept.change.zoom.into(),
            },
            terminal_zoom: kept.terminal.zoom.into(),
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
                open_on: match self.change.opens_on {
                    OpensOn::SinceMyLastLook => KeptOpenOn::SinceMyLastLook,
                    OpensOn::AllFiles => KeptOpenOn::AllFiles,
                    OpensOn::Overview => KeptOpenOn::Overview,
                },
                overview: match self.change.overview {
                    OverviewLayout::OverTheCode => KeptOverview::OverTheCode,
                    OverviewLayout::InPlaceOfTheCode => KeptOverview::InPlaceOfTheCode,
                },
                zoom: self.change.zoom.into(),
            },
            terminal: KeptTerminal {
                zoom: self.terminal_zoom.into(),
            },
            start: KeptStart::from(&self.start),
        };
        toml::to_string(&kept).or_raise(|| SettingsError::Unwritable)
    }
}

/// A value of the file, or its default when it is none of its setting: one that is wrong takes no other one with it.
fn or_default<'de, D, T>(value: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + DeserializeOwned,
{
    let value = toml::Value::deserialize(value)?;
    Ok(value.try_into().unwrap_or_else(|error| {
        tracing::warn!("a setting has its default: {error}");
        T::default()
    }))
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// None in a file from before "Changed in" started on any time.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "or_default"
    )]
    version: Option<u32>,
    #[serde(deserialize_with = "or_default")]
    display: KeptDisplay,
    #[serde(deserialize_with = "or_default")]
    change: KeptChange,
    #[serde(deserialize_with = "or_default")]
    terminal: KeptTerminal,
    #[serde(deserialize_with = "or_default")]
    start: KeptStart,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct KeptDisplay {
    #[serde(deserialize_with = "or_default")]
    changed_in: KeptChangedIn,
    #[serde(deserialize_with = "or_default")]
    unread_counts: KeptUnreadCounts,
    #[serde(deserialize_with = "or_default")]
    show: KeptShow,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct KeptChange {
    #[serde(deserialize_with = "or_default")]
    file_tree: KeptFileTree,
    #[serde(deserialize_with = "or_default")]
    files: KeptFiles,
    /// What a change opens on.
    #[serde(deserialize_with = "or_default")]
    open_on: KeptOpenOn,
    /// Where the overview of a change opens.
    #[serde(deserialize_with = "or_default")]
    overview: KeptOverview,
    /// How large the code is.
    #[serde(deserialize_with = "or_default")]
    zoom: KeptZoom,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct KeptTerminal {
    /// How large the text is.
    #[serde(deserialize_with = "or_default")]
    zoom: KeptZoom,
}

/// A size of text, in percent of the size of the mockup.
#[derive(Default, Clone, Copy, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
struct KeptZoom(Zoom);

impl TryFrom<u16> for KeptZoom {
    type Error = ZoomError;

    fn try_from(percent: u16) -> Result<Self, Self::Error> {
        Zoom::try_from(percent).map(Self)
    }
}

impl From<KeptZoom> for u16 {
    fn from(KeptZoom(zoom): KeptZoom) -> Self {
        zoom.percent()
    }
}

impl From<Zoom> for KeptZoom {
    fn from(zoom: Zoom) -> Self {
        Self(zoom)
    }
}

impl From<KeptZoom> for Zoom {
    fn from(KeptZoom(zoom): KeptZoom) -> Self {
        zoom
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct KeptStart {
    #[serde(deserialize_with = "or_default")]
    first_session: KeptFirstSession,
    #[serde(deserialize_with = "or_default")]
    model: KeptModel,
    #[serde(deserialize_with = "or_default")]
    first_message: KeptTold,
    #[serde(
        skip_serializing_if = "String::is_empty",
        deserialize_with = "or_default"
    )]
    command: String,
}

impl From<KeptStart> for StartPreferences {
    fn from(kept: KeptStart) -> Self {
        Self {
            session: match kept.first_session {
                KeptFirstSession::Claude => FirstSession::Claude,
                KeptFirstSession::Shell => FirstSession::Shell,
                KeptFirstSession::None => FirstSession::None,
            },
            model: match kept.model {
                KeptModel::Default => Model::ItsDefault,
                KeptModel::Largest => Model::Largest,
                KeptModel::Fastest => Model::Fastest,
            },
            told: match kept.first_message {
                KeptTold::WhatItStartsFrom => Told::WhatItStartsFrom,
                KeptTold::Nothing => Told::Nothing,
            },
            command: kept.command,
        }
    }
}

impl From<&StartPreferences> for KeptStart {
    fn from(preferences: &StartPreferences) -> Self {
        Self {
            first_session: match preferences.session {
                FirstSession::Claude => KeptFirstSession::Claude,
                FirstSession::Shell => KeptFirstSession::Shell,
                FirstSession::None => KeptFirstSession::None,
            },
            model: match preferences.model {
                Model::ItsDefault => KeptModel::Default,
                Model::Largest => KeptModel::Largest,
                Model::Fastest => KeptModel::Fastest,
            },
            first_message: match preferences.told {
                Told::WhatItStartsFrom => KeptTold::WhatItStartsFrom,
                Told::Nothing => KeptTold::Nothing,
            },
            command: preferences.command.clone(),
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptFirstSession {
    #[default]
    Claude,
    Shell,
    None,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptModel {
    #[default]
    Default,
    Largest,
    Fastest,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptTold {
    #[default]
    WhatItStartsFrom,
    Nothing,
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

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptOpenOn {
    #[default]
    SinceMyLastLook,
    AllFiles,
    Overview,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptOverview {
    #[default]
    OverTheCode,
    InPlaceOfTheCode,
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
                opens_on: OpensOn::Overview,
                overview: OverviewLayout::InPlaceOfTheCode,
                zoom: Zoom::try_from(ZOOMED).unwrap(),
            },
            terminal_zoom: Zoom::try_from(90).unwrap(),
            start: StartPreferences {
                session: FirstSession::None,
                model: Model::Largest,
                told: Told::Nothing,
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
             [change]\nfile_tree = \"hidden\"\nfiles = \"all-files\"\nopen_on = \"overview\"\noverview = \"in-place-of-the-code\"\nzoom = 125\n\n\
             [terminal]\nzoom = 90\n\n\
             [start]\nfirst_session = \"none\"\nmodel = \"largest\"\nfirst_message = \"nothing\"\ncommand = \"npm run dev\"\n"
        );
        assert_eq!(Settings::read(&text).unwrap(), settings);
    }

    #[test]
    fn a_line_that_is_missing_has_its_default() {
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
    }

    #[test]
    fn a_line_that_holds_no_value_of_its_setting_has_its_default_and_the_others_stay() {
        let written = here_with_pull_requests().write().unwrap();
        let with = |line: &str, instead: &str| {
            assert!(written.contains(line), "{line}");
            Settings::read(&written.replace(line, instead)).unwrap()
        };

        let mut without_zoom = here_with_pull_requests();
        without_zoom.change.zoom = Zoom::default();
        assert_eq!(with("zoom = 125", "zoom = 105"), without_zoom);
        assert_eq!(with("zoom = 125", "zoom = \"large\""), without_zoom);

        let mut without_terminal_zoom = here_with_pull_requests();
        without_terminal_zoom.terminal_zoom = Zoom::default();
        assert_eq!(with("zoom = 90", "zoom = -90"), without_terminal_zoom);

        let mut without_counts = here_with_pull_requests();
        without_counts.display.unread_counts = UnreadCounts::default();
        assert_eq!(with("\"here\"", "\"somewhere\""), without_counts);

        let mut without_session = here_with_pull_requests();
        without_session.start.session = FirstSession::default();
        assert_eq!(with("\"none\"", "\"codex\""), without_session);
        let mut without_model = here_with_pull_requests();
        without_model.start.model = Model::default();
        assert_eq!(with("\"largest\"", "\"huge\""), without_model);
        let mut without_message = here_with_pull_requests();
        without_message.start.told = Told::default();
        assert_eq!(with("\"nothing\"", "\"all\""), without_message);
        let mut without_command = here_with_pull_requests();
        without_command.start.command = String::new();
        assert_eq!(with("\"npm run dev\"", "3"), without_command);

        let mut without_display = here_with_pull_requests();
        without_display.display = DisplayOptions::default();
        let no_table = "display = 3\n[other]";
        assert_eq!(with("[display]", no_table), without_display);

        let no_toml = Settings::read("[display");
        assert_eq!(no_toml.err().as_deref(), Some(&SettingsError::Unreadable));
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
