//! What the strip that finishes a review says in words.

use komrade_review_api::{LastVerdict, Timestamp, Verdict};

use super::{Along, FinishingStage, MovedOn};
use crate::drafting::NotWritten;
use crate::overview::words::{ago, counted};

/// What opens it, in the head of Changes.
pub const REVIEW: &str = "Review";

/// What finishes the review.
pub const FINISH: &str = "Finish";

/// What stands in the field while I wrote nothing.
pub const A_FEW_WORDS: &str = "A few words, if you like";

/// The verdicts in their order.
pub const VERDICTS: [Verdict; 3] = [Verdict::Approve, Verdict::RequestChanges, Verdict::Comment];

/// The key of a verdict, and its name.
pub fn verdict(verdict: Verdict) -> (&'static str, &'static str) {
    match verdict {
        Verdict::Approve => ("A", "Approve"),
        Verdict::RequestChanges => ("R", "Request changes"),
        Verdict::Comment => ("C", "Comment"),
    }
}

/// What the keys do now, or why there is nothing for them to do. It is under the words.
pub fn hint(stage: &FinishingStage) -> String {
    match stage {
        FinishingStage::Choosing { refused: None, .. } => {
            "Choose with A, R or C. esc closes this, and keeps your words.".to_owned()
        }
        FinishingStage::Choosing {
            refused: Some(reason),
            ..
        } => format!("The review was not finished. {reason}"),
        FinishingStage::Writing { .. } => "⏎ finishes, ⇧⏎ starts a new line, esc goes back to A, \
                                           R and C. No agent is sent your verdict or these words."
            .to_owned(),
        FinishingStage::OnItsWay { .. } => "The review is on its way.".to_owned(),
        FinishingStage::NotKnown { reason, .. } => {
            format!("Nobody knows whether the review was kept. {reason} ⏎ asks once more.")
        }
    }
}

/// How many stamps go along, and what happens to them. Who gets them stands after it.
pub fn along(along: &Along) -> (String, &'static str) {
    match along {
        Along::Nothing => ("No stamps".to_owned(), "go along"),
        Along::Stamps { count, .. } => {
            (stamps(*count), go(*count, "goes along, to", "go along, to"))
        }
        Along::Nobody { count } => (
            stamps(*count),
            go(
                *count,
                "stays: no workspace has this change",
                "stay: no workspace has this change",
            ),
        ),
    }
}

fn stamps(count: usize) -> String {
    match count {
        1 => "1 stamp".to_owned(),
        count => format!("{count} stamps"),
    }
}

fn go(count: usize, one: &'static str, several: &'static str) -> &'static str {
    match count {
        1 => one,
        _ => several,
    }
}

/// What I decided before.
pub fn before(before: &LastVerdict, now: Timestamp) -> String {
    let did = match before.verdict {
        Verdict::Approve => "approved this",
        Verdict::RequestChanges => "requested changes",
        Verdict::Comment => "commented",
    };
    let when = ago(before.at, now);
    format!("You {did} {when}. What you finish now takes its place.")
}

/// That the change moved on, and what shows it.
pub fn moved_on(moved_on: MovedOn) -> (String, &'static str) {
    match moved_on {
        MovedOn::Commits { count } => (
            format!("{} came while you were here.", counted(count, "commit")),
            go(count as usize, "Show it", "Show them"),
        ),
        MovedOn::Somehow => (
            "The change moved on while you were here.".to_owned(),
            "Show it",
        ),
    }
}

/// What stands next to it.
pub const ON_WHAT_I_SEE: &str = "You finish on what you see.";

/// What a toast says when the strip is closed by then.
pub(crate) fn not_finished(why: &NotWritten) -> &'static str {
    match why {
        NotWritten::Refused(_) => "The review was not finished",
        NotWritten::NotAnswered { .. } => "Nobody knows whether the review was kept",
    }
}
