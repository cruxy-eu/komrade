//! What the screen says of the questions, in words.

use chrono::{DateTime, FixedOffset};
use komrade_hq_shell::{Names, Timestamp};

use crate::question::{Asked, Asker, How, Question, QuestionText, Reference, Standing, Undoing};
use crate::state::{NotKnown, RowView, address_of};

pub const SILENCE: &str = "Radio silence";
pub const NOTHING_WAITS: &str = "Nothing waits for you, Komrade.";
pub const NOTHING_MORE_WAITS: &str = "Nothing more waits for you, Komrade.";
/// Which one of how many the question at `at` is, from 0.
pub fn place(at: usize, of: usize) -> String {
    format!("{} of {of}", at + 1)
}

pub const GO_BACK: &str = "Go back";
pub const NOTHING_DECIDED: &str = "Nothing is decided yet.";
pub const NOT_KEPT: &str = "Nobody keeps what you decide yet.";
pub const NOT_KEPT_WHY: &str = "The daemon does not write it down.";
pub const LEFT: &str = "It waits no more.";
pub const SENT: &str = "You answered, and its agent does not have it yet.";
pub const CUT: &str = "Some of it was too long, and is in its terminal alone.";
pub const NOT_KNOWN_WITH_WHAT: &str = "You answered in its terminal, and nobody knows with what.";
pub const SEVERAL: &str = "Choose as many as you like.";

/// What is asked, on one line.
pub fn title(question: &Question) -> String {
    match &question.asked {
        Asked::Choice { parts } => {
            let first = parts.first().map(|it| on_one_line(it.text.as_str()));
            let first = first.unwrap_or_else(|| "It asks something".to_owned());
            match parts.len() {
                0 | 1 => first,
                more => format!("{first} (1 of {more})"),
            }
        }
        Asked::Plan { title, .. } | Asked::Alarm { title, .. } => on_one_line(title.as_str()),
        Asked::Permission { .. } => "May it run this?".to_owned(),
        Asked::SomethingElse => "It waits in its terminal".to_owned(),
    }
}

/// What the one is called that asks, on the row, among the `names` that are there.
pub fn who(row: &RowView, names: &Names) -> String {
    address_of(row).map_or_else(|| "a session".to_owned(), |it| names.of(&it))
}

/// The same in full.
pub fn whole_name(asker: &Asker) -> String {
    let address = asker.address.as_ref();
    address.map_or_else(|| "a session".to_owned(), ToString::to_string)
}

/// What a question is about, next to its workspace: `gadgets`, `#108`, `SHOP-41`.
pub fn reference(reference: &Reference) -> String {
    match reference {
        Reference::Project(project) => project.to_string(),
        Reference::PullRequest(pull_request) => format!("#{}", pull_request.number),
        Reference::Ticket(ticket) => ticket.as_str().to_owned(),
    }
}

/// Why it is answered in its terminal.
pub fn in_its_terminal(question: &Question) -> &'static str {
    match question.asked {
        Asked::Choice { .. } => "It can be answered in its terminal alone.",
        Asked::Plan { .. } => "You say yes to a plan in its terminal.",
        Asked::Permission { .. } => "You allow it in its terminal.",
        Asked::Alarm { .. } => "It goes on in its terminal, once you did it.",
        Asked::SomethingElse => "What it waits for is in its terminal alone.",
    }
}

/// Why its agent recommends an answer.
pub fn because(why: &str) -> String {
    format!("Because {}", on_one_line(why))
}

/// That its agent did not wait, and with what it went on.
pub fn went_on(with: Option<&QuestionText>) -> String {
    match with {
        Some(with) => format!(
            "Not answered, it went on with: {}",
            on_one_line(with.as_str())
        ),
        None => "Not answered, it went on.".to_owned(),
    }
}

/// How it ended, as the name of the moment at which it did.
pub fn ended_by(how: &How) -> &'static str {
    match how {
        How::AnsweredHere { .. } => "Answered",
        How::AnsweredInItsTerminal { .. } => "Answered in its terminal",
        How::WentOn { .. } => "It went on",
    }
}

pub fn undoing(undoing: Undoing) -> &'static str {
    match undoing {
        Undoing::CanBeUndone => "Yes",
        Undoing::Final => "No",
    }
}

/// What the one who asks does at `now`, and for how long, or nothing when nobody knows.
pub fn standing(standing: Standing, now: Timestamp) -> Option<(&'static str, String)> {
    match standing {
        Standing::StandsStill { since } => Some(("stands still", span(since, now))),
        Standing::WorksOn => Some(("works on", String::new())),
        Standing::NotKnown => None,
    }
}

pub fn span(since: Timestamp, now: Timestamp) -> String {
    let minutes = (now - since).num_minutes().max(0);
    match minutes {
        0..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    }
}

/// The day of `at` as a heading says it at `now`.
pub fn day(at: Timestamp, now: Timestamp, zone: FixedOffset) -> String {
    let at = at.with_timezone(&zone).date_naive();
    let today = now.with_timezone(&zone).date_naive();
    match (today - at).num_days() {
        ..=0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        2..7 => at.format("%A").to_string(),
        _ => at.format("%-d %B %Y").to_string(),
    }
}

pub fn time(at: Timestamp, zone: FixedOffset) -> String {
    let at: DateTime<FixedOffset> = at.with_timezone(&zone);
    at.format("%H:%M").to_string()
}

/// That nobody can say that nothing is open, and a quieter line under it.
pub fn not_known(what: NotKnown) -> (&'static str, &'static str) {
    match what {
        NotKnown::NotSaidYet => ("Asking what waits for you…", ""),
        NotKnown::NotServed => ("This daemon does not serve questions yet.", ""),
    }
}

/// How many came since nothing was open any more.
pub fn came(so_many: usize) -> String {
    match so_many {
        1 => "1 question came meanwhile".to_owned(),
        _ => format!("{so_many} questions came meanwhile"),
    }
}

/// What the button says that shows them.
pub fn show(so_many: usize) -> &'static str {
    match so_many {
        1 => "Show it",
        _ => "Show them",
    }
}

fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
