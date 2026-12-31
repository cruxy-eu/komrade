//! What the strip that finishes a review says in words.

use komrade_hq_shell::Connection;
use komrade_review_api::{LastVerdict, Timestamp, Verdict, WrittenText};

use super::{Along, FinishingStage, FinishingView, MovedOn};
use crate::drafting::NotWritten;
use crate::overview::short;
use crate::overview::words::{ago, counted};
use crate::words::missing;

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
pub fn hint(review: &FinishingView) -> String {
    match &review.stage {
        FinishingStage::Choosing {
            chosen: None,
            refused: None,
        } => "Choose with A, R or C. esc closes this, and keeps your words.".to_owned(),
        FinishingStage::Choosing {
            chosen: Some(verdict),
            refused: None,
        } => {
            let finishes = finishes(*verdict, &review.words);
            format!("{finishes}, esc closes this, and keeps your words.")
        }
        FinishingStage::Choosing {
            refused: Some(reason),
            ..
        } => format!("The review was not finished. {reason}"),
        FinishingStage::Writing { verdict, .. } => {
            let finishes = finishes(*verdict, &review.words);
            format!("{finishes}, ⇧⏎ starts a new line, esc goes back.")
        }
        FinishingStage::OnItsWay { .. } => "The review is on its way.".to_owned(),
        FinishingStage::NotKnown { head, reason, .. } => format!(
            "Nobody knows whether the review was kept. {reason} ⏎ asks once more for the one of {}.",
            short(head)
        ),
    }
}

/// What stands under that, whatever the keys do. The stamps alone are mailed.
pub const NO_AGENT_HEARS_IT: &str = "No agent is sent your verdict or your words.";

/// When `⏎` finishes. Review refuses a review that says nothing, and it alone knows what I wrote since the last one.
fn finishes(verdict: Verdict, words: &WrittenText) -> &'static str {
    match verdict {
        Verdict::RequestChanges | Verdict::Comment if words.as_str().trim().is_empty() => {
            "⏎ finishes with words or a new stamp"
        }
        Verdict::RequestChanges | Verdict::Comment | Verdict::Approve => "⏎ finishes",
    }
}

/// How many stamps go along, and what happens to them. Who gets them stands after it.
pub fn along(along: &Along) -> (String, &'static str) {
    match along {
        Along::Nothing => ("No stamps".to_owned(), "go along"),
        Along::NotKnownYet => ("Not known yet".to_owned(), "how many stamps go along"),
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

/// That the change moved on, and what shows it, when that can be shown.
pub fn moved_on(moved_on: MovedOn) -> (String, Option<&'static str>) {
    match moved_on {
        MovedOn::Commits { count } => (
            format!("{} came while you were here.", counted(count, "commit")),
            Some(go(count as usize, "Show it", "Show them")),
        ),
        MovedOn::Somehow => (
            "The change moved on while you were here.".to_owned(),
            Some("Show it"),
        ),
        MovedOn::CannotBeShown { why } => {
            let (_, reason) = missing(why, Connection::Live);
            (reason.to_owned(), None)
        }
    }
}

/// What stands next to it. A review that is asked for already is of the code that was there then.
pub fn on_what_i_see(stage: &FinishingStage) -> Option<&'static str> {
    match stage {
        FinishingStage::Choosing { .. } | FinishingStage::Writing { .. } => {
            Some("You finish on what you see.")
        }
        FinishingStage::OnItsWay { .. } | FinishingStage::NotKnown { .. } => None,
    }
}

/// What a toast says when the strip is closed by then.
pub(crate) fn not_finished(why: &NotWritten) -> &'static str {
    match why {
        NotWritten::Refused(_) => "The review was not finished",
        NotWritten::NotAnswered { .. } => "Nobody knows whether the review was kept",
    }
}
