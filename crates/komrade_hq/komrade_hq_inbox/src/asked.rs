//! What a refresh asks, by what the sources of the inbox say of themselves.

use komrade_hq_shell::words::ASKED_AFTER_THE_WAIT;
use komrade_hq_shell::{Timestamp, Toast, ToastSubject, ToastTone};
use komrade_review_api::{ForgeError, Source, SourceStatus};

/// What names GitHub among the sources.
pub(crate) const GITHUB: &str = "github.com";

/// Whom a refresh asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// GitHub, whoever else is asked with it: it is the one that takes a while.
    GitHub,
    /// Other sources alone.
    Others,
}

/// Whom a refresh at `now` asks of `sources`, or nothing when it asks none.
pub(crate) fn asked(sources: &[Source], now: Timestamp) -> Option<Asked> {
    let mut asked = sources.iter().filter(|source| is_asked(source, now));
    if asked.clone().any(|source| source.id == GITHUB) {
        return Some(Asked::GitHub);
    }
    asked.next().map(|_| Asked::Others)
}

/// What tells me why a refresh at `now` asks GitHub nothing, or nothing when it asks.
pub(crate) fn why_github_is_not_asked(sources: &[Source], now: Timestamp) -> Option<Toast> {
    let github = sources.iter().find(|it| it.id == GITHUB);
    if github.is_some_and(|it| is_asked(it, now)) {
        return None;
    }
    let (title, reason) = match github.map(|it| &it.status) {
        Some(SourceStatus::Old {
            error: ForgeError::SwitchedOff,
            ..
        }) => (
            "GitHub is switched off",
            "It is not asked until you switch it on in the menu bar.",
        ),
        Some(_) => ("GitHub asks to wait", ASKED_AFTER_THE_WAIT),
        None => (
            "GitHub is not asked",
            "The daemon does not say that it reads GitHub.",
        ),
    };
    Some(Toast {
        about: ToastSubject::new("github:not-asked"),
        tone: ToastTone::Warning,
        title: title.to_owned(),
        reason: reason.to_owned(),
        button: None,
    })
}

/// Whether `after` answers a refresh that was asked of `before`: GitHub said something when that was asked, and any
/// source did otherwise.
pub(crate) fn is_answer(before: &[Source], after: &[Source], now: Timestamp) -> bool {
    let github = |sources: &[Source]| sources.iter().find(|it| it.id == GITHUB).cloned();
    match asked(before, now) {
        Some(Asked::GitHub) => github(before) != github(after),
        Some(Asked::Others) | None => before != after,
    }
}

/// A forge that I switched off is asked nothing, and neither is one that asked komrade to wait.
fn is_asked(source: &Source, now: Timestamp) -> bool {
    match &source.status {
        SourceStatus::Waiting | SourceStatus::Current { .. } => true,
        SourceStatus::Old { error, .. } => match error {
            ForgeError::SwitchedOff => false,
            ForgeError::AskedToWait { until } => *until <= now,
            ForgeError::NotSignedIn
            | ForgeError::ProgramMissing { .. }
            | ForgeError::Unreachable { .. } => true,
        },
    }
}
