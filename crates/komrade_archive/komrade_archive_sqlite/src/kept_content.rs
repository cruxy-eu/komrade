//! What the database keeps of what a forge said of one pull request in full, as a document of its own, and how it is read
//! back.
//!
//! The pull request and when it was read stand in columns next to the document, and nowhere in it. No reason here says
//! what somebody wrote.

use chrono::{DateTime, Utc};
use komrade_review::{
    CheckState, CommitId, ForgeCheck, ForgeChecks, ForgeContent, ForgeVerdict, Happened, ItemText,
    LongText, Opened, Pushed, Shown, Timeline, TimelineEntry,
};
use serde::{Deserialize, Serialize};

use crate::document::place_of;

/// What is kept is no content that this build reads, or it could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeptContentError {
    #[error("it is no content of a pull request: {reason}")]
    NotContent { reason: String },
    #[error("it cannot be written: {reason}")]
    NotWritten { reason: String },
}

pub(crate) fn write(content: &ForgeContent) -> Result<String, KeptContentError> {
    serde_json::to_string(&Document::of(content)).map_err(|error| KeptContentError::NotWritten {
        reason: place_of(&error),
    })
}

pub(crate) fn read(document: &str) -> Result<ForgeContent, KeptContentError> {
    let document: Document =
        serde_json::from_str(document).map_err(|error| KeptContentError::NotContent {
            reason: place_of(&error),
        })?;
    document
        .into_content()
        .ok_or_else(|| KeptContentError::NotContent {
            reason: "it names a commit that is none".to_owned(),
        })
}

#[derive(Serialize, Deserialize)]
struct Document {
    head_commit: String,
    opened: KeptOpened,
    description: KeptText,
    checks: KeptChecks,
    timeline: KeptTimeline,
}

#[derive(Serialize, Deserialize)]
struct KeptOpened {
    by: Option<String>,
    at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
struct KeptText {
    text: String,
    #[serde(with = "KeptShown")]
    shown: Shown,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Shown", rename_all = "kebab-case")]
enum KeptShown {
    Whole,
    Cut,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptChecks {
    Known {
        checks: Vec<KeptCheck>,
        left_out: u32,
    },
    NotSaid,
}

#[derive(Serialize, Deserialize)]
struct KeptCheck {
    name: String,
    #[serde(with = "KeptCheckState")]
    state: CheckState,
    url: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "CheckState", rename_all = "kebab-case")]
enum KeptCheckState {
    Passed,
    Failed,
    Running,
}

#[derive(Serialize, Deserialize)]
struct KeptTimeline {
    entries: Vec<KeptEntry>,
    left_out: u32,
}

#[derive(Serialize, Deserialize)]
struct KeptEntry {
    by: Option<String>,
    at: DateTime<Utc>,
    what: KeptHappened,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptHappened {
    Push {
        head: Option<String>,
        #[serde(with = "KeptPushed")]
        how: Pushed,
    },
    Commit {
        commit: String,
        title: KeptText,
    },
    Comment {
        text: KeptText,
        url: String,
    },
    Review {
        #[serde(with = "KeptVerdict")]
        verdict: ForgeVerdict,
        text: KeptText,
        comments: u32,
        url: String,
    },
    Merge {
        commit: Option<String>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "Pushed", rename_all = "kebab-case")]
enum KeptPushed {
    Added,
    Replaced,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "ForgeVerdict", rename_all = "kebab-case")]
enum KeptVerdict {
    Commented,
    Approved,
    RequestedChanges,
    Dismissed,
}

impl Document {
    fn of(content: &ForgeContent) -> Self {
        Self {
            head_commit: content.head_commit.to_string(),
            opened: KeptOpened {
                by: content.opened.by.clone(),
                at: content.opened.at,
            },
            description: KeptText::of(&content.description),
            checks: match &content.checks {
                ForgeChecks::NotSaid => KeptChecks::NotSaid,
                ForgeChecks::Known { checks, left_out } => KeptChecks::Known {
                    checks: checks
                        .iter()
                        .map(|check| KeptCheck {
                            name: check.name.clone(),
                            state: check.state,
                            url: check.url.clone(),
                        })
                        .collect(),
                    left_out: *left_out,
                },
            },
            timeline: KeptTimeline {
                entries: content.timeline.entries.iter().map(KeptEntry::of).collect(),
                left_out: content.timeline.left_out,
            },
        }
    }

    /// None when it names a commit that is none.
    fn into_content(self) -> Option<ForgeContent> {
        let entries = self.timeline.entries.into_iter();
        Some(ForgeContent {
            head_commit: CommitId::new(&self.head_commit).ok()?,
            opened: Opened {
                by: self.opened.by,
                at: self.opened.at,
            },
            description: self.description.into_text(),
            checks: match self.checks {
                KeptChecks::NotSaid => ForgeChecks::NotSaid,
                KeptChecks::Known { checks, left_out } => ForgeChecks::Known {
                    checks: checks
                        .into_iter()
                        .map(|check| ForgeCheck {
                            name: check.name,
                            state: check.state,
                            url: check.url,
                        })
                        .collect(),
                    left_out,
                },
            },
            timeline: Timeline {
                entries: entries.map(KeptEntry::into_entry).collect::<Option<_>>()?,
                left_out: self.timeline.left_out,
            },
        })
    }
}

impl KeptText {
    fn of(text: &LongText) -> Self {
        Self {
            text: text.text.clone().into_string(),
            shown: text.shown,
        }
    }

