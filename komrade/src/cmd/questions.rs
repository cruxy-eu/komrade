//! `komrade questions` and `komrade answer`: what agents ask me, and my answer.
//!
//! The daemon makes the list. This prints it, with what an agent wrote behind `>`, so that none of it looks like a line of
//! komrade.

mod delete;
mod log;

use std::collections::BTreeSet;
use std::time::Duration;

use chrono::{Local, Utc};
use clap::Args;
use komrade_agents::{LineWidth, quoted_cell};
use komrade_control_api::StreamMessage;
use komrade_control_client::{LiveStream, SendError, StreamError};
use komrade_machine::prelude::*;
use komrade_questions_client::{
    Advice, Answer, AnswerError, Answered, AnsweredWhere, Asked, Asker, CodeFrom, CodeLines,
    CodePiece, CodeShown, Facts, How, InTerminal, Keeping, LogPage, OneQuestion, OpenQuestion,
    OpenQuestions, Over, Part, PartGiven, Pick, Question, QuestionId, QuestionText, Questions,
    QuestionsChange, Standing, StandsStillOn, Terminals, Timestamp, Undoing,
};
use serde::Serialize;
use tokio::time::Instant;

pub use delete::{DeleteQuestionArgs, delete_question};

use crate::cmd::Heard;
use crate::cmd::radio::{ago, line_width};
use crate::error::CmdError;
use crate::live::TextOrJson;
use crate::local_daemon::asking::{Asks, as_who_asks};
use crate::local_daemon::{ControlPlane, SocketArgs};

/// How long the agent has to take an answer. Its hook waits for it, so it does at once when it is there.
const TAKEN_WITHIN: Duration = Duration::from_secs(5);

/// Arguments for `komrade questions`.
#[derive(Args)]
pub struct QuestionsArgs {
    /// Print this question alone, open or over, by its whole ID
    #[arg(value_name = "QUESTION", conflicts_with = "over")]
    pub question: Option<QuestionId>,

    /// Print the last 50 questions that are over instead, each with what was answered, or that nothing was
    #[arg(long)]
    pub over: bool,

    /// Print those that ended before this question, by its whole ID
    #[arg(long, value_name = "QUESTION", requires = "over")]
    pub before: Option<QuestionId>,

