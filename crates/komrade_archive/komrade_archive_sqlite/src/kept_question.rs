//! What the database keeps of a question, as a document of its own, and how it is read back.
//!
//! The ID of a question and when it ended stand in columns next to the document, and nowhere in it.
//!
//! No reason here says what somebody asked or answered. A field that this build does not know is an error: without it the
//! question may say something else.

use std::collections::BTreeSet;
use std::num::NonZeroU32;

use chrono::{DateTime, SecondsFormat, Utc};
use komrade_kernel::{
    CommitId, ItemNumber, QuestionId, Repository, SessionAddress, SessionId, TicketKey,
};
use komrade_questions::{
    Advice, AgentStart, Asked, Asker, Change, Choice, Code, CodeFrom, CodeLines, CodePath,
    CodePiece, Facts, Given, How, KeptQuestion, Line, OwnWords, Part, PartGiven, Parts, Pick,
    Question, QuestionRef, Reached, Sent, Standing, Undoing,
};
use serde::{Deserialize, Serialize};

use crate::document::place_of;

/// What is kept is no question that this build reads, or a question could not be written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum KeptQuestionError {
    #[error("it is no question: {reason}")]
    NotAQuestion { reason: String },
    #[error("the question `{id}` cannot be written: {reason}")]
    NotWritten { id: QuestionId, reason: String },
}

/// The columns of a question, but its ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QuestionRow {
    /// When it was over. The later of two moments is the greater text.
    pub(crate) over_at: Option<String>,
    /// The document.
    pub(crate) question: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    asker: KeptAsker,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    address: Option<SessionAddress>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    refs: Vec<KeptRef>,
    asked: KeptAsked,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    facts: Option<KeptFacts>,
    /// Since version 20.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    code: Vec<KeptPiece>,
    asked_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sent: Option<KeptSent>,
    /// Of one that is over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    how: Option<KeptHow>,
    /// What I answered after it was over. Since version 13.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    changes: Vec<KeptChange>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptChange {
    given: Vec<KeptPartGiven>,
    at: DateTime<Utc>,
    reached: KeptReached,
}

