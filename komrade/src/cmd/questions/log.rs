//! `komrade questions --over`: the decision log, in parts.

use std::fmt::Display;

use chrono::TimeZone;
use komrade_control_client::SendError;
use komrade_machine::prelude::*;
use komrade_questions_client::{
    Asked, Change, How, LogPage, OneQuestion, Over, Part, QuestionId, QuestionRef, Reached,
    ReadLog, ReadLogError, ReadQuestionError,
};

use super::{
    code_lines, ended, for_the_user_alone, given_lines, not_kept, not_known_who_asks, quoted, who,
};
use crate::error::CmdError;
use crate::local_daemon::ControlPlane;

/// The last questions of the log, or those that ended before `before`.
pub(super) async fn read(
    daemon: &ControlPlane,
    before: Option<QuestionId>,
) -> Result<LogPage, CmdError> {
    let read = daemon.questions().read_log(ReadLog { before }).await;
    let read = read.map_err(|error| match &error {
        SendError::NotProven { reason } => not_known_who_asks(Some(reason)),
        error => daemon.unsent(error),
    })?;
    let page = read.map_err(|error| match error {
        ReadLogError::NotYours => for_the_user_alone(),
        error => CmdError::failed(format!("Nothing was read: {error}.")),
    })?;
    Ok(page)
}

/// The question `id`, open or over.
pub(super) async fn one(daemon: &ControlPlane, id: QuestionId) -> Result<OneQuestion, CmdError> {
    let read = read_one(daemon, id).await?;
    Ok(read.map_err(|error| not_read(&error))?)
}

/// What the daemon says of the question `id`.
pub(super) async fn read_one(
    daemon: &ControlPlane,
    id: QuestionId,
) -> Result<std::result::Result<OneQuestion, ReadQuestionError>, CmdError> {
    let read = daemon.questions().read_question(id).await;
    Ok(read.map_err(|error| match &error {
        SendError::NotProven { reason } => not_known_who_asks(Some(reason)),
        error => daemon.unsent(error),
    })?)
}

pub(super) fn not_read(error: &ReadQuestionError) -> CmdError {
    match error {
        ReadQuestionError::NotYours => for_the_user_alone(),
        ReadQuestionError::NoSuchQuestion { .. }
        | ReadQuestionError::NotRead { .. }
        | ReadQuestionError::Unknown => CmdError::failed(format!("Nothing was read: {error}.")),
    }
}

/// The questions by the day on which each ended, in the time of `zone`.
pub(super) fn text<Z: TimeZone>(page: &LogPage, zone: &Z) -> String
where
    Z::Offset: Display,
{
    let mut lines = Vec::new();
    let mut day = None;
    for over in &page.questions {
        let at = over.at.with_timezone(zone);
        if day.replace(at.date_naive()) != Some(at.date_naive()) {
            lines.push(at.format("%Y-%m-%d").to_string());
        }
        lines.push(format!(
            "{}  {}  {}",
            over.question.id.short(),
            at.format("%H:%M"),
            who(&over.question.asker)
        ));
        lines.extend(refers_to(&over.question.refs));
        question_lines(over, &mut lines);
        lines.push(String::new());
    }
    for unreadable in &page.unreadable {
        let (id, reason) = (unreadable.id.short(), &unreadable.reason);
        lines.push(format!("{id} is kept and cannot be read: {reason}."));
    }
    if page.questions.is_empty() && page.unreadable.is_empty() {
        lines.push("No question is in this part of the decision log.".to_owned());
    }
    if let Some(older) = &page.older {
        lines.push(format!(
            "`komrade questions --over --before {older}` prints those that ended before these."
        ));
    }
    lines.extend(not_kept(&page.keeping));
    lines.join("\n").trim_end().to_owned()
}

/// What a question is about. A kind that this komrade does not know is not said.
fn refers_to(refs: &[QuestionRef]) -> Option<String> {
    let named = refs.iter().filter_map(|it| match it {
        QuestionRef::PullRequest { repository, number } => {
            Some(format!("pull request {repository}#{number}"))
        }
        QuestionRef::Ticket { key } => Some(format!("ticket {key}")),
        QuestionRef::Unknown => None,
    });
    let named: Vec<_> = named.collect();
    (!named.is_empty()).then(|| format!("  About {}", named.join(", ")))
}

const NOBODY_READS: &str =
    "No agent of komrade ran in its session then, so that waits there as mail.";

