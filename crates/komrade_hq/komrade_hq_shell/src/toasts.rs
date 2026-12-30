//! What the window says for a while, in small cards over it: the toasts.
//!
//! A feature says one as an event, and the app hands it to the [`Shell`](crate::Shell), which knows how long it stays
//! and draws nothing.

use crate::shell::{SentBy, Timestamp};
use std::fmt;

/// How long a warning is shown, and how long it stays once the mouse left it.
pub const WARNING_SHOWN_FOR: chrono::TimeDelta = chrono::TimeDelta::seconds(10);

/// How many toasts are in sight at most. The older ones wait for room.
pub const TOASTS_IN_SIGHT: usize = 3;

/// What a toast is about, by a name that whoever says it chooses. A toast about the same takes the place of the one
/// before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastSubject(String);

impl ToastSubject {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }
}

/// How a toast looks, and how long it stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastTone {
    /// Something failed. It stays until I dismiss it.
    Failed,
    /// Something was done, but not all of it. It goes by itself after [`WARNING_SHOWN_FOR`], unless the mouse is on it.
    Warning,
    /// Something that I no longer looked at was done. It goes by itself as a warning does.
    Done,
}

/// The one button of a toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastButton {
    Copies(CopyButton),
    /// Goes to what the toast is about, which whoever said it knows.
    Shows {
        label: &'static str,
    },
}

impl ToastButton {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Copies(button) => button.label,
            Self::Shows { label } => label,
        }
    }
}

/// What I did with a toast that is not over with the toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asks {
    /// I took this one away, so I saw it.
    Seen(ToastSubject),
    Copy(String),
    Show(ToastSubject),
}

/// A button that copies a text. That can be what I wrote, so its `Debug` says only how long it is.
#[derive(Clone, PartialEq, Eq)]
pub struct CopyButton {
    pub label: &'static str,
    pub copies: String,
    pub what: Copied,
}

/// What a button copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    Command,
    /// What I wrote. Its beginning is shown over the button, so that I know what I copy.
    MyWords,
}

impl CopyButton {
    /// The line that is shown over it.
    pub fn over_it(&self) -> Option<&str> {
        match self.what {
            Copied::Command => None,
            Copied::MyWords => self.copies.lines().map(str::trim).find(|it| !it.is_empty()),
        }
    }
}

impl fmt::Debug for CopyButton {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CopyButton({}, {} bytes)", self.label, self.copies.len())
    }
}

/// Something the window says for a while.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub about: ToastSubject,
    pub tone: ToastTone,
    /// What happened, in one line.
    pub title: String,
    /// Why, below it.
    pub reason: String,
    pub button: Option<ToastButton>,
}

/// What names a toast while it is shown. One that takes the place of another has an ID of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToastId(u64);

impl ToastId {
    /// The ID as a number, for whoever draws it.
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

/// Something I did with a toast, by a key or with the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastCommand {
    /// Take it away.
    Dismiss,
    /// The mouse came on it: it stays while it is there.
    Hold,
    /// The mouse left it.
    Release,
    /// Press its button.
    Press,
}

impl ToastCommand {
    /// Who sends it. The mouse can lie where a toast comes.
    pub fn sent_by(&self) -> SentBy {
        match self {
            Self::Hold | Self::Release => SentBy::TheView,
            Self::Dismiss | Self::Press => SentBy::Me,
        }
    }
}

/// A toast that is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownToast {
    pub id: ToastId,
    pub toast: Toast,
    /// When it goes by itself, if it does.
    goes_at: Option<Timestamp>,
}

/// The toasts of a window, the oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Toasts {
    shown: Vec<ShownToast>,
    last: u64,
}

impl Toasts {
    pub(crate) fn say(&mut self, toast: Toast, now: Timestamp) {
        self.unsay(&toast.about);
        self.last += 1;
        let goes_at = goes_at(toast.tone, now);
        self.shown.push(ShownToast {
            id: ToastId(self.last),
            toast,
            goes_at,
        });
        self.release_the_hidden(now);
    }

    /// The mouse is on no toast that is out of sight, and nobody hears that it left: its time starts again.
    fn release_the_hidden(&mut self, now: Timestamp) {
        let hidden = self.shown.len().saturating_sub(TOASTS_IN_SIGHT);
        for shown in &mut self.shown[..hidden] {
            shown.goes_at = shown.goes_at.or_else(|| goes_at(shown.toast.tone, now));
        }
    }

    pub(crate) fn unsay(&mut self, about: &ToastSubject) {
        self.shown.retain(|shown| shown.toast.about != *about);
    }

    /// Lets go of the toasts whose time is over at `now`.
    pub(crate) fn pass(&mut self, now: Timestamp) {
        self.shown
            .retain(|shown| shown.goes_at.is_none_or(|goes_at| now < goes_at));
    }

    /// Does `command` with the toast `id`, and returns what is left to do. One that shows something is done then.
    pub(crate) fn run(
        &mut self,
        id: ToastId,
        command: ToastCommand,
        now: Timestamp,
    ) -> Option<Asks> {
        let at = self.shown.iter().position(|shown| shown.id == id)?;
        let shown = &mut self.shown[at];
        match command {
            ToastCommand::Dismiss => {
                return Some(Asks::Seen(self.shown.remove(at).toast.about));
            }
            ToastCommand::Hold => {
                shown.goes_at = None;
                self.release_the_hidden(now);
            }
            ToastCommand::Release => shown.goes_at = goes_at(shown.toast.tone, now),
            ToastCommand::Press => match &shown.toast.button {
                None => {}
                Some(ToastButton::Copies(button)) => {
                    return Some(Asks::Copy(button.copies.clone()));
                }
                Some(ToastButton::Shows { .. }) => {
                    return Some(Asks::Show(self.shown.remove(at).toast.about));
                }
            },
        }
        None
    }

    /// The ones in sight, the newest last.
    pub(crate) fn in_sight(&self) -> &[ShownToast] {
        &self.shown[self.shown.len().saturating_sub(TOASTS_IN_SIGHT)..]
    }

    /// When the next one goes by itself.
    pub(crate) fn next_goes_at(&self) -> Option<Timestamp> {
        self.shown.iter().filter_map(|shown| shown.goes_at).min()
    }
}

fn goes_at(tone: ToastTone, now: Timestamp) -> Option<Timestamp> {
    match tone {
        ToastTone::Failed => None,
        ToastTone::Warning | ToastTone::Done => Some(now + WARNING_SHOWN_FOR),
    }
}