    /// Output format
    #[arg(short, long, value_enum, default_value = "text")]
    pub output: TextOrJson,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade answer`.
#[derive(Args)]
pub struct AnswerArgs {
    /// The question, as `q-4k2m9x7a`, or any other beginning of its ID that no other open one has
    pub question: String,

    /// The answer to each part, in their order: a number, `1,3` for several, your own words in quotes, or both, as
    /// `2: but not today`
    #[arg(required = true, value_name = "ANSWER", allow_hyphen_values = true)]
    pub answers: Vec<String>,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Print what waits for me.
pub async fn questions(args: QuestionsArgs) -> Result<(), CmdError> {
    let daemon = as_who_asks(args.daemon, Asks::from_env()?).await?;
    if let Some(id) = args.question {
        let one = log::one(&daemon, id).await?;
        return print(args.output, &one, |it| one_text(it, Utc::now()));
    }
    if args.over {
        let page = log::read(&daemon, args.before).await?;
        return print(args.output, &page, |it| log::text(it, &Local));
    }
    let list = daemon.questions().list().await;
    let list = list.map_err(|error| unread(&daemon, &error))?;
    print(args.output, &list, |it| {
        list_text(it, Utc::now(), line_width())
    })
}

fn print<T: Serialize>(
    output: TextOrJson,
    what: &T,
    text: impl FnOnce(&T) -> String,
) -> Result<(), CmdError> {
    let printed = match output {
        TextOrJson::Text => text(what),
        TextOrJson::Json => {
            serde_json::to_string(what).or_raise(|| CmdError::failed("It has no JSON"))?
        }
    };
    println!("{printed}");
    Ok(())
}

/// Answer one question, and see whether its agent takes that.
pub async fn answer(args: AnswerArgs) -> Result<Heard, CmdError> {
    let daemon = as_who_asks(args.daemon, Asks::from_env()?).await?;
    let (said, heard) = answered(&daemon, &args.question, &args.answers, TAKEN_WITHIN).await?;
    println!("{said}");
    Ok(heard)
}

async fn answered(
    daemon: &ControlPlane,
    typed: &str,
    answers: &[String],
    within: Duration,
) -> Result<(String, Heard), CmdError> {
    let questions = daemon.questions();
    // It is followed before it is answered, so that the end of it is not missed.
    let stream = questions.follow().await;
    let mut stream = stream.map_err(|error| unread(daemon, &error))?;
    let list = questions.list().await;
    let list = list.map_err(|error| unread(daemon, &error))?;
    let question = meant(&list, typed)?;
    let given = match &question.question.asked {
        Asked::Choice { parts } => given(parts, answers)?,
        // The daemon says that it takes none.
        Asked::Unknown => Vec::new(),
    };
    let id = question.question.id.clone();
    let answer = Answer {
        id,
        given,
        instead_of: None,
    };
    let answered = questions.answer(answer).await;
    let answered = answered.map_err(|error| match &error {
        SendError::NotProven { reason } => not_known_who_asks(Some(reason)),
        error => daemon.unsent(error),
    })?;
    let answered = answered.map_err(|refused| not_answered(&refused))?;
    let answered = match answered {
        Answered::Open { question } => question,
        // Only one that takes the place of another answer is that.
        Answered::Changed { .. } | Answered::Unknown => {
            return Ok(("You answered.".to_owned(), Heard::Done));
        }
    };
    let sent = sent_text(&answered);
    let id = &answered.question.id;
    let Left { over, keeping } = left(&mut stream, id, Instant::now() + within).await;
    let not_kept = not_kept(&keeping).map_or_else(String::new, |it| format!("\n{it}"));
    match over {
        Some(over) => match over.how {
            How::Answered => Ok((
                format!("{sent}\nThe agent has your answer.{not_kept}"),
                Heard::Done,
            )),
            How::InItsMailbox => Ok((
                format!(
                    "{sent}\nNo agent of komrade runs in its session, so your answer waits there as mail for one that \
                     starts.{not_kept}"
                ),
                Heard::Done,
            )),
            How::NotKnown => bail!(CmdError::failed(format!(
                "{sent}\nIts agent went on, and whether it took that is not known.{not_kept}"
            ))),
            How::AskerGone => bail!(CmdError::failed(format!(
                "{sent}\nIts agent runs no more, and whether it took that is not known.{not_kept}"
            ))),
            how => bail!(CmdError::failed(format!(
                "Your answer came too late: {}.",
                ended(&how)
            ))),
        },
        None => Ok((
            format!(
                "{sent}\nYour answer is there, and the agent has not taken it yet. `komrade questions` says whether it does. \
                 {}{not_kept}",
                not_taken_yet(&question.question)
            ),
            Heard::NothingInTime,
        )),
    }
}

/// How many characters of a commit are printed.
const SHORT_COMMIT: usize = 7;

/// How many characters of an ID have to be typed, without its `q-`. A slip of the finger answers no question.
const TYPED_AT_LEAST: usize = 4;

/// Where the answer goes, or its agent still asks.
fn not_taken_yet(question: &Question) -> String {
    match question.standing {
        Standing::WorksOn => {
            "Its agent works on. When no command of it waits, it gets the answer as mail."
                .to_owned()
        }
        Standing::StandsStill | Standing::Unknown => format!(
            "It may still ask in its terminal: {}",
            opened_by(&question.asker)
        ),
    }
}

/// The open question that somebody means who typed this beginning of its ID.
fn meant<'a>(list: &'a OpenQuestions, typed: &str) -> Result<&'a OpenQuestion, CmdError> {
    let characters = typed.strip_prefix("q-").unwrap_or(typed);
    if characters.chars().count() < TYPED_AT_LEAST {
        bail!(CmdError::failed(format!(
            "Nothing was sent: `{typed}` is too short for the ID of a question. Type at least {TYPED_AT_LEAST} of its \
             characters after the `q-`. `komrade questions` has what is open."
        )));
    }
    let open = list.questions.iter();
    let open: Vec<_> = open
        .filter(|it| it.question.id.begins_with(typed))
        .collect();
    if let [one] = open[..] {
        return Ok(one);
    }
    if !open.is_empty() {
        let ids: Vec<_> = open
            .iter()
            .map(|it| format!("  {}", it.question.id))
            .collect();
        bail!(CmdError::failed(format!(
            "Nothing was sent: {} begin with `{typed}`. Type more of the one you mean:\n{}",
            counted(open.len(), "open question"),
            ids.join("\n")
        )));
    }
    // The last of them ended last.
    let mut over = list.over.iter().rev();
    bail!(CmdError::failed(
        match over.find(|it| it.question.id.begins_with(typed)) {
            Some(over) => format!("Nothing was sent: {}.", ended(&over.how)),
            None => format!(
                "Nothing was sent: there is no question `{typed}`. `komrade questions` has what is open."
            ),
        }
    ))
}

/// What was sent to each part, as the agent wrote the answers: a number that was mistyped is seen here.
fn sent_text(open: &OpenQuestion) -> String {
    let (Asked::Choice { parts }, Some(sent)) = (&open.question.asked, &open.sent) else {
        return "You answered.".to_owned();
    };
    let mut lines = vec!["You answered:".to_owned()];
    for (part, given) in parts.iter().zip(&sent.given) {
        given_lines(part, given, &mut lines);
    }
    lines.join("\n")
}

/// An answer to `part` as its agent wrote it, and my own words.
fn given_lines(part: &Part, given: &PartGiven, lines: &mut Vec<String>) {
    for (number, choice) in (1..).zip(&part.choices) {
        if given.answers.contains(&number) {
            lines.push(quoted(&format!("  {number:>2} "), choice.answer.as_str()));
        }
    }
    if let Some(words) = &given.words {
        lines.extend(words.as_str().lines().map(|line| quoted("     ", line)));
    }
}

/// What was heard after an answer.
struct Left {
    /// How the question ended, when it did.
    over: Option<Over>,
    keeping: Keeping,
}

/// How the question `id` ended, when it does `until` then, and whether what is decided is kept.
///
/// That its agent went on, or is gone, may be heard a moment before what its dialog ended with, so more is waited for after
/// that.
async fn left(stream: &mut LiveStream<Questions>, id: &QuestionId, until: Instant) -> Left {
    let mut heard = Left {
        over: None,
        keeping: Keeping::Kept,
    };
    while let Ok(Ok(message)) = tokio::time::timeout_at(until, stream.next()).await {
        match message {
            StreamMessage::Change(change) => match change.change {
                QuestionsChange::QuestionLeft { over } if over.question.id == *id => {
                    heard.over = Some(*over);
                }
                QuestionsChange::KeepingChanged { keeping } => heard.keeping = keeping,
                _ => {}
            },
            StreamMessage::Snapshot(snapshot) => {
                heard.over = snapshot.state.over(id).cloned().or(heard.over);
                heard.keeping = snapshot.state.keeping;
            }
            _ => {}
        }
        if heard
            .over
            .as_ref()
            .is_some_and(|it| says_with_what(&it.how))
        {
            break;
        }
    }
    heard
}

/// Whether that is the last thing to be heard of a question. Of one whose agent went on or is gone it may still be said what
/// its dialog ended with.
fn says_with_what(how: &How) -> bool {
    match how {
        How::Answered
        | How::InItsMailbox
        | How::InItsTerminal { .. }
        | How::WentOn
        | How::Unknown => true,
        How::NotKnown | How::AskerGone => false,
    }
}

/// The answers as they were typed, one for each part.
fn given(parts: &[Part], answers: &[String]) -> Result<Vec<PartGiven>, CmdError> {
    if parts.len() != answers.len() {
        bail!(CmdError::failed(format!(
            "The question has {}, and {} given. Give one answer for each part, and own words in quotes.",
            counted(parts.len(), "part"),
            match answers.len() {
                1 => "1 answer is".to_owned(),
                count => format!("{count} answers are"),
            }
        )));
    }
    let given = parts.iter().zip(answers);
    Ok(given
        .map(|(part, answer)| part_given(part, answer))
        .collect())
}

/// Numbers, own words, or numbers with own words behind a colon and a space: `2:30` is a time, and no answer 2. Where there is nothing to choose from, all of it is words.
fn part_given(part: &Part, answer: &str) -> PartGiven {
    let only_words = |words: &str| PartGiven {
        answers: BTreeSet::new(),
        words: Some(QuestionText::new(words)),
    };
    if part.choices.is_empty() {
        return only_words(answer);
    }
    let (numbers, words) = match answer.split_once(": ") {
        Some((numbers, words)) => (numbers, Some(words.trim())),
        None => (answer, None),
    };
    let numbers = numbers.split(',').map(|it| it.trim().parse());
    match numbers.collect::<std::result::Result<BTreeSet<usize>, _>>() {
        Ok(answers) => PartGiven {
            answers,
            words: words.map(QuestionText::new),
        },
        Err(_) => only_words(answer),
    }
}

fn not_answered(refused: &AnswerError) -> CmdError {
    CmdError::failed(match refused {
        AnswerError::NotYours => return for_the_user_alone(),
        AnswerError::Answered { given, .. } => {
            format!(
                "Nothing was sent: you answered it already, with {}, and its agent was told.",
                in_numbers(given)
            )
        }
        AnswerError::Over { how, .. } => format!("Nothing was sent: {}.", ended(how)),
        refused => format!("Nothing was sent: {refused}. `komrade questions` has what is open."),
    })
}

fn for_the_user_alone() -> CmdError {
    CmdError::failed(
        "What agents ask is for the user alone, and a session asks here, or something that its agent runs. The user \
         answers in another terminal, outside of the sessions of komrade, or in HQ.",
    )
}

/// The daemon refused whoever asks, because it does not know them. It says why, but for a stream, and writes that into its
/// log.
fn not_known_who_asks(reason: Option<&str>) -> CmdError {
    let reason = reason.map_or_else(
        || "the log of the daemon says why".to_owned(),
        ToOwned::to_owned,
    );
    CmdError::failed(format!(
        "Komrade cannot find out who asks here, and what agents ask is for the user alone: {reason}. Try it in another \
         terminal, outside of the sessions of komrade, or in HQ."
    ))
}

fn unread(daemon: &ControlPlane, error: &StreamError) -> CmdError {
    match error {
        StreamError::NotAllowed => for_the_user_alone(),
        StreamError::NotProven => not_known_who_asks(None),
        error => daemon.unread(error),
    }
}

/// How a question ended, with what I answered when its agent does not say that it took that.
fn over_text(over: &Over) -> String {
    let ended = how_it_ended(over);
    match over.changes.last() {
        Some(change) => format!(
            "{ended}; you changed your answer to {} later",
            in_numbers(&change.sent.given)
        ),
        None => ended,
    }
}

fn how_it_ended(over: &Over) -> String {
    match (&over.how, &over.sent) {
        (How::NotKnown | How::AskerGone, Some(sent)) => format!(
            "you answered {}, and whether its agent took that is not known",
            in_numbers(&sent.given)
        ),
        (How::WentOn, Some(sent)) => format!(
            "you answered {}, and its agent went on without it",
            in_numbers(&sent.given)
        ),
        (how, _) => ended(how),
    }
}

/// How a question ended, as the rest of a sentence.
fn ended(how: &How) -> String {
    match how {
        How::Answered => "its agent has your answer".to_owned(),
        How::InItsMailbox => {
            "your answer waits as mail in its session, where no agent of komrade ran".to_owned()
        }
        How::InItsTerminal { given: Some(given) } => {
            format!(
                "it was answered in its terminal, with {}",
                in_numbers(given)
            )
        }
        How::InItsTerminal { given: None } => {
            "it was answered in its terminal, and with what is not known".to_owned()
        }
        How::WentOn => "its agent went on without an answer".to_owned(),
        How::NotKnown => {
            "its agent went on, and whether you answered in its terminal is not known".to_owned()
        }
        How::AskerGone => "its agent runs no more".to_owned(),
        How::Unknown => "it is over, in a way that this komrade does not know".to_owned(),
    }
}

/// An answer without its words: `2`, `1, 3`, or `your own words`.
fn in_numbers(given: &[PartGiven]) -> String {
    let part = |it: &PartGiven| {
        let numbers: Vec<_> = it.answers.iter().map(ToString::to_string).collect();
        match (numbers.is_empty(), &it.words) {
            (true, _) => "own words".to_owned(),
            (false, None) => numbers.join(","),
            (false, Some(_)) => format!("{} and own words", numbers.join(",")),
        }
    };
    let parts: Vec<_> = given.iter().map(part).collect();
    parts.join("; ")
}

fn counted(count: usize, what: &str) -> String {
    match count {
        1 => format!("1 {what}"),
        count => format!("{count} {what}s"),
    }
}

fn one_text(one: &OneQuestion, now: Timestamp) -> String {
    match one {
        OneQuestion::Open { question } => {
            let mut lines = Vec::new();
            question_lines(question, now, &mut lines);
            lines.join("\n")
        }
        OneQuestion::Over { over } => {
            let page = LogPage {
                questions: vec![(**over).clone()],
                ..LogPage::default()
            };
            log::text(&page, &Local)
        }
        OneQuestion::Unreadable { reason } => {
            format!("It is kept and cannot be read: {reason}.")
        }
        OneQuestion::Unknown => "This komrade does not know what became of it.".to_owned(),
    }
}

fn list_text(list: &OpenQuestions, now: Timestamp, width: LineWidth) -> String {
    let mut lines = Vec::new();
    if list.questions.is_empty() && list.in_terminals.is_empty() {
        let is_known = list.terminals == Terminals::Known && list.unreadable.is_empty();
        lines.push(match is_known {
            true => "No agent waits for you.".to_owned(),
            false => "No agent is known to wait for you.".to_owned(),
        });
    }
    for question in &list.questions {
        question_lines(question, now, &mut lines);
        lines.push(String::new());
    }
    if let Some(first) = list.questions.first() {
        lines.push(format!(
            "Answer with `komrade answer {} 1`: a number, `1,3` for several, or your own words in quotes, once for each \
             part.",
            first.question.id.short()
        ));
    }
    if !list.unreadable.is_empty() {
        let questions = counted(list.unreadable.len(), "question");
        lines.push(format!("{questions} cannot be read by this komrade."));
    }
    if !list.in_terminals.is_empty() {
        lines.push("These ask in their terminals:".to_owned());
        for waits in &list.in_terminals {
            lines.push(in_terminal(waits, now));
            lines.extend(waits.wants.as_ref().map(|it| wanted(it, width)));
        }
    }
    if list.terminals == Terminals::NotKnown {
        lines.push(
            "What every agent does is not known, so more of them may ask in their terminals."
                .to_owned(),
        );
    }
    if !list.over.is_empty() {
        lines.push("These ended a moment ago:".to_owned());
        lines.extend(list.over.iter().map(|it| {
            let Question { id, asker, .. } = &it.question;
            format!("  {}  {}  {}", id.short(), who(asker), over_text(it))
        }));
    }
    lines.extend(not_kept(&list.keeping));
    lines.join("\n")
}

/// What I am told while nothing goes into the decision log.
fn not_kept(keeping: &Keeping) -> Option<String> {
    match keeping {
        Keeping::Kept => None,
        Keeping::NotKept { reason } => Some(format!(
            "What is asked and decided now is not kept: {reason}."
        )),
        Keeping::Unknown => Some(
            "This komrade does not know whether what is asked and decided now is kept.".to_owned(),
        ),
    }
}

fn question_lines(open: &OpenQuestion, now: Timestamp, lines: &mut Vec<String>) {
    let question = &open.question;
    lines.push(format!(
        "{}  {}  {}",
        question.id.short(),
        who(&question.asker),
        ago(now - question.asked_at)
    ));
    match &question.asked {
        Asked::Choice { parts } => {
            for (number, part) in (1..).zip(parts) {
                part_lines(part, (number, parts.len()), lines);
            }
        }
        Asked::Unknown => {
            lines.push("  This komrade does not know what it asks: update it.".to_owned());
        }
    }
    fact_lines(&question.facts, lines);
    code_lines(&question.code, lines);
    if let Some(sent) = &open.sent {
        lines.push(format!(
            "  You answered {}, and its agent does not have it yet.",
            in_numbers(&sent.given)
        ));
    }
    match open.answered {
        AnsweredWhere::Here => {}
        AnsweredWhere::InItsTerminal => lines.push(format!(
            "  It asks in its terminal alone: {}",
            opened_by(&question.asker)
        )),
    }
}

fn fact_lines(facts: &Facts, lines: &mut Vec<String>) {
    let said = [
        ("  This waits for it:", &facts.holds_up),
        ("  Without an answer:", &facts.without_an_answer),
    ];
    for (before, text) in said {
        if let Some(text) = text {
            lines.push(before.to_owned());
            lines.push(quoted("  ", text.as_str()));
        }
    }
    lines.extend(facts.undoing.map(|undoing| {
        let undoing = match undoing {
            Undoing::CanBeUndone => "Its agent says that it can be undone.",
            Undoing::Final => "Its agent says that it cannot be undone.",
            Undoing::Unknown => "This komrade does not know whether it can be undone: update it.",
        };
        format!("  {undoing}")
    }));
}

/// Where the code of a question is. The lines themselves are in the JSON.
fn code_lines(code: &[CodePiece], lines: &mut Vec<String>) {
    if !code.is_empty() {
        lines.push("  It is about this code:".to_owned());
    }
    for CodePiece {
        place,
        lines: of_it,
    } in code
    {
        let (count, shown) = match of_it {
            CodeLines::Here { text, shown } => (Some(text.len()), *shown),
            // Whether they are as in the file is told with the lines.
            CodeLines::LeftOut { count } => (Some(*count), CodeShown::Unknown),
            CodeLines::Unknown => (None, CodeShown::Unknown),
        };
        let first = place.first.get() as usize;
        let to = match count {
            Some(0 | 1) => String::new(),
            Some(count) => format!("-{}", first + count - 1),
            None => " and on".to_owned(),
        };
        let from = match &place.from {
            CodeFrom::Commit { commit } => {
                let short: String = commit.as_str().chars().take(SHORT_COMMIT).collect();
                format!("at {short}")
            }
            CodeFrom::NotCommitted => "not committed".to_owned(),
            CodeFrom::Unknown => "and where it was read this komrade does not know".to_owned(),
        };
        let repository = place.repository.as_ref();
        let repository = repository.map_or_else(String::new, |it| format!(", in {it}"));
        lines.push(quoted(
            "  ",
            &format!("{}:{first}{to}, {from}{repository}", place.path),
        ));
        match shown {
            CodeShown::AsRead | CodeShown::Unknown => {}
            CodeShown::Cleaned => lines.push(
                "  The file has characters there that cannot be shown, and its lines are without them."
                    .to_owned(),
            ),
        }
    }
}

fn part_lines(part: &Part, (number, of): (usize, usize), lines: &mut Vec<String>) {
    let wants = match (part.choices.is_empty(), part.pick) {
        (true, _) => "in your own words",
        (false, Pick::One) => "choose one",
        (false, Pick::Several) => "choose one or more",
    };
    lines.push(match of {
        1 => format!("  It asks, {wants}:"),
        _ => format!("  Part {number} of {of}, {wants}:"),
    });
    lines.extend(quoted_lines("  ", &part.text));
    if let Some(background) = &part.background {
        lines.push("  Its agent adds:".to_owned());
        lines.extend(quoted_lines("  ", background));
    }
    for (number, choice) in (1..).zip(&part.choices) {
        lines.push(quoted(&format!("  {number:>2} "), choice.answer.as_str()));
        if let Some(leads_to) = &choice.leads_to {
            lines.extend(quoted_lines("       ", leads_to));
        }
    }
    match &part.advice {
        None => {}
        Some(Advice::Recommends { answer, why: None }) => {
            lines.push(format!("  Its agent recommends {answer}."));
        }
        Some(Advice::Recommends {
            answer,
            why: Some(why),
        }) => {
            lines.push(format!("  Its agent recommends {answer}:"));
            lines.extend(quoted_lines("  ", why));
        }
        Some(Advice::Nothing { why }) => {
            lines.push("  Its agent recommends none:".to_owned());
            lines.extend(quoted_lines("  ", why));
        }
        Some(Advice::Unknown) => {
            lines.push("  This komrade does not know what it recommends: update it.".to_owned());
        }
    }
    if part.is_cut {
        lines.push("  There is more of it in its terminal.".to_owned());
    }
}

/// Each line of `text`, so that none of them reads as one of komrade.
fn quoted_lines(before: &str, text: &QuestionText) -> Vec<String> {
    let lines = text.as_str().lines();
    lines.map(|line| quoted(before, line)).collect()
}

/// `text` of an agent, one line of it.
fn quoted(before: &str, text: &str) -> String {
    format!("{before}> {text}").trim_end().to_owned()
}

fn in_terminal(waits: &InTerminal, now: Timestamp) -> String {
    let on = match waits.on {
        StandsStillOn::Question => "a question",
        StandsStillOn::Permission => "a permission",
        StandsStillOn::Login => "a login",
        StandsStillOn::Mail => "its mail, for which it could not be woken",
        StandsStillOn::NotSaid | StandsStillOn::Unknown => "something that its agent does not say",
    };
    format!(
        "  {}  {on}  {}  {}",
        who(&waits.asker),
        ago(now - waits.since),
        opened_by(&waits.asker)
    )
}

/// What an agent asks me to allow, on one line of its own that `width` cuts, with a mark where each of its lines ended:
/// with a space there, or `\n`, which a command may hold as text, two commands read as one.
fn wanted(wants: &QuestionText, width: LineWidth) -> String {
    const BEFORE: &str = "    ";
    /// Of `> …`, which says that there is something.
    const LEAST: usize = 3;
    let visible = |c: char| match c.is_control() {
        true => c.escape_default().to_string(),
        false => c.to_string(),
    };
    let lines = wants.as_str().split(['\n', '\r']);
    let lines = lines.map(|it| it.split_whitespace().collect::<Vec<_>>().join(" "));
    let lines: Vec<String> = lines.filter(|it| !it.is_empty()).collect();
    let text: String = lines.join(" ⏎ ").chars().map(visible).collect();
    let room = match width {
        LineWidth::Any => LineWidth::Any,
        LineWidth::Columns(columns) => {
            LineWidth::Columns(columns.saturating_sub(BEFORE.len()).max(LEAST))
        }
    };
    format!("{BEFORE}{}", quoted_cell(&text, room))
}

fn who(asker: &Asker) -> String {
    let session = asker
        .address
        .as_ref()
        .map_or_else(|| format!("session {}", asker.session), ToString::to_string);
    match &asker.helper {
        None => session,
        Some(_) => format!("a helper of {session}"),
    }
}

/// The command that goes to the terminal of `asker`.
fn opened_by(asker: &Asker) -> String {
    format!("`komrade session open {}`", asker.session)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use komrade_control_api::{Actor, RunId, Token};
    use komrade_control_server::{
        ControlPlane as Served, ControlServer, ControlServerConfiguration, NotProven, Proofs,
    };
    use komrade_kernel::SessionAddress;
    use komrade_questions as core;
    use komrade_questions_client::{DialogEnded, EndedWith, Speaker, Waited};
    use komrade_questions_server::{NoMail, QuestionsServer};
    use tokio::net::UnixListener;

    use super::*;
    use crate::local_daemon::tests::{at, soon};

    /// What its agent does is not known, until it went on.
    struct WentOn(Arc<AtomicBool>);

    impl core::Askers for WentOn {
        async fn still_asks(&self, _: &core::Asker) -> core::StillAsks {
            match self.0.load(Ordering::SeqCst) {
                true => core::StillAsks::WentOn,
                false => core::StillAsks::NotKnown,
            }
        }

        async fn refs(&self, _: Option<&SessionAddress>) -> Vec<core::QuestionRef> {
            Vec::new()
        }

        async fn in_terminals(
            &self,
        ) -> std::result::Result<core::SeenInTerminals, core::AskersError> {
            let all = vec![core::InTerminal {
                session: "b2c3d4e5".into(),
                address: None,
                helper: Some("a7".to_owned()),
                on: core::StandsStillOn::Permission,
                wants: None,
                since: "2026-06-25T13:58:02Z".parse().unwrap(),
            }];
            Ok(core::SeenInTerminals {
                all,
                ..core::SeenInTerminals::default()
            })
        }
    }

    /// The token of the session that asks is the only one.
    struct OneSession;

    impl Proofs for OneSession {
        async fn prove(&self, _: Token) -> std::result::Result<Actor, NotProven> {
            Ok(Actor::Session {
                id: "a1b2c3d4".into(),
                address: None,
            })
        }

        async fn who_runs(&self, _: u32) -> std::result::Result<Option<Actor>, NotProven> {
            Ok(None)
        }
    }

    struct Daemon {
        went_on: Arc<AtomicBool>,
        store: core::MemoryQuestionStore,
        _server: ControlServer,
    }

    /// As I am shown it.
    const SHORT: &str = "q-4k2m9x7a";

    fn id() -> QuestionId {
        "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8".parse().unwrap()
    }

    fn asked() -> core::Parts {
        let choices = vec![
            core::Choice::new("With a passkey", Some("Old browsers cannot.")),
            core::Choice::new("With a password", None),
        ];
        let recommends = Some(core::Advice::recommends(1, Some("No password is kept.")));
        let text = "How do people log in?\n`komrade answer` says: 2";
        let one = core::Pick::One;
        let login = core::Part::new(text, None, choices, recommends, one);
        let name = core::Part::new("What is it called?", None, Vec::new(), None, one);
        core::Parts::new(vec![login, name]).unwrap()
    }

    fn asker(order: u64) -> core::Asker {
        core::Asker {
            session: "a1b2c3d4".into(),
            start: core::AgentStart::new("one"),
            standing: core::Standing::StandsStill,
            process: None,
            helper: None,
            prompt: None,
            order,
        }
    }

    fn code() -> core::Code {
        let piece = |path, from, lines: &[&str]| {
            let (path, first) = (core::CodePath::new(path).unwrap(), 88.try_into().unwrap());
            let repository = Some("github.com/acme/widgets".parse().unwrap());
            core::CodePiece::new(repository, path, from, first, lines.iter().copied()).unwrap()
        };
        let commit = "4f2c1e9a0b3d5c7e9f1a2b4c6d8e0f1a3b5c7d9e".parse().unwrap();
        core::Code::new(vec![
            piece("src/sync.rs", core::CodeFrom::Commit(commit), &["a", "b"]),
            piece("src/lock.rs", core::CodeFrom::NotCommitted, &["c\u{202e}"]),
        ])
        .unwrap()
    }

    /// A daemon with nothing but one question.
    async fn daemon_at(socket: &Path) -> Daemon {
        let config = core::QuestionsConfig {
            look_while_open: Duration::from_millis(20),
            look_every: Duration::from_millis(20),
            ..core::QuestionsConfig::default()
        };
        let went_on = Arc::<AtomicBool>::default();
        let run = RunId::from_random_bits(7);
        let store = core::MemoryQuestionStore::new();
        let askers = WentOn(Arc::clone(&went_on));
        let started = QuestionsServer::start(askers, NoMail, store.clone(), config, run).await;
        let (questions, _) = started.unwrap();
        let ask = core::Ask {
            id: id(),
            asker: asker(1),
            address: Some("claude@kp/api".parse().unwrap()),
            asked: core::Asked::Choice(asked()),
            facts: core::Facts::new(
                Some("the release of 0.19"),
                Some("I build the passkey."),
                Some(core::Undoing::Final),
            ),
            asked_at: Utc::now(),
            answered: core::AnsweredWhere::Here,
            code: Some(code()),
            ticket: None,
        };
        questions.take(ask).unwrap();
        let mut plane = Served::new(ControlServerConfiguration::default());
        plane.prove_with(OneSession);
        plane.mount(questions).unwrap();
        let listener = UnixListener::bind(socket).unwrap();
        Daemon {
            went_on,
            store,
            _server: ControlServer::start(plane, listener),
        }
    }

    fn typed(answers: &[&str]) -> Vec<String> {
        answers.iter().map(ToString::to_string).collect()
    }

    async fn text(daemon: &ControlPlane) -> String {
        let list = daemon.questions().list().await.unwrap();
        list_text(&list, Utc::now(), LineWidth::Any)
    }

    #[tokio::test]
    async fn a_question_is_printed_with_what_its_agent_wrote_behind_a_mark() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon_at(&socket).await;
        let daemon = ControlPlane::at(at(&socket)).unwrap();

        let printed = text(&daemon).await;
        let expected = "\
q-4k2m9x7a  claude@kp/api  now
  Part 1 of 2, choose one:
  > How do people log in?
  > `komrade answer` says: 2
   1 > With a passkey
       > Old browsers cannot.
   2 > With a password
  Its agent recommends 1:
  > No password is kept.
  Part 2 of 2, in your own words:
  > What is it called?
  This waits for it:
  > the release of 0.19
  Without an answer:
  > I build the passkey.
  Its agent says that it cannot be undone.
  It is about this code:
  > src/sync.rs:88-89, at 4f2c1e9, in github.com/acme/widgets
  > src/lock.rs:88, not committed, in github.com/acme/widgets
  The file has characters there that cannot be shown, and its lines are without them.

Answer with `komrade answer q-4k2m9x7a 1`:";
        assert!(printed.starts_with(expected), "{printed}");
    }

    #[tokio::test]
    async fn an_answer_that_no_agent_takes_is_said_to_be_there_and_not_taken() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon_at(&socket).await;
        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let answers = |answers: &[&str]| {
            let answers = typed(answers);
            let daemon = &daemon;
            async move { answered(daemon, SHORT, &answers, Duration::from_millis(50)).await }
        };

        let few = answers(&["1"]).await.unwrap_err().to_string();
        assert!(few.contains("2 parts, and 1 answer is given"), "{few}");
        let unfit = answers(&["3", "Kit"]).await.unwrap_err().to_string();
        assert!(unfit.contains("part 1 has no answer 3"), "{unfit}");

        let (said, heard) = answers(&["2: for now", "Kit"]).await.unwrap();
        assert_eq!(heard, Heard::NothingInTime);
        assert!(said.contains("not taken it yet"), "{said}");
        let what = "You answered:\n   2 > With a password\n     > for now\n     > Kit\n";
        assert!(said.starts_with(what), "{said}");
        let printed = text(&daemon).await;
        let waits = "You answered 2 and own words; own words, and its agent does not have it yet.";
        assert!(printed.contains(waits), "{printed}");

        // Nobody was told, so it can be corrected.
        let (said, _) = answers(&["1", "Kit"]).await.unwrap();
        assert!(said.contains("1 > With a passkey"), "{said}");
        let token = Token::new("a1b2c3d4.5f0c").unwrap();
        let agent = ControlPlane::showing(at(&socket), token).unwrap();
        let told = agent.questions().wait_for_answer(id()).await.unwrap();
        assert!(matches!(told, Ok(Waited::Answered { .. })));
        let again = answers(&["2", "Kit"]).await.unwrap_err().to_string();
        assert!(again.contains("you answered it already"), "{again}");
    }

    #[tokio::test]
    async fn an_answer_that_its_agent_took_is_no_late_one_when_it_is_heard_first_that_it_went_on() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let daemon_of_it = daemon_at(&socket).await;
        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let answers = typed(&["2", "Kit"]);
        let within = Duration::from_secs(20);
        let answers = answered(&daemon, SHORT, &answers, within);

        let takes = async {
            let mine = daemon.questions();
            let given = loop {
                let list = mine.list().await.unwrap();
                let first = list.questions.first();
                if let Some(sent) = first.and_then(|it| it.sent.as_ref()) {
                    break sent.given.clone();
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            };
            daemon_of_it.went_on.store(true, Ordering::SeqCst);
            while mine.list().await.unwrap().over(&id()).is_none() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            let ended = DialogEnded {
                speaker: Speaker {
                    run: "one".to_owned(),
                    process: None,
                    helper: None,
                    prompt: None,
                    order: 2,
                },
                id: id(),
                at: Utc::now(),
                ended: EndedWith::Answer {
                    reads: given.into_iter().map(|it| vec![it]).collect(),
                },
            };
            let token = Token::new("a1b2c3d4.5f0c").unwrap();
            let agent = ControlPlane::showing(at(&socket), token).unwrap();
            agent.questions().dialog_ended(ended).await.unwrap()
        };
        let (answered, took) = soon(async { tokio::join!(answers, takes) }).await;

        took.unwrap();
        assert_eq!(answered.unwrap().1, Heard::Done);
        let decided = log::read(&daemon, None).await.unwrap();
        let printed = log::text(&decided, &Utc);
        assert!(
            printed.contains("  You answered:\n   2 > With a password"),
            "{printed}"
        );
        assert!(printed.contains("  You answered:\n     > Kit"), "{printed}");
    }

    #[tokio::test]
    async fn a_session_does_not_read_the_decision_log() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon_at(&socket).await;
        let token = Token::new("a1b2c3d4.5f0c").unwrap();
        let agent = ControlPlane::showing(at(&socket), token).unwrap();
        let refused = log::read(&agent, None).await.unwrap_err().to_string();
        assert!(refused.contains("for the user alone"), "{refused}");
    }

    #[tokio::test]
    async fn a_question_is_deleted_once_it_is_over_and_i_agreed() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let of_it = daemon_at(&socket).await;
        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let refused = delete::deleted(&daemon, id(), &|_| panic!("nobody is asked")).await;
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains("is open"), "{refused}");

        of_it.went_on.store(true, Ordering::SeqCst);
        while !daemon
            .questions()
            .list()
            .await
            .unwrap()
            .questions
            .is_empty()
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let asked = Mutex::new(String::new());
        let refuse = |it: &str| {
            it.clone_into(&mut asked.lock().unwrap());
            false
        };
        let said = delete::deleted(&daemon, id(), &refuse).await.unwrap();
        assert_eq!(said, "Aborted.");
        let asked = asked.into_inner().unwrap();
        assert!(asked.contains("How do people log in?"), "{asked}");
        assert!(asked.contains("has to be replaced"), "{asked}");
        assert!(log::one(&daemon, id()).await.is_ok(), "it is still there");

        // The archive has it after the first time, and the command can be repeated until it has not.
        of_it.store.fails("the disk is full");
        for agree in [true, false] {
            let refused = delete::deleted(&daemon, id(), &|_| agree).await;
            let refused = refused.unwrap_err().to_string();
            assert!(refused.contains("may still be in the archive"), "{refused}");
        }
        of_it.store.works_again();
        let said = loop {
            match delete::deleted(&daemon, id(), &|_| panic!("I agreed")).await {
                Ok(said) => break said,
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        };
        assert_eq!(said, "q-4k2m9x7a is deleted.");
        let gone = log::one(&daemon, id()).await.unwrap_err().to_string();
        assert!(gone.contains("there is no question"), "{gone}");
        let nobody = "q-77777777777777777777777777777777".parse().unwrap();
        let none = delete::deleted(&daemon, nobody, &|_| panic!("there is none")).await;
        let none = none.unwrap_err().to_string();
        assert!(none.contains("there is no question"), "{none}");
    }

    #[tokio::test]
    async fn an_answer_whose_agent_went_on_is_not_said_to_be_missing() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let of_it = daemon_at(&socket).await;
        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let answers = typed(&["2", "Kit"]);
        let within = Duration::from_millis(1);
        answered(&daemon, SHORT, &answers, within).await.unwrap();
        of_it.went_on.store(true, Ordering::SeqCst);
        let printed = loop {
            let printed = soon(text(&daemon)).await;
            if printed.contains("These ended a moment ago") {
                break printed;
            }
        };
        let expected = "you answered 2; own words, and whether its agent took that is not known";
        assert!(printed.contains(expected), "{printed}");
    }

    #[test]
    fn more_may_be_said_of_a_question_whose_agent_went_on_or_is_gone_and_of_no_other() {
        for how in [How::NotKnown, How::AskerGone] {
            assert!(!says_with_what(&how), "{how:?}");
        }
        for how in [
            How::Answered,
            How::InItsTerminal { given: None },
            How::WentOn,
            How::Unknown,
        ] {
            assert!(says_with_what(&how), "{how:?}");
        }
    }

    #[tokio::test]
    async fn a_question_is_meant_by_a_beginning_of_its_id_that_no_other_open_one_has() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = daemon_at(&socket).await;
        let daemon = ControlPlane::at(at(&socket)).unwrap();
        let mut list = daemon.questions().list().await.unwrap();
        for typed in [SHORT, "4k2m9x7a", "q-4k2m", id().as_str()] {
            assert_eq!(meant(&list, typed).unwrap().question.id, id(), "{typed}");
        }
        let refused = |list: &OpenQuestions, typed| meant(list, typed).unwrap_err().to_string();
        assert!(refused(&list, "q-zzzz").contains("there is no question `q-zzzz`"));
        for typed in ["", "q-", "4k2", "q-4k2"] {
            assert!(refused(&list, typed).contains("too short"), "{typed}");
        }

        let mut alike = list.questions[0].clone();
        alike.question.id = "q-4k2m9x7azzzzzzzzzzzzzzzzzzzzzzzz".parse().unwrap();
        list.questions.push(alike.clone());
        let two = refused(&list, SHORT);
        assert!(two.contains("2 open questions begin with"), "{two}");
        assert!(two.contains(alike.question.id.as_str()), "{two}");
        assert_eq!(meant(&list, "q-4k2m9x7ab").unwrap().question.id, id());

        // One that is over is in the way of none that is open.
        list.questions.pop();
        let over = |how| Over {
            changes: Vec::new(),
            question: alike.question.clone(),
            sent: None,
            how,
            at: Utc::now(),
        };
        list.over = vec![over(How::AskerGone), over(How::WentOn)];
        assert_eq!(meant(&list, SHORT).unwrap().question.id, id());
        list.questions.clear();
        assert!(refused(&list, SHORT).contains("went on without an answer"));
    }

    #[test]
    fn an_answer_is_numbers_words_or_both_and_only_words_where_nothing_is_to_choose() {
        let part = |choices: usize| Part {
            text: QuestionText::new("How long?"),
            title: None,
            background: None,
            choices: vec![
                komrade_questions_client::Choice {
                    answer: QuestionText::new("A day"),
                    leads_to: None,
                };
                choices
            ],
            advice: None,
            pick: Pick::Several,
            is_cut: false,
        };
        let given = |answers: &[usize], words: Option<&str>| PartGiven {
            answers: answers.iter().copied().collect(),
            words: words.map(QuestionText::new),
        };
        for (typed, expected) in [
            ("2", given(&[2], None)),
            ("1, 3", given(&[1, 3], None)),
            ("2: but not today", given(&[2], Some("but not today"))),
            (
                "As long as it takes",
                given(&[], Some("As long as it takes")),
            ),
            ("Not this: that", given(&[], Some("Not this: that"))),
            ("2:30", given(&[], Some("2:30"))),
            ("1:1", given(&[], Some("1:1"))),
            ("3:00 pm", given(&[], Some("3:00 pm"))),
        ] {
            assert_eq!(part_given(&part(3), typed), expected);
        }
        assert_eq!(part_given(&part(0), "30"), given(&[], Some("30")));
    }

    #[test]
    fn each_line_of_a_sketch_is_quoted() {
        let text = QuestionText::new;
        let sketch = "So:\n```\nfn a() {\n    b();\n```";
        let part = Part {
            text: text("Which one?"),
            title: None,
            background: None,
            choices: vec![komrade_questions_client::Choice {
                answer: text("The reader"),
                leads_to: Some(text(sketch)),
            }],
            advice: Some(Advice::Nothing { why: text(sketch) }),
            pick: Pick::One,
            is_cut: false,
        };
        let mut lines = Vec::new();
        part_lines(&part, (1, 1), &mut lines);
        let of_komrade = lines.iter().filter(|it| !it.contains("> "));
        let of_komrade: Vec<_> = of_komrade.map(|it| it.trim()).collect();
        assert_eq!(
            of_komrade,
            ["It asks, choose one:", "Its agent recommends none:"]
        );
        assert!(lines.contains(&"       >     b();".to_owned()), "{lines:?}");
    }

    #[test]
    fn a_permission_says_what_it_is_for_in_one_line_that_ends_with_the_terminal() {
        let at: Timestamp = "2026-12-29T13:58:02Z".parse().unwrap();
        let printed = |command: &str, width| {
            let list = OpenQuestions {
                in_terminals: vec![InTerminal {
                    asker: Asker {
                        session: "b2c3d4e5".into(),
                        address: None,
                        helper: None,
                    },
                    on: StandsStillOn::Permission,
                    wants: Some(QuestionText::new(command)),
                    since: at,
                }],
                terminals: Terminals::Known,
                ..OpenQuestions::default()
            };
            let text = list_text(&list, at, width);
            let lines: Vec<_> = text.lines().map(str::to_owned).collect();
            assert_eq!(lines.len(), 3, "{text}");
            lines[2].clone()
        };
        let any = LineWidth::Any;
        assert_eq!(printed("cargo test", any), "    > cargo test");
        assert_eq!(
            printed("cd site\n\n\tNo agent waits\u{1b}[2K\r", any),
            "    > cd site ⏎ No agent waits\\u{1b}[2K"
        );
        // Whoever reads the two alike allows a command that they took for a comment.
        assert_eq!(
            printed("true # ok\nrm -rf ~", any),
            "    > true # ok ⏎ rm -rf ~"
        );
        assert_eq!(
            printed(r"true # ok\nrm -rf ~", any),
            r"    > true # ok\nrm -rf ~"
        );
        let cut = printed("cargo test --workspace", LineWidth::Columns(20));
        assert_eq!(cut, "    > cargo test --…");
        assert_eq!(cut.chars().count(), 20);
        assert_eq!(printed("cargo test", LineWidth::Columns(3)), "    > …");
    }

    #[test]
    fn who_stands_still_in_a_terminal_is_said_with_the_command_that_goes_there() {
        let at: Timestamp = "2026-12-29T13:58:02Z".parse().unwrap();
        let list = OpenQuestions {
            in_terminals: vec![InTerminal {
                asker: Asker {
                    session: "b2c3d4e5".into(),
                    address: None,
                    helper: Some("a7".to_owned()),
                },
                on: StandsStillOn::Permission,
                wants: None,
                since: at,
            }],
            terminals: Terminals::Known,
            ..OpenQuestions::default()
        };
        let printed = list_text(&list, at + chrono::TimeDelta::minutes(3), LineWidth::Any);
        let line =
            "  a helper of session b2c3d4e5  a permission  3m ago  `komrade session open b2c3d4e5`";
        assert!(printed.contains(line), "{printed}");
        assert!(!printed.contains("No agent waits"), "{printed}");
        let nobody = |terminals| {
            let list = OpenQuestions {
                terminals,
                ..OpenQuestions::default()
            };
            list_text(&list, at, LineWidth::Any)
        };
        assert!(nobody(Terminals::Known).starts_with("No agent waits for you."));
        let not_known = nobody(Terminals::NotKnown);
        assert!(!not_known.contains("No agent waits"), "{not_known}");
        assert!(not_known.contains("more of them may ask"), "{not_known}");

        let unreadable = OpenQuestions {
            unreadable: vec![id()],
            terminals: Terminals::Known,
            ..OpenQuestions::default()
        };
        let printed = list_text(&unreadable, at, LineWidth::Any);
        let line = "\n1 question cannot be read by this komrade.";
        assert!(printed.ends_with(line), "{printed}");
        assert!(!printed.contains("No agent waits"), "{printed}");
    }
}