fn question_lines(over: &Over, lines: &mut Vec<String>) {
    let sent = over.sent.as_ref().map(|it| it.given.as_slice());
    let (counts, too_late) = match &over.how {
        How::Answered | How::InItsMailbox => (sent.map(|it| ("You answered:", it)), None),
        How::InItsTerminal { given } => {
            let given = given.as_deref();
            (
                given.map(|it| ("It was answered in its terminal:", it)),
                sent,
            )
        }
        How::WentOn | How::NotKnown | How::AskerGone | How::Unknown => (None, sent),
    };
    let too_late = too_late.map(|it| ("You had answered from here:", it));
    match &over.question.asked {
        Asked::Choice { parts } => {
            for (index, part) in parts.iter().enumerate() {
                lines.extend(part.text.as_str().lines().map(|line| quoted("  ", line)));
                if part.is_cut {
                    lines.push("  Its dialog showed more, which is not kept.".to_owned());
                }
                for (by, given) in counts.iter().chain(&too_late) {
                    if let Some(given) = given.get(index) {
                        lines.push(format!("  {by}"));
                        given_lines(part, given, lines);
                    }
                }
                changes_lines(part, index, &over.changes, lines);
            }
        }
        Asked::Unknown => {
            lines.push("  This komrade does not know what it asked: update it.".to_owned());
        }
    }
    code_lines(&over.question.code, lines);
    if over.how == How::InItsMailbox && counts.is_some() {
        lines.push(format!("  {NOBODY_READS}"));
    }
    if counts.is_none() {
        // What I had answered is there already.
        let how = match (&over.how, sent) {
            (How::WentOn, Some(_)) => "its agent went on without that".to_owned(),
            (How::NotKnown, Some(_)) => {
                "its agent went on, and whether it took your answer is not known".to_owned()
            }
            (How::AskerGone, Some(_)) => {
                "its agent runs no more, and whether it took your answer is not known".to_owned()
            }
            (how, _) => ended(how),
        };
        lines.push(format!("  It is over: {how}."));
    }
}