    fn into_text(self) -> LongText {
        LongText {
            text: ItemText::new(self.text),
            shown: self.shown,
        }
    }
}

impl KeptEntry {
    fn of(entry: &TimelineEntry) -> Self {
        let name = |commit: &Option<CommitId>| commit.as_ref().map(ToString::to_string);
        Self {
            by: entry.by.clone(),
            at: entry.at,
            what: match &entry.what {
                Happened::Push { head, how } => KeptHappened::Push {
                    head: name(head),
                    how: *how,
                },
                Happened::Commit { commit, title } => KeptHappened::Commit {
                    commit: commit.to_string(),
                    title: KeptText::of(title),
                },
                Happened::Comment { text, url } => KeptHappened::Comment {
                    text: KeptText::of(text),
                    url: url.clone(),
                },
                Happened::Review {
                    verdict,
                    text,
                    comments,
                    url,
                } => KeptHappened::Review {
                    verdict: *verdict,
                    text: KeptText::of(text),
                    comments: *comments,
                    url: url.clone(),
                },
                Happened::Merge { commit } => KeptHappened::Merge {
                    commit: name(commit),
                },
            },
        }
    }

    fn into_entry(self) -> Option<TimelineEntry> {
        let commit = |name: Option<String>| name.map(|it| CommitId::new(&it)).transpose().ok();
        Some(TimelineEntry {
            by: self.by,
            at: self.at,
            what: match self.what {
                KeptHappened::Push { head, how } => Happened::Push {
                    head: commit(head)?,
                    how,
                },
                KeptHappened::Commit { commit, title } => Happened::Commit {
                    commit: CommitId::new(&commit).ok()?,
                    title: title.into_text(),
                },
                KeptHappened::Comment { text, url } => Happened::Comment {
                    text: text.into_text(),
                    url,
                },
                KeptHappened::Review {
                    verdict,
                    text,
                    comments,
                    url,
                } => Happened::Review {
                    verdict,
                    text: text.into_text(),
                    comments,
                    url,
                },
                KeptHappened::Merge { commit: name } => Happened::Merge {
                    commit: commit(name)?,
                },
            },
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const HEAD: &str = "1111111111111111111111111111111111111111";

    /// Each kind of entry, and each value that one can hold.
    pub(crate) fn content() -> ForgeContent {
        let head = CommitId::new(HEAD).expect("a commit");
        let check = |state| ForgeCheck {
            name: "CI / test".into(),
            state,
            url: Some("https://example.com/checks".into()),
        };
        let review = |verdict| Happened::Review {
            verdict,
            text: LongText::whole("Good."),
            comments: 2,
            url: "https://example.com/r".into(),
        };
        let what = [
            Happened::Push {
                head: None,
                how: Pushed::Added,
            },
            Happened::Push {
                head: Some(head.clone()),
                how: Pushed::Replaced,
            },
            Happened::Commit {
                commit: head.clone(),
                title: LongText::whole("Stop it"),
            },
            Happened::Comment {
                text: LongText {
                    text: ItemText::new("Why"),
                    shown: Shown::Cut,
                },
                url: "https://example.com/c".into(),
            },
            review(ForgeVerdict::Commented),
            review(ForgeVerdict::Approved),
            review(ForgeVerdict::RequestedChanges),
            review(ForgeVerdict::Dismissed),
            Happened::Merge {
                commit: Some(head.clone()),
            },
        ];
        ForgeContent {
            head_commit: head,
            opened: Opened {
                by: Some("ada".into()),
                at: "2026-12-29T09:00:00Z".parse().expect("a moment"),
            },
            description: LongText::whole("It stops."),
            checks: ForgeChecks::Known {
                checks: vec![
                    check(CheckState::Passed),
                    check(CheckState::Failed),
                    ForgeCheck {
                        url: None,
                        ..check(CheckState::Running)
                    },
                ],
                left_out: 3,
            },
            timeline: Timeline {
                entries: what
                    .into_iter()
                    .map(|what| TimelineEntry {
                        by: Some("ada".into()),
                        at: "2026-12-30T09:00:00Z".parse().expect("a moment"),
                        what,
                    })
                    .collect(),
                left_out: 4,
            },
        }
    }

    const KEPT: &str = include_str!("kept_content.json");

    #[test]
    fn the_document_stays_as_it_is_and_reads_back() {
        let kept: serde_json::Value = serde_json::from_str(KEPT).expect("JSON");

        let written = write(&content()).expect("written");

        let written: serde_json::Value = serde_json::from_str(&written).expect("JSON");
        assert_eq!(written, kept);
        assert_eq!(read(KEPT), Ok(content()));
        let not_said = ForgeContent {
            checks: ForgeChecks::NotSaid,
            ..content()
        };
        let written = write(&not_said).expect("written");
        assert!(written.contains(r#""checks":"not-said""#));
        assert_eq!(read(&written), Ok(not_said));
    }

    #[test]
    fn what_is_no_content_is_refused_and_no_reason_repeats_what_stands_there() {
        let half_a_commit = KEPT.replace(HEAD, "secret");
        let another_kind = KEPT.replace("\"whole\"", "\"secret\"");
        for damaged in ["{}", "secret", &half_a_commit, &another_kind] {
            let refused = read(damaged).expect_err("it is refused");
            assert!(!format!("{refused} {refused:?}").contains("secret"));
        }
    }
}
