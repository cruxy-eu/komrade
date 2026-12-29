//! What the screen says of the questions, in words.

use crate::answers::{AnswerIs, Holds, MyAnswer};
use chrono::{DateTime, FixedOffset};
use komrade_hq_shell::{Names, Timestamp};
use komrade_questions_api::{self as api, Over, PartGiven};

use crate::question::{Asked, Asker, Ended, How, Part, Question, Reference, Standing, Undoing};
use crate::state::{NotKnown, RowView, Section, address_of};

pub const SILENCE: &str = "Radio silence";
pub const NOTHING_WAITS: &str = "Nothing waits for you, Komrade.";
pub const NOTHING_MORE_WAITS: &str = "Nothing more waits for you, Komrade.";
/// Which one of how many the question at `at` is, from 0.
pub fn place(at: usize, of: usize) -> String {
    format!("{} of {of}", at + 1)
}

/// The way from a question back to the table.
pub const ALL_OF_THEM: &str = "All questions";
pub const GO_BACK: &str = "Go back";
pub const NOT_READ_YET: &str = "The daemon did not say yet what you decided.";
pub const NOT_READ: &str = "What you decided could not be read.";
pub const OLDER: &str = "Show older ones";
pub const NOTHING_DECIDED: &str = "Nothing is decided yet.";
pub const NOT_KEPT: &str = "Nobody keeps what you decide yet.";
pub const NOT_KEPT_WHY: &str = "The daemon does not write it down.";
/// What an agent wants that is not logged in any more.
pub const LOGIN: &str = "Its agent has to be logged in again";
pub const NOTHING_IS_KNOWN_TO_WAIT: &str =
    "Nothing waits on the list, and nobody knows of every agent whether it waits.";
pub const NOT_TAKEN: &str =
    "You answered, and its agent did not take it. It can be answered in its terminal alone now.";
pub const LEFT: &str = "It waits no more.";
/// Under the answers of a question that `⏎` never answers, how it goes.
pub fn by_its_number(question: &Question, part: &Part) -> Option<&'static str> {
    if part.choices.is_empty() {
        return None;
    }
    match question.facts.undoing? {
        Undoing::Final => Some("Cannot be undone: press its number"),
        Undoing::Unknown => Some("Not known whether it can be undone: press its number"),
        Undoing::CanBeUndone => None,
    }
}

/// Next to words that I typed and left.
pub const DRAFT: &str = "Draft, not sent. M goes on with it.";
/// Under the field that I type in still.
pub const NOTHING_IS_SENT: &str =
    "Nothing that you type here is sent any more. esc leaves the field.";
pub const LATER_WAITS: &str = "Each comes back by itself an hour after you left it.";
pub const BRING_BACK: &str = "Bring back now";
pub const SENT: &str = "You answered, and its agent does not have it yet.";
pub const CUT: &str = "Some of it was too long, and is in its terminal alone.";
pub const NOT_KNOWN_WITH_WHAT: &str = "You answered in its terminal, and nobody knows with what.";
pub const THAT_IS_ALL: &str = "That is all";
pub const OWN_WORDS: &str = "In your own words, or “1, but …”";
pub const SEVERAL: &str = "Choose as many as you like.";

/// What is asked, on one line, with how many parts it has.
pub fn title(question: &Question) -> String {
    match question.parts().len() {
        0 | 1 => asks(question),
        parts => format!("{} (1 of {parts})", asks(question)),
    }
}

/// How many parts are asked with the one that [`asks`] says.
pub fn more_parts(question: &Question) -> Option<String> {
    let more = question.parts().len().saturating_sub(1);
    (more > 0).then(|| format!("+{more}"))
}

