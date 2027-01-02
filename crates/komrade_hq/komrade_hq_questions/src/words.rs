//! What the screen says of the questions, in words.

use crate::answers::{AnswerIs, Holds, MyAnswer};
use komrade_hq_prose::{Block, Limits, What};
use komrade_hq_shell::words::{self, moment};
use komrade_hq_shell::{Names, Timestamp, Zone};
use komrade_questions_api::{
    self as api, CodeFrom, CodeLines, CodePiece, Over, PartGiven, QuestionText,
};

use crate::question::{
    Asked, Asker, Ended, How, Part, Question, Reached, Reference, Standing, Undoing,
};
use crate::state::{Another, Filter, Leaves, NotKnown, RowIs, RowView, Section, address_of};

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
/// What an agent wants that began no turn for its mail.
pub const NOT_WOKEN: &str = "Could not be woken for its mail";
pub const NOT_WOKEN_HELP: &str = "Write anything to it, and it has its mail.";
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
/// Under what I typed for a question that ended before I sent it.
pub const WAS_NOT_SENT: &str = "You did not send this, and the question waits no more.";
pub const LATER_WAITS: &str = "Each comes back by itself an hour after you left it.";
pub const BRING_BACK: &str = "Bring back now";
pub const SENT: &str = "You answered, and its agent does not have it yet.";
pub const CUT: &str = "Some of it was too long, and is in its terminal alone.";
pub const NOT_KNOWN_WITH_WHAT: &str = "You answered in its terminal, and nobody knows with what.";
/// Over code that its agent wrote. Lines that are in a file say which one.
pub const SKETCH: &str = "Sketch";
pub const SHOWS_ALL: &str = "shows all";
pub const SHOWS_THE_FIRST: &str = "shows the first lines";
/// As `komrade questions` says it.
pub const CODE_WAS_CLEANED: &str =
    "The file has characters there that cannot be shown, and its lines are without them.";
pub const CODE_NOT_SHOWN: &str = "This komrade cannot show some of these lines.";

pub fn so_many_lines(count: usize) -> String {
    format!("{count} lines,")
}

/// Which lines of its file `piece` has, as they stand after the path: `:88-120`, or `:14`.
pub fn lines_of(piece: &CodePiece) -> String {
    let first = piece.place.first.get();
    let count = match &piece.lines {
        CodeLines::Here { text, .. } => text.len(),
        CodeLines::LeftOut { count } => *count,
        CodeLines::Unknown => 0,
    };
    match u32::try_from(count) {
        Ok(0 | 1) | Err(_) => format!(":{first}"),
        Ok(count) => format!(":{first}-{}", first.saturating_add(count - 1)),
    }
}

/// Where the lines of a piece were read, when that is known.
pub fn read_from(from: &CodeFrom) -> Option<String> {
    match from {
        CodeFrom::Commit { commit } => Some(commit.as_str().chars().take(7).collect()),
        CodeFrom::NotCommitted => Some("not committed".to_owned()),
        CodeFrom::Unknown => None,
    }
}

pub fn code_not_read(reason: &str) -> String {
    format!("The lines could not be read: {reason}")
}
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
            let first = parts.first().map(|it| without_marks(&it.text));
            first.unwrap_or_else(|| "It asks something".to_owned())
        }
        Asked::Plan { title, .. } | Asked::Alarm { title, .. } => without_marks(title),
        Asked::Permission { .. } => "May it run this?".to_owned(),
        Asked::SomethingElse => "It waits in its terminal".to_owned(),
    }
}