/// What the document of a question has when a [change](KeptChange) of it is still to be told, and no other: a quote in what
/// somebody wrote has a backslash before it.
pub(crate) const WAITS_TO_BE_TOLD: &str = r#""reached":"not-yet""#;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptReached {
    NotYet,
    ItsSession,
    ItsMailbox,
    Nobody,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptAsker {
    session: SessionId,
    start: String,
    standing: KeptStanding,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    process: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    helper: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    prompt: Option<String>,
    order: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptStanding {
    StandsStill,
    WorksOn,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum KeptRef {
    PullRequest {
        repository: Repository,
        number: ItemNumber,
    },
    Ticket {
        key: TicketKey,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum KeptAsked {
    Choice { parts: Vec<KeptPart> },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptPart {
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    background: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    choices: Vec<KeptChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    advice: Option<KeptAdvice>,
    pick: KeptPick,
    /// Whether something that its dialog shows is not here.
    #[serde(default, skip_serializing_if = "is_not")]
    is_cut: bool,
    /// Whether more than the end of a long text is not here.
    #[serde(default, skip_serializing_if = "is_not")]
    has_more: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum KeptAdvice {
    Recommends {
        answer: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    Nothing {
        why: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptFacts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    holds_up: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    without_an_answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    undoing: Option<KeptUndoing>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptPiece {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    repository: Option<Repository>,
    path: String,
    from: KeptFrom,
    /// The number of the first line.
    first: NonZeroU32,
    lines: Vec<String>,
    /// The lines do not show it any more.
    lines_are: KeptLines,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptLines {
    AsRead,
    Cleaned,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptFrom {
    Commit(CommitId),
    NotCommitted,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptUndoing {
    CanBeUndone,
    Final,
}

fn is_not(it: &bool) -> bool {
    !it
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptChoice {
    answer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    leads_to: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum KeptPick {
    One,
    Several,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptSent {
    given: Vec<KeptPartGiven>,
    at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeptPartGiven {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    answers: BTreeSet<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    words: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum KeptHow {
    Answered,
    InItsMailbox,
    InItsTerminal {
        /// `None` when it is not known with what.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        given: Option<Vec<KeptPartGiven>>,
    },
    WentOn,
    NotKnown,
    AskerGone,
}

fn kept_ref(of: &QuestionRef) -> KeptRef {
    match of {
        QuestionRef::PullRequest { repository, number } => KeptRef::PullRequest {
            repository: repository.clone(),
            number: *number,
        },
        QuestionRef::Ticket { key } => KeptRef::Ticket { key: key.clone() },
    }
}

fn question_ref(kept: KeptRef) -> QuestionRef {
    match kept {
        KeptRef::PullRequest { repository, number } => {
            QuestionRef::PullRequest { repository, number }
        }
        KeptRef::Ticket { key } => QuestionRef::Ticket { key },
    }
}

/// The row of `question`. The same question has the same row.
pub(crate) fn write(question: &KeptQuestion) -> Result<QuestionRow, KeptQuestionError> {
    let (sent, ended, changes) = match question {
        KeptQuestion::Open { sent, .. } => (sent.as_ref(), None, [].as_slice()),
        KeptQuestion::Over(over) => {
            let ended = Some((&over.how, &over.at));
            (over.sent.as_ref(), ended, over.changes.as_slice())
        }
    };
    let Question {
        id,
        asker,
        address,
        refs,
        asked,
        facts,
        code,
        asked_at,
    } = question.question();
    let document = Document {
        asker: asker_of(asker),
        address: address.clone(),
        refs: refs.iter().map(kept_ref).collect(),
        asked: match asked {
            Asked::Choice(parts) => KeptAsked::Choice {
                parts: parts.iter().map(part_of).collect(),
            },
        },
        facts: facts_of(facts),
        code: code.iter().flat_map(Code::iter).map(piece_of).collect(),
        asked_at: *asked_at,
        sent: sent.map(|Sent { given, at }| KeptSent {
            given: given_of(given),
            at: *at,
        }),
        how: ended.map(|(how, _)| match how {
            How::Answered => KeptHow::Answered,
            How::InItsMailbox => KeptHow::InItsMailbox,
            How::InItsTerminal { given } => KeptHow::InItsTerminal {
                given: given.as_ref().map(given_of),
            },
            How::WentOn => KeptHow::WentOn,
            How::NotKnown => KeptHow::NotKnown,
            How::AskerGone => KeptHow::AskerGone,
        }),
        changes: changes.iter().map(change_of).collect(),
    };
    let document = serde_json::to_string(&document);
    Ok(QuestionRow {
        over_at: ended.map(|(_, at)| at.to_rfc3339_opts(SecondsFormat::Nanos, true)),
        question: document.map_err(|error| KeptQuestionError::NotWritten {
            id: id.clone(),
            reason: place_of(&error),
        })?,
    })
}

/// The question `id`, of which `row` is the row.
pub(crate) fn read(id: QuestionId, row: &QuestionRow) -> Result<KeptQuestion, KeptQuestionError> {
    let document: Document =
        serde_json::from_str(&row.question).map_err(|error| not_a_question(place_of(&error)))?;
    let KeptAsked::Choice { parts } = document.asked;
    let parts = parts.into_iter().map(read_part).collect();
    let parts = Parts::new(parts).map_err(not_a_question)?;
    let sent = document.sent.map(|KeptSent { given, at }| {
        let given = read_given(&parts, given)?;
        Ok(Sent { given, at })
    });
    let changes = document.changes.into_iter();
    let changes = changes.map(|it| read_change(&parts, it));
    let changes = changes.collect::<Result<Vec<_>, _>>()?;
    let ended = match (document.how, &row.over_at) {
        (Some(how), Some(at)) => Some((read_how(&parts, how)?, read_moment(at)?)),
        (None, None) => None,
        (Some(_), None) => return Err(not_a_question("it ended, and not when")),
        (None, Some(_)) => return Err(not_a_question("it ended, and not how")),
    };
    let question = Question {
        id,
        asker: Asker {
            session: document.asker.session,
            start: AgentStart::new(document.asker.start),
            standing: match document.asker.standing {
                KeptStanding::StandsStill => Standing::StandsStill,
                KeptStanding::WorksOn => Standing::WorksOn,
            },
            process: document.asker.process,
            helper: document.asker.helper,
            prompt: document.asker.prompt,
            order: document.asker.order,
        },
        address: document.address,
        asked: Asked::Choice(parts),
        facts: document.facts.map(read_facts).unwrap_or_default(),
        code: read_code(document.code)?,
        refs: document.refs.into_iter().map(question_ref).collect(),
        asked_at: document.asked_at,
    };
    let question = KeptQuestion::new(question, sent.transpose()?, ended);
    let question = question.and_then(|it| it.with_changes(changes));
    question.map_err(not_a_question)
}

fn change_of(change: &Change) -> KeptChange {
    KeptChange {
        given: given_of(&change.sent.given),
        at: change.sent.at,
        reached: match change.reached {
            Reached::NotYet => KeptReached::NotYet,
            Reached::ItsSession => KeptReached::ItsSession,
            Reached::ItsMailbox => KeptReached::ItsMailbox,
            Reached::Nobody => KeptReached::Nobody,
        },
    }
}

fn read_change(parts: &Parts, change: KeptChange) -> Result<Change, KeptQuestionError> {
    let KeptChange { given, at, reached } = change;
    let given = read_given(parts, given)?;
    Ok(Change {
        sent: Sent { given, at },
        reached: match reached {
            KeptReached::NotYet => Reached::NotYet,
            KeptReached::ItsSession => Reached::ItsSession,
            KeptReached::ItsMailbox => Reached::ItsMailbox,
            KeptReached::Nobody => Reached::Nobody,
        },
    })
}

fn not_a_question(error: impl ToString) -> KeptQuestionError {
    KeptQuestionError::NotAQuestion {
        reason: error.to_string(),
    }
}

fn read_moment(at: &str) -> Result<DateTime<Utc>, KeptQuestionError> {
    let at = DateTime::parse_from_rfc3339(at);
    let at = at.map_err(|_| not_a_question("the moment at which it ended is none"))?;
    Ok(at.to_utc())
}

fn asker_of(asker: &Asker) -> KeptAsker {
    let Asker {
        session,
        start,
        standing,
        process,
        helper,
        prompt,
        order,
    } = asker;
    KeptAsker {
        session: session.clone(),
        start: start.as_str().to_owned(),
        standing: match standing {
            Standing::StandsStill => KeptStanding::StandsStill,
            Standing::WorksOn => KeptStanding::WorksOn,
        },
        process: *process,
        helper: helper.clone(),
        prompt: prompt.clone(),
        order: *order,
    }
}

/// `None` when nothing was said.
fn facts_of(facts: &Facts) -> Option<KeptFacts> {
    let text = |line: &Line| line.as_str().to_owned();
    (*facts != Facts::default()).then(|| KeptFacts {
        holds_up: facts.holds_up().map(text),
        without_an_answer: facts.without_an_answer().map(text),
        undoing: facts.undoing().map(|it| match it {
            Undoing::CanBeUndone => KeptUndoing::CanBeUndone,
            Undoing::Final => KeptUndoing::Final,
        }),
    })
}

fn piece_of(piece: &CodePiece) -> KeptPiece {
    KeptPiece {
        repository: piece.repository().cloned(),
        path: piece.path().as_str().to_owned(),
        from: match piece.from() {
            CodeFrom::Commit(commit) => KeptFrom::Commit(commit.clone()),
            CodeFrom::NotCommitted => KeptFrom::NotCommitted,
        },
        first: piece.first(),
        lines: piece.lines().map(str::to_owned).collect(),
        lines_are: match piece.lines_are() {
            CodeLines::AsRead => KeptLines::AsRead,
            CodeLines::Cleaned => KeptLines::Cleaned,
        },
    }
}

/// `None` when it is about no code.
fn read_code(pieces: Vec<KeptPiece>) -> Result<Option<Code>, KeptQuestionError> {
    if pieces.is_empty() {
        return Ok(None);
    }
    let piece = |it: KeptPiece| {
        let path = CodePath::new(&it.path).map_err(not_a_question)?;
        let from = match it.from {
            KeptFrom::Commit(commit) => CodeFrom::Commit(commit),
            KeptFrom::NotCommitted => CodeFrom::NotCommitted,
        };
        let lines = it.lines.iter().map(String::as_str);
        let piece = CodePiece::new(it.repository, path, from, it.first, lines);
        let piece = piece.map_err(not_a_question)?;
        Ok(match it.lines_are {
            KeptLines::AsRead => piece,
            KeptLines::Cleaned => piece.with_lines_cleaned_before(),
        })
    };
    let pieces = pieces.into_iter().map(piece).collect::<Result<_, _>>()?;
    Code::new(pieces).map(Some).map_err(not_a_question)
}

fn read_facts(facts: KeptFacts) -> Facts {
    Facts::new(
        facts.holds_up.as_deref(),
        facts.without_an_answer.as_deref(),
        facts.undoing.map(|it| match it {
            KeptUndoing::CanBeUndone => Undoing::CanBeUndone,
            KeptUndoing::Final => Undoing::Final,
        }),
    )
}

fn part_of(part: &Part) -> KeptPart {
    let text = |line: &Line| line.as_str().to_owned();
    let choice = |it: &Choice| KeptChoice {
        answer: text(it.answer()),
        leads_to: it.leads_to().map(text),
    };
    KeptPart {
        text: text(part.text()),
        title: part.title().map(text),
        background: part.background().map(text),
        choices: part.choices().iter().map(choice).collect(),
        advice: part.advice().map(|advice| match advice {
            Advice::Recommends { answer, why } => KeptAdvice::Recommends {
                answer: *answer,
                why: why.as_ref().map(text),
            },
            Advice::Nothing { why } => KeptAdvice::Nothing { why: text(why) },
        }),
        pick: match part.pick() {
            Pick::One => KeptPick::One,
            Pick::Several => KeptPick::Several,
        },
        is_cut: !part.is_whole(),
        has_more: part.has_more_in_its_dialog(),
    }
}

fn read_part(part: KeptPart) -> Part {
    let choices = part.choices.iter();
    let choices = choices.map(|it| Choice::new(&it.answer, it.leads_to.as_deref()));
    let read = Part::new(
        &part.text,
        part.title.as_deref(),
        choices.collect(),
        part.advice.and_then(|it| match it {
            KeptAdvice::Recommends { answer, why } => {
                Some(Advice::recommends(answer, why.as_deref()))
            }
            KeptAdvice::Nothing { why } => Advice::nothing(&why),
        }),
        match part.pick {
            KeptPick::One => Pick::One,
            KeptPick::Several => Pick::Several,
        },
    );
    let read = match &part.background {
        Some(background) => read.with_background(background),
        None => read,
    };
    // A text that was cut is cut again. It is not where a build has more room for it, and then something is missing still.
    if part.has_more || (part.is_cut && read.is_whole()) {
        read.with_more_in_its_dialog()
    } else {
        read
    }
}

fn given_of(given: &Given) -> Vec<KeptPartGiven> {
    let part = |PartGiven { answers, words }: &PartGiven| KeptPartGiven {
        answers: answers.clone(),
        words: words.as_ref().map(|it| it.as_str().to_owned()),
    };
    given.iter().map(part).collect()
}

fn read_given(asked: &Parts, given: Vec<KeptPartGiven>) -> Result<Given, KeptQuestionError> {
    let part = |KeptPartGiven { answers, words }| {
        let words = words.as_deref().map(OwnWords::new).transpose();
        Ok(PartGiven {
            answers,
            words: words.map_err(not_a_question)?,
        })
    };
    let given = given.into_iter().map(part);
    Given::to(asked, given.collect::<Result<_, _>>()?).map_err(not_a_question)
}

fn read_how(asked: &Parts, how: KeptHow) -> Result<How, KeptQuestionError> {
    Ok(match how {
        KeptHow::Answered => How::Answered,
        KeptHow::InItsMailbox => How::InItsMailbox,
        KeptHow::InItsTerminal { given } => How::InItsTerminal {
            given: given.map(|it| read_given(asked, it)).transpose()?,
        },
        KeptHow::WentOn => How::WentOn,
        KeptHow::NotKnown => How::NotKnown,
        KeptHow::AskerGone => How::AskerGone,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every question of [`examples`](komrade_questions_conformance::examples), one on each line, as it is kept.
    ///
    /// The form changed once after it came to main, when `standing` and the reason of an advice came: rows from before that
    /// are not read, since no release wrote any.
    const KEPT: &str = include_str!("kept_question.jsonl");

    #[test]
    fn a_question_is_kept_and_read_in_the_form_of_today() {
        let examples = komrade_questions_conformance::examples();
        assert_eq!(examples.len(), KEPT.lines().count());

        for (question, document) in examples.into_iter().zip(KEPT.lines()) {
            let is_over = matches!(question, KeptQuestion::Over(_));
            let row = QuestionRow {
                over_at: is_over.then(|| "2024-10-04T00:00:05.123456789Z".to_owned()),
                question: document.to_owned(),
            };
            assert_eq!(write(&question).as_ref(), Ok(&row));
            let id = question.question().id.clone();
            assert_eq!(read(id, &row), Ok(question));
        }
    }

    #[test]
    fn the_later_of_two_moments_is_the_greater_text() {
        let texts = [0, 5, 1_000, 999_999_999, 1_000_000_000].map(|nanoseconds| {
            let examples = komrade_questions_conformance::examples();
            let over = examples.into_iter().find_map(|it| match it {
                KeptQuestion::Over(over) => Some(over),
                KeptQuestion::Open { .. } => None,
            });
            let over = komrade_questions::Over {
                at: DateTime::from_timestamp_nanos(nanoseconds),
                ..over.expect("one that is over")
            };
            write(&KeptQuestion::Over(over)).unwrap().over_at
        });
        assert!(texts.is_sorted_by(|one, other| one < other), "{texts:?}");
    }

    const ASKED: &str = r#""asker":{"session":"a","start":"one","standing":"works-on","order":1},"asked":{"choice":{"parts":[{"text":"Secret?","choices":[{"answer":"secret"}],"pick":"one"}]}},"asked_at":"2026-12-29T13:58:02Z""#;

    fn read_with(rest: &str, over_at: Option<&str>) -> Result<KeptQuestion, KeptQuestionError> {
        let row = QuestionRow {
            over_at: over_at.map(str::to_owned),
            question: format!("{{{ASKED}{rest}}}"),
        };
        let id = "q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8".parse().unwrap();
        read(id, &row)
    }

    #[test]
    fn what_this_build_does_not_know_and_what_cannot_be_is_no_question() {
        let at = Some("2026-12-29T14:02:11.000000000Z");
        let answered = r#","sent":{"given":[{"answers":[1]}],"at":"2026-12-29T14:02:11Z"}"#;
        assert!(read_with(answered, None).is_ok());
        assert!(read_with("", None).is_ok());
        assert!(read_with(r#","how":"went-on""#, at).is_ok());

        for (rest, over_at) in [
            ("", at),
            (r#","how":"went-on""#, None),
            (r#","how":"went-on""#, Some("a secret")),
            (r#","how":"answered""#, at),
            (r#","how":"of-a-later-secret""#, at),
            (r#","how":"went-on","later":"secret""#, at),
            // The question has no second answer.
            (
                r#","how":{"in-its-terminal":{"given":[{"answers":[2]}]}}"#,
                at,
            ),
            (r#","sent":{"given":[],"at":"2026-12-29T14:02:11Z"}"#, None),
            (
                r#","code":[{"path":"../secret","from":"not-committed","first":1,"lines":["secret"],"lines_are":"as-read"}]"#,
                None,
            ),
            (
                r#","code":[{"path":"secret.rs","from":"not-committed","first":1,"lines":[],"lines_are":"as-read"}]"#,
                None,
            ),
            (
                r#","code":[{"path":"a.rs","from":"a-secret-place","first":1,"lines":["secret"],"lines_are":"as-read"}]"#,
                None,
            ),
        ] {
            let reason = read_with(rest, over_at).unwrap_err().to_string();
            assert!(!reason.contains("secret"), "{reason}");
        }
    }
}