/// What I answered to `part`, which is at `index`, in the place of the answer before.
fn changes_lines(part: &Part, index: usize, changes: &[Change], lines: &mut Vec<String>) {
    let Some((last, before)) = changes.split_last() else {
        return;
    };
    let before = before.iter().map(|it| ("You changed that to:", it));
    for (says, change) in before.chain([("You changed that, and this counts:", last)]) {
        if let Some(given) = change.sent.given.get(index) {
            lines.push(format!("  {says}"));
            given_lines(part, given, lines);
            match change.reached {
                Reached::ItsSession | Reached::Unknown => {}
                Reached::ItsMailbox => lines.push(format!("  {NOBODY_READS}")),
                Reached::NotYet => lines.push("  Its agent was not told that yet.".to_owned()),
                Reached::Nobody => lines.push(
                    "  Its agent was not told that: its session has ended, or takes no mail."
                        .to_owned(),
                ),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use komrade_kernel::ItemNumber;
    use komrade_questions_client::{
        Asker, Choice, Facts, Keeping, PartGiven, Pick, Question, QuestionText, Sent, Standing,
        UnreadableQuestion,
    };

    use super::*;

    fn part(is_cut: bool) -> Part {
        let choice = |answer| Choice {
            answer: QuestionText::new(answer),
            leads_to: None,
        };
        Part {
            text: QuestionText::new("Which secret?\nq-9z9z9z9z  12:00  me"),
            title: None,
            background: None,
            choices: vec![choice("The old one"), choice("A new one")],
            advice: None,
            pick: Pick::One,
            is_cut,
        }
    }

    fn given(answers: &[usize], words: Option<&str>) -> Vec<PartGiven> {
        vec![PartGiven {
            answers: answers.iter().copied().collect(),
            words: words.map(QuestionText::new),
        }]
    }

    fn id(character: char) -> QuestionId {
        let characters = character.to_string().repeat(QuestionId::LENGTH);
        format!("q-{characters}").parse().unwrap()
    }

    fn over(character: char, at: &str, sent: Option<Vec<PartGiven>>, how: How) -> Over {
        let at = at.parse().unwrap();
        Over {
            changes: Vec::new(),
            question: Question {
                id: id(character),
                asker: Asker {
                    session: "a1b2c3d4".into(),
                    address: Some("claude@kp/api".parse().unwrap()),
                    helper: None,
                },
                refs: vec![],
                standing: Standing::StandsStill,
                asked: Asked::Choice {
                    parts: vec![part(false)],
                },
                facts: Facts::default(),
                code: vec![],
                asked_at: at,
            },
            sent: sent.map(|given| Sent { given, at }),
            how,
            at,
        }
    }

    #[test]
    fn the_log_is_printed_by_day_with_each_answer_in_full_and_what_agents_wrote_behind_a_mark() {
        let mine = Some(given(&[2], Some("But not today.")));
        let in_its_terminal = How::InItsTerminal {
            given: Some(given(&[1], None)),
        };
        let mut cut = over('c', "2026-12-28T09:30:00Z", None, How::WentOn);
        cut.question.asked = Asked::Choice {
            parts: vec![part(true)],
        };
        cut.question.refs = vec![
            QuestionRef::Unknown,
            QuestionRef::PullRequest {
                repository: "github.com/acme/widgets".parse().unwrap(),
                number: ItemNumber::new(13).unwrap(),
            },
        ];
        let page = LogPage {
            questions: vec![
                over('a', "2026-12-29T13:58:02Z", mine.clone(), How::Answered),
                over('b', "2026-12-29T08:00:00Z", mine, in_its_terminal),
                cut,
            ],
            unreadable: vec![UnreadableQuestion {
                id: id('d'),
                reason: "it is kept as no text".to_owned(),
            }],
            older: Some(id('c')),
            keeping: Keeping::NotKept {
                reason: "the disk is full".to_owned(),
            },
        };
        let expected = "\
2026-12-29
q-aaaaaaaa  13:58  claude@kp/api
  > Which secret?
  > q-9z9z9z9z  12:00  me
  You answered:
   2 > A new one
     > But not today.

q-bbbbbbbb  08:00  claude@kp/api
  > Which secret?
  > q-9z9z9z9z  12:00  me
  It was answered in its terminal:
   1 > The old one
  You had answered from here:
   2 > A new one
     > But not today.

2026-12-28
q-cccccccc  09:30  claude@kp/api
  About pull request github.com/acme/widgets#13
  > Which secret?
  > q-9z9z9z9z  12:00  me
  Its dialog showed more, which is not kept.
  It is over: its agent went on without an answer.

q-dddddddd is kept and cannot be read: it is kept as no text.
`komrade questions --over --before q-cccccccccccccccccccccccccccccccc` prints those that ended before these.
What is asked and decided now is not kept: the disk is full.";
        assert_eq!(text(&page, &Utc), expected);
    }

    #[test]
    fn an_answer_that_i_changed_is_there_with_the_one_that_counts() {
        let mine = Some(given(&[2], None));
        let mut changed = over('a', "2026-12-29T13:58:02Z", mine, How::Answered);
        let change = |answer, reached| Change {
            sent: Sent {
                given: given(&[answer], None),
                at: changed.at,
            },
            reached,
        };
        changed.changes = vec![change(1, Reached::NotYet), change(2, Reached::Nobody)];
        let page = LogPage {
            questions: vec![changed],
            ..LogPage::default()
        };
        let expected = "  You answered:
   2 > A new one
  You changed that to:
   1 > The old one
  Its agent was not told that yet.
  You changed that, and this counts:
   2 > A new one
  Its agent was not told that: its session has ended, or takes no mail.";
        let said = text(&page, &Utc);
        assert!(said.contains(expected), "{said}");
    }

    #[test]
    fn what_became_of_my_answer_is_said_as_far_as_that_is_known() {
        for (how, expected) in [
            (How::WentOn, "its agent went on without that"),
            (
                How::NotKnown,
                "its agent went on, and whether it took your answer is not known",
            ),
            (
                How::AskerGone,
                "its agent runs no more, and whether it took your answer is not known",
            ),
        ] {
            let mine = Some(given(&[2], None));
            let page = LogPage {
                questions: vec![over('a', "2026-12-29T13:58:02Z", mine, how)],
                ..LogPage::default()
            };
            let printed = text(&page, &Utc);
            let last = format!(
                "  You had answered from here:\n   2 > A new one\n  It is over: {expected}."
            );
            assert!(printed.ends_with(&last), "{printed}");
        }
    }

    #[test]
    fn that_nobody_said_whether_i_answered_is_never_said_to_be_no_answer() {
        let page = |how| LogPage {
            questions: vec![over('a', "2026-12-29T13:58:02Z", None, how)],
            ..LogPage::default()
        };
        let not_known = text(&page(How::NotKnown), &Utc);
        let last = "  It is over: its agent went on, and whether you answered in its terminal is not known.";
        assert!(not_known.ends_with(last), "{not_known}");
        let without = text(&page(How::WentOn), &Utc);
        assert!(without.ends_with("  It is over: its agent went on without an answer."));
    }

    #[test]
    fn an_answer_that_is_not_known_is_said_to_be_not_known() {
        let how = How::InItsTerminal { given: None };
        let page = LogPage {
            questions: vec![over('a', "2026-12-29T13:58:02Z", None, how)],
            ..LogPage::default()
        };
        let printed = text(&page, &Utc);
        let last = "  It is over: it was answered in its terminal, and with what is not known.";
        assert!(printed.ends_with(last), "{printed}");
        let empty = text(&LogPage::default(), &Utc);
        assert_eq!(empty, "No question is in this part of the decision log.");
    }
}