/// What an agent wants to run, on one line, next to what [`asks`] says.
pub fn wants(question: &Question) -> Option<String> {
    match &question.asked {
        Asked::Permission { wants } => wants.as_ref().map(|it| command_on_one_line(it.as_str())),
        Asked::Choice { .. } | Asked::Plan { .. } | Asked::Alarm { .. } | Asked::SomethingElse => {
            None
        }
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

/// What the name of who asks goes on with. Something that I have to do is no question.
pub fn asks_or_asked(row: &RowView) -> Option<&'static str> {
    match (&row.question.asked, &row.is) {
        (Asked::Alarm { .. }, _) => None,
        (_, RowIs::Decided(_)) => Some("asked"),
        (_, RowIs::Open { .. } | RowIs::Left) => Some("asks"),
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

/// What an agent wrote, as it is drawn with what is `left` for its question.
pub fn written(text: &QuestionText, left: &mut Limits) -> Vec<Block> {
    komrade_hq_prose::read_every_word(text.as_str(), left)
}

/// What is asked, as it is drawn: all of it is as large as a title, so a heading in it is none.
pub fn written_as_a_title(text: &QuestionText, left: &mut Limits) -> Vec<Block> {
    let blocks = written(text, left).into_iter();
    let blocks = blocks.map(|it| match it.what {
        What::Heading(text) => Block {
            what: What::Text(text),
            ..it
        },
        What::Text(_)
        | What::Item { .. }
        | What::Code(_)
        | What::Columns(_)
        | What::Row(_)
        | What::Rule => it,
    });
    blocks.collect()
}

/// What an agent wrote, on one line and without its marks.
pub fn without_marks(text: &QuestionText) -> String {
    komrade_hq_prose::on_one_line(text.as_str())
}

/// Why its agent recommends an answer.
pub fn because(why: &QuestionText, left: &mut Limits) -> Vec<Block> {
    komrade_hq_prose::led_by("Because ", written(why, left))
}

/// Why its agent recommends none.
pub fn recommends_nothing(why: &QuestionText, left: &mut Limits) -> Vec<Block> {
    komrade_hq_prose::led_by("It recommends nothing: ", written(why, left))
}

/// It says how it was then: an agent that started there since may have read it.
const NOBODY_READ: &str =
    "No agent of komrade ran in its session, so your answer went there as mail.";

/// What is not known of a question that is over, or that nobody answered it, or that nobody read my answer.
pub fn without_an_answer(ended: &Ended) -> Option<String> {
    if !ended.changes.is_empty() {
        return None;
    }
    let says = match (&ended.how, &ended.sent) {
        (How::Answered | How::InItsTerminal { given: Some(_) }, _) => {
            return None;
        }
        (How::InItsMailbox, _) => NOBODY_READ,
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

pub const CHANGE: &str = "Change";
pub const LEAVE_IT: &str = "Leave it";

pub const DELETE: &str = "Delete";
pub const DELETE_FOR_GOOD: &str = "Delete for good";
pub const KEEP_IT: &str = "Keep it";
pub const IS_DELETED_FOR_GOOD: &str = "The question goes with its code and its answers, and nothing brings it back. A secret \
     that was in it has to be replaced in any case.";
pub const IS_BEING_DELETED: &str = "It is being deleted.";

pub fn was_not_deleted(reason: &str) -> String {
    format!("It was not deleted: {reason}.")
}

/// What stands at the answer that counts still, while I choose another one.
pub fn is_the_one_before(ended: &Ended) -> &'static str {
    match ended.is_told_the_last() {
        true => "its agent has this",
        false => "your answer before",
    }
}

/// What I answered already, while I give another answer.
pub fn was_told(question: &Question, ended: &Ended) -> String {
    let says = match ended.is_told_the_last() {
        true => "Its agent has your answer",
        false => "Your answer, which its agent may not have",
    };
    format!("{says}: {}", said(Some(question), ended.given()))
}

/// What I answered before the one that counts, and whether its agent has that one.
pub fn before_that(
    question: &Question,
    ended: &Ended,
    now: Timestamp,
    zone: Zone,
) -> Option<String> {
    let first = ended.first()?;
    let first = format!(
        "You answered first: {} ({})",
        said(Some(question), &first.given),
        moment(first.at, now, zone)
    );
    let reached = match ended.changes.last()?.reached {
        Reached::ItsSession | Reached::Unknown => "",
        Reached::ItsMailbox => {
            "\nNo agent of komrade ran in its session, so that went there as mail."
        }
        Reached::NotYet => "\nIts agent was not told yet that you changed it.",
        Reached::Nobody => "\nIts agent was not told that you changed it: its session is gone.",
    };
    Some(first + reached)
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
    Some(answer_in_a_row(&choice.answer))
}

/// What waits for the answer, on its row: the number of the pull request when it begins with that and names no other, and
/// all the words otherwise.
pub fn holds_up(question: &Question) -> Option<String> {
    let says = question.facts.holds_up.as_ref()?.as_str();
    let mut words = says.split_whitespace();
    let number = words.next().and_then(pull_request);
    let names_another = words.filter_map(pull_request).any(|it| Some(it) != number);
    Some(match number {
        Some(number) if !names_another => number.to_owned(),
        _ => in_a_row(says),
    })
}

/// `#108` or `g#412`, without what stands around it.
fn pull_request(word: &str) -> Option<&str> {
    let word = word.trim_matches(|it: char| !it.is_alphanumeric() && it != '#');
    let (repository, number) = word.split_once('#')?;
    let is_a_code = repository.chars().all(|it| it.is_ascii_alphabetic());
    let is_a_number = !number.is_empty() && number.chars().all(|it| it.is_ascii_digit());
    (is_a_code && is_a_number).then_some(word)
}

/// `text`, cut after a word where it is longer than `characters`.
fn at_most(characters: usize, text: &str) -> String {
    let Some((end, _)) = text.char_indices().nth(characters) else {
        return text.to_owned();
    };
    let cut = &text[..end];
    let cut = cut.rsplit_once(' ').map_or(cut, |(before, _)| before);
    format!("{}…", cut.trim_end())
}

/// What a line of the table says, on one line and without the full stop at its end.
fn in_a_row(text: &str) -> String {
    without_the_stop(on_one_line(text))
}

/// The same of an answer, which its agent wrote.
fn answer_in_a_row(answer: &QuestionText) -> String {
    without_the_stop(without_marks(answer))
}

fn without_the_stop(line: String) -> String {
    match line.strip_suffix('.') {
        Some(short) if !short.ends_with('.') => short.to_owned(),
        _ => line,
    }
}

/// What the columns of the table are called.
pub struct Columns {
    pub question: &'static str,
    pub waits: &'static str,
    pub answer: &'static str,
    pub who: &'static str,
    pub when: &'static str,
}

pub fn columns(filter: Filter) -> Columns {
    let (waits, answer, when) = match filter {
        Filter::Open => ("Waits", "Recommended", "Still for"),
        Filter::Decided => ("Waited", "Answer", "At"),
    };
    Columns {
        question: "Question",
        waits,
        answer,
        who: "From",
        when,
    }
}

/// What the column of the answer says of a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InTheAnswer<'a> {
    Nothing,
    Recommended(String),
    /// What I answered here, and how that says it.
    Mine(&'a MyAnswer, String),
    CameOfIt(Outcome),
}

/// The same, and what the last column says: for how long its agent stands still, how my answer stands, or when it ended.
pub fn answer_and_when(
    row: &RowView,
    now: Timestamp,
    zone: Zone,
) -> (InTheAnswer<'_>, Option<String>) {
    let question = &row.question;
    if let Some(given) = &row.mine
        && let Some((says, is)) = mine(question, given, now, zone)
    {
        return (InTheAnswer::Mine(given, says), Some(is));
    }
    match &row.is {
        RowIs::Open { standing: is, .. } => {
            let says = recommended(question).map_or(InTheAnswer::Nothing, InTheAnswer::Recommended);
            let when = standing(*is, now).map(|(does, so_long)| match so_long.is_empty() {
                true => does.to_owned(),
                false => so_long,
            });
            (says, when)
        }
        RowIs::Left => (InTheAnswer::Nothing, None),
        RowIs::Decided(ended) => {
            let came = InTheAnswer::CameOfIt(outcome(question, ended));
            (came, Some(answered_at(ended, zone)))
        }
    }
}

/// What came of a question, on its row, in a few words. [`without_an_answer`] says it in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// This is what I answered.
    Answered(String),
    /// I may have, and nobody knows it or with what.
    NotKnown(String),
    NotAnswered(String),
}

pub fn outcome(question: &Question, ended: &Ended) -> Outcome {
    let not_known = |says: &str| Outcome::NotKnown(says.to_owned());
    let not_answered = |says: &str| Outcome::NotAnswered(says.to_owned());
    if !ended.changes.is_empty() {
        return Outcome::Answered(said_in_a_row(question, ended.given()));
    }
    match (&ended.how, &ended.sent) {
        (How::Answered | How::InItsMailbox | How::InItsTerminal { given: Some(_) }, _) => {
            let said = said_in_a_row(question, ended.given());
            Outcome::Answered(match said.is_empty() {
                true => ended_by(ended).to_owned(),
                false => said,
            })
        }
        (How::InItsTerminal { given: None }, _) => not_known("Answered in its terminal"),
        (How::WentOn, None) => not_answered("Not answered, it went on"),
        (How::AskerGone, None) => not_answered("Not answered, its agent is gone"),
        (How::WentOn, Some(_)) => not_known("Answered, and it went on without it"),
        (How::NotKnown | How::AskerGone, Some(_)) => not_known("Answered, not known if taken"),
        (How::NotKnown, None) => not_known("It went on, not known if answered"),
        (How::Unknown, _) => not_known("Over, and not known how"),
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

/// When it was answered, under the day on which it ended: with its own day when that is another one.
pub fn answered_at(ended: &Ended, zone: Zone) -> String {
    moment(ended.answered_at(), ended.at, zone)
}

/// What [`Ended::answered_at`] is called. While another answer is on its way, that is the time of the one before.
pub fn answered_as(row: &RowView, ended: &Ended) -> &'static str {
    match (row.another, &row.mine) {
        (Another::IsWritten, _) | (_, Some(_)) => "Your answer before",
        (Another::NotOffered | Another::Offered, None) => ended_by(ended),
    }
}

/// How it ended, as the name of [`Ended::answered_at`].
fn ended_by(ended: &Ended) -> &'static str {
    if !ended.changes.is_empty() {
        return "You changed your answer";
    }
    match ended.how {
        How::Answered | How::InItsMailbox => "Answered",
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
pub fn day(at: Timestamp, now: Timestamp, zone: Zone) -> String {
    words::day(at, now, zone, |days| {
        let format = if days < 7 { "%A" } else { "%-d %B %Y" };
        zone.at(at).format(format).to_string()
    })
}

pub fn time(at: Timestamp, zone: Zone) -> String {
    let at = zone.at(at);
    at.format("%H:%M").to_string()
}

/// That nobody can say that nothing is open, and a quieter line under it.
pub fn not_known(what: NotKnown, now: Timestamp, zone: Zone) -> (&'static str, String) {
    let since = |as_of: Option<Timestamp>| match as_of {
        Some(at) => format!("What came since {} is not known.", moment(at, now, zone)),
        None => "What waits for you is not known.".to_owned(),
    };
    match what {
        NotKnown::NotSaidYet => ("Asking what waits for you…", String::new()),
        NotKnown::NotServed => ("This daemon does not serve questions yet.", String::new()),
        NotKnown::Connecting { as_of } => ("Connecting to the daemon.", since(as_of)),
        NotKnown::NoDaemon { as_of } => ("No daemon answers now.", since(as_of)),
        NotKnown::TooLarge { as_of } => (
            "The daemon says more questions at once than this app takes.",
            since(as_of),
        ),
    }
}

/// The same over what is shown, which may have changed.
pub fn may_be_old(why: NotKnown, now: Timestamp, zone: Zone) -> String {
    let (says, under) = not_known(why, now, zone);
    format!("{says} {under}")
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
    said_with(question, given, without_marks, on_one_line)
}

/// The same on a row, which has my own words in quotation marks.
fn said_in_a_row(question: &Question, given: &[PartGiven]) -> String {
    let quoted = |words: &str| format!("“{}”", in_a_row(words));
    said_with(Some(question), given, answer_in_a_row, quoted)
}

fn said_with(
    question: Option<&Question>,
    given: &[PartGiven],
    answer: impl Fn(&QuestionText) -> String,
    my_words: impl Fn(&str) -> String,
) -> String {
    let (answer, my_words) = (&answer, &my_words);
    let parts = question.map(Question::parts).unwrap_or_default();
    let says = given.iter().enumerate().flat_map(|(at, given)| {
        let choices = parts.get(at).map(|it| it.choices.as_slice());
        let answers = given.answers.iter().map(move |number| {
            let choice = choices.and_then(|it| it.get(number.checked_sub(1)?));
            choice.map_or_else(|| format!("answer {number}"), |it| answer(&it.answer))
        });
        answers.chain(given.words.iter().map(|it| my_words(it.as_str())))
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

/// Why another answer was not sent, with what it was. The one before counts still.
pub fn not_changed(question: Option<&Question>, given: &[PartGiven], reason: &str) -> String {
    let reason = reason.trim_end_matches('.');
    format!("{reason}. You said: “{}”", said(question, given))
}

/// Why a question waits no more, as far as the daemon says it.
pub fn left(over: Option<&Over>) -> &'static str {
    match over.map(|it| &it.how) {
        Some(api::How::Answered) => "It was answered, and its agent has that.",
        Some(api::How::InItsMailbox) => "It was answered, and no agent ran there to read that.",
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
    zone: Zone,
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
        _ => said_in_a_row(question, &mine.given),
    };
    Some((says, is))
}

/// How many characters of my own words the top of the window has. An answer that I chose is there whole.
const OWN_WORDS_AT_MOST: usize = 60;

/// What I said, in the line that tells of it wherever I am.
pub fn leaves(leaves: &Leaves) -> String {
    let my_words = |words: &str| format!("“{}”", at_most(OWN_WORDS_AT_MOST, &in_a_row(words)));
    said_with(
        Some(&leaves.question),
        &leaves.mine.given,
        answer_in_a_row,
        my_words,
    )
}

/// How many more did not leave yet, after the one that the line tells of.
pub fn and_others(leaves: &Leaves) -> Option<String> {
    (leaves.others > 0).then(|| format!("and {} more", leaves.others))
}

/// How my answer stands, under the question.
pub fn how_mine_stands(mine: &AnswerIs, now: Timestamp, zone: Zone) -> String {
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

/// The same in so few words that what I said has room next to it.
pub fn how_mine_stands_in_short(mine: &AnswerIs, now: Timestamp, zone: Zone) -> String {
    match mine {
        AnswerIs::Held(Holds::Until(at)) => format!("{} s", seconds(*at, now)),
        AnswerIs::Held(Holds::NotHeard | Holds::NotKnown) => "Not sent yet".to_owned(),
        AnswerIs::MayBeSent { .. } => "It may have been sent".to_owned(),
        AnswerIs::OnItsWay | AnswerIs::Sent | AnswerIs::Dropped | AnswerIs::Later { .. } => {
            how_mine_stands(mine, now, zone)
        }
    }
}

/// How many whole seconds are left until `at`.
fn seconds(at: Timestamp, now: Timestamp) -> i64 {
    ((at - now).num_milliseconds().max(0) + 999) / 1000
}

pub(crate) fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `command` on one line, with a mark where each of its lines ended: with a space there, two commands read as one.
fn command_on_one_line(command: &str) -> String {
    let lines = command.split(['\n', '\r']).map(on_one_line);
    let lines: Vec<String> = lines.filter(|it| !it.is_empty()).collect();
    lines.join(" ⏎ ")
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