/// What is asked, on one line, and the first part of it when it has several.
pub fn asks(question: &Question) -> String {
    match &question.asked {
        Asked::Choice { parts } => {
            let first = parts.first().map(|it| on_one_line(it.text.as_str()));
            first.unwrap_or_else(|| "It asks something".to_owned())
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

/// What a question is about, next to its workspace: `#108`, `SHOP-41`.
pub fn reference(reference: &Reference) -> String {
    match reference {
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

/// What is not known of a question that is over, or that nobody answered it.
pub fn without_an_answer(ended: &Ended) -> Option<String> {
    let says = match (&ended.how, &ended.sent) {
        (How::Answered | How::InItsTerminal { given: Some(_) }, _) => {
            return None;
        }
        (How::InItsTerminal { given: None }, _) => NOT_KNOWN_WITH_WHAT,
        (How::WentOn, None) => "Not answered, it went on.",
        (How::WentOn, Some(_)) => "You answered, and its agent went on without it.",
        (How::NotKnown | How::AskerGone, Some(_)) => {
            "You answered, and whether its agent took that is not known."
        }
        (How::NotKnown, None) => {
            "Its agent went on, and whether you answered in its terminal is not known."
        }
        (How::AskerGone, None) => "Not answered, its agent runs no more.",
        (How::Unknown, _) => "It is over, in a way that this app does not know.",
    };
    Some(says.to_owned())
}

/// That what is asked and answered now is lost when the daemon stops.
pub fn is_not_kept(reason: &str) -> String {
    format!("What you decide now is not kept: {}", on_one_line(reason))
}

/// What a group of the list is called.
pub fn section(section: Section) -> &'static str {
    match section {
        Section::HoldsSomethingUp => "Holds something up",
        Section::StandsStill => "Its agent stands still",
        Section::CanWait => "Can wait",
        Section::CameSince => "Came since",
    }
}

/// The answer that its agent recommends, to the first part when it has several.
pub fn recommended(question: &Question) -> Option<String> {
    let part = question.parts().first()?;
    let (number, _) = part.recommends()?;
    let choice = part.choices.get(number.checked_sub(1)?)?;
    Some(on_one_line(choice.answer.as_str()))
}

/// What came of a question, on its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// This is what I answered.
    Answered(String),
    /// I may have, and nobody knows it or with what.
    NotKnown(String),
    NotAnswered(String),
}

pub fn outcome(question: &Question, ended: &Ended) -> Outcome {
    let Some(says) = without_an_answer(ended) else {
        let said = said(Some(question), ended.given());
        return Outcome::Answered(match said.is_empty() {
            true => ended_by(&ended.how).to_owned(),
            false => said,
        });
    };
    match (&ended.how, &ended.sent) {
        (How::WentOn | How::AskerGone, None) => Outcome::NotAnswered(says),
        (
            How::Answered
            | How::InItsTerminal { .. }
            | How::WentOn
            | How::NotKnown
            | How::AskerGone
            | How::Unknown,
            _,
        ) => Outcome::NotKnown(says),
    }
}

/// How many the daemon has and cannot read.
pub fn unreadable(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 question cannot be read by this komrade.".to_owned()),
        many => Some(format!("{many} questions cannot be read by this komrade.")),
    }
}

/// How it ended, as the name of the moment at which it did.
pub fn ended_by(how: &How) -> &'static str {
    match how {
        How::Answered => "Answered",
        How::InItsTerminal { .. } => "Answered in its terminal",
        How::WentOn | How::NotKnown => "It went on",
        How::AskerGone => "Its agent was gone",
        How::Unknown => "Over",
    }
}

pub fn undoing(undoing: Undoing) -> &'static str {
    match undoing {
        Undoing::CanBeUndone => "Yes",
        Undoing::Final => "No",
        Undoing::Unknown => "Not known",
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

/// What I said, on one line: the answers that I took and my words, one part after the other.
pub fn said(question: Option<&Question>, given: &[PartGiven]) -> String {
    let parts = question.map(Question::parts).unwrap_or_default();
    let says = given.iter().enumerate().flat_map(|(at, given)| {
        let choices = parts.get(at).map(|it| it.choices.as_slice());
        let answers = given.answers.iter().map(move |number| {
            let choice = choices.and_then(|it| it.get(number.checked_sub(1)?));
            choice.map_or_else(
                || format!("answer {number}"),
                |it| on_one_line(it.answer.as_str()),
            )
        });
        answers.chain(given.words.iter().map(|it| on_one_line(it.as_str())))
    });
    says.collect::<Vec<_>>().join(" · ")
}

/// Why an answer was not sent, with what it was, which is nowhere else, and what counts in its place.
pub fn dropped(
    question: Option<&Question>,
    given: &[PartGiven],
    counts: Option<&[PartGiven]>,
) -> String {
    let mine = said(question, given);
    match counts {
        Some(counts) => format!(
            "The question has another answer, which counts: “{}”. You said: “{mine}”",
            said(question, counts)
        ),
        None => format!("The question does not wait any more. You said: “{mine}”"),
    }
}

/// Why a question waits no more, as far as the daemon says it.
pub fn left(over: Option<&Over>) -> &'static str {
    match over.map(|it| &it.how) {
        Some(api::How::Answered) => "It was answered, and its agent has that.",
        Some(api::How::InItsTerminal { .. }) => "It was answered in its terminal.",
        Some(api::How::WentOn) => "Its agent went on without an answer.",
        Some(api::How::NotKnown) => "Its agent went on.",
        Some(api::How::AskerGone) => "Its agent runs no more.",
        Some(api::How::Unknown) | None => LEFT,
    }
}

/// How many are for later, on the last line of the list.
pub fn for_later(count: usize) -> String {
    format!("{count} for later")
}

/// What the row says of my answer, for as long as I can do something with it or do not know what became of it. Then what is
/// said of it, which is short.
pub fn mine(
    question: &Question,
    mine: &MyAnswer,
    now: Timestamp,
    zone: FixedOffset,
) -> Option<(String, String)> {
    let is = match &mine.is {
        AnswerIs::Held(Holds::Until(at)) => format!("{} s", seconds(*at, now)),
        AnswerIs::Held(Holds::NotHeard | Holds::NotKnown) => "not sent yet".to_owned(),
        AnswerIs::MayBeSent { .. } => "tries again".to_owned(),
        AnswerIs::Later { until } => time(*until, zone),
        AnswerIs::Dropped => "not sent".to_owned(),
        AnswerIs::OnItsWay | AnswerIs::Sent => return None,
    };
    let says = match &mine.is {
        AnswerIs::Later { .. } => "Later".to_owned(),
        _ => said(Some(question), &mine.given),
    };
    Some((says, is))
}

/// How my answer stands, under the question.
pub fn how_mine_stands(mine: &AnswerIs, now: Timestamp, zone: FixedOffset) -> String {
    match mine {
        AnswerIs::Held(holds) => held(holds, now),
        AnswerIs::OnItsWay => "Sending…".to_owned(),
        AnswerIs::MayBeSent { reason } => format!(
            "It may have been sent: {reason}. HQ tries again by itself, and it counts once."
        ),
        AnswerIs::Sent => "You answered.".to_owned(),
        AnswerIs::Dropped => "This was not sent: the question does not wait any more.".to_owned(),
        AnswerIs::Later { until } => format!("It is back at {}.", time(*until, zone)),
    }
}

/// How many whole seconds are left until `at`.
fn seconds(at: Timestamp, now: Timestamp) -> i64 {
    ((at - now).num_milliseconds().max(0) + 999) / 1000
}

pub(crate) fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What an answer is held for at `now`.
fn held(holds: &Holds, now: Timestamp) -> String {
    match holds {
        Holds::Until(at) => {
            let left = (*at - now).num_milliseconds().max(0);
            format!("Leaves in {} s", (left + 999) / 1000)
        }
        Holds::NotHeard => {
            "Not sent yet: HQ does not hear the daemon. It leaves once it does.".to_owned()
        }
        Holds::NotKnown => {
            "Not sent yet: it is not known whether the question still waits.".to_owned()
        }
    }
}
