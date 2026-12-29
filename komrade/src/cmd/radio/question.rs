//! What a question says, as it is typed: `<answer>: <what it leads to>`, and `<answer>: <why>` for the one that is
//! recommended. It asks nobody and prints nothing.

use clap::Args;
use komrade_walkie_talkie_client::{Advice, Choice, MailText, Undoing};

/// Between an answer and what is said of it.
const THEN: &str = ": ";

/// The same in an answer that has it itself.
const PART_OF_THE_ANSWER: &str = "\\: ";

/// What a question of an agent says next to its words.
#[derive(Args, Default)]
pub struct AsksArgs {
    /// An answer to choose from and what it leads to, as `main: 0.19 ships with the bug`. Once for each, 2 to 8
    #[arg(long = "option", value_name = "ANSWER: LEADS TO")]
    pub options: Vec<String>,

    /// The answer that you would take, and why, as `main: nothing needs a port`
    #[arg(long, value_name = "ANSWER: WHY", conflicts_with = "no_recommendation")]
    pub recommend: Option<String>,

    /// Why you recommend none of the answers
    #[arg(long, value_name = "WHY")]
    pub no_recommendation: Option<String>,

    /// What is decided can be turned round later
    #[arg(long, conflicts_with = "is_final")]
    pub can_undo: bool,

    /// What is decided cannot be turned round
    #[arg(long = "final")]
    pub is_final: bool,

    /// What else waits for the answer, as `the release of 0.19`
    #[arg(long, value_name = "WHAT")]
    pub holds_up: Option<String>,

    /// Why you cannot say what each answer leads to
    #[arg(long, value_name = "WHY")]
    pub as_it_is: Option<String>,
}

/// Why what was typed is no question.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(super) enum TypedQuestionError {
    #[error(
        "the question is one text in quotes, and there are {given}. An apostrophe ends a text in single quotes: \
         leave it out, or write it as `'\\''`"
    )]
    SeveralTexts { given: usize },
    #[error("there are no answers to recommend one of: put what you would do in `--body`")]
    NothingToRecommend,
    #[error(
        "`--recommend` takes one of the answers and why, as `--recommend '<answer>: <why>'`. The answers are {}",
        listed(answers)
    )]
    RecommendsNoAnswer { answers: Vec<String> },
}

fn listed(answers: &[String]) -> String {
    let answers: Vec<_> = answers.iter().map(|it| format!("`{it}`")).collect();
    answers.join(", ")
}

/// The one text of the question.
pub(super) fn question(mut texts: Vec<String>) -> Result<String, TypedQuestionError> {
    match (texts.pop(), texts.len()) {
        (Some(question), 0) => Ok(question),
        (_, before) => Err(TypedQuestionError::SeveralTexts { given: before + 1 }),
    }
}

/// The answer that `typed` starts with, and what it leads to when that is said.
pub(super) fn choice(typed: &str) -> Choice {
    let ends = typed.match_indices(THEN).map(|(at, _)| at);
    let end = ends.into_iter().find(|at| !typed[..*at].ends_with('\\'));
    let (answer, leads_to) = match end {
        Some(end) => (&typed[..end], Some(&typed[end + THEN.len()..])),
        None => (typed, None),
    };
    Choice {
        answer: MailText::new(answer.replace(PART_OF_THE_ANSWER, THEN).trim()),
        leads_to: leads_to.map(|it| MailText::new(it.trim())),
    }
}

/// What the asker would do, over the answers in `options`.
pub(super) fn advice(
    args: &AsksArgs,
    options: &[Choice],
) -> Result<Option<Advice>, TypedQuestionError> {
    if let Some(why) = &args.no_recommendation {
        let why = MailText::new(why.as_str());
        return Ok(Some(Advice::NoPreference { why }));
    }
    let Some(typed) = &args.recommend else {
        return Ok(None);
    };
    if options.is_empty() {
        return Err(TypedQuestionError::NothingToRecommend);
    }
    // One answer may be the beginning of another one, `feat` and `feat: new`.
    let recommended = (1..).zip(options).filter_map(|(number, option)| {
        let why = after(typed.trim(), option.answer.as_str())?;
        Some((option.answer.as_str().len(), number, why))
    });
    match recommended.max_by_key(|(length, ..)| *length) {
        Some((_, answer, why)) => Ok(Some(Advice::Recommends {
            answer,
            why: MailText::new(why),
        })),
        None => Err(TypedQuestionError::RecommendsNoAnswer {
            answers: options
                .iter()
                .map(|it| it.answer.as_str().to_owned())
                .collect(),
        }),
    }
}

/// Why `typed` recommends `answer`, when it does.
fn after<'a>(typed: &'a str, answer: &str) -> Option<&'a str> {
    let as_in_an_option = answer.replace(THEN, PART_OF_THE_ANSWER);
    let why = typed
        .strip_prefix(answer)
        .and_then(|rest| rest.strip_prefix(THEN))
        .or_else(|| {
            let rest = typed.strip_prefix(as_in_an_option.as_str())?;
            rest.strip_prefix(THEN)
        })?;
    Some(why.trim()).filter(|it| !it.is_empty())
}

pub(super) fn undoing(args: &AsksArgs) -> Option<Undoing> {
    match (args.can_undo, args.is_final) {
        (true, _) => Some(Undoing::CanBeUndone),
        (_, true) => Some(Undoing::Final),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(typed: &str) -> (String, Option<String>) {
        let Choice { answer, leads_to } = choice(typed);
        let leads_to = leads_to.map(|it| it.as_str().to_owned());
        (answer.as_str().to_owned(), leads_to)
    }

    fn recommended(typed: &str, options: &[&str]) -> Result<Option<Advice>, TypedQuestionError> {
        let options: Vec<_> = options.iter().map(|it| choice(it)).collect();
        let args = AsksArgs {
            recommend: Some(typed.to_owned()),
            ..AsksArgs::default()
        };
        advice(&args, &options)
    }

    #[test]
    fn an_answer_ends_at_the_first_colon_with_a_space_that_is_not_its_own() {
        for (typed, answer, leads_to) in [
            ("main", "main", None),
            ("main: ships: late", "main", Some("ships: late")),
            ("port=8443, or a,b", "port=8443, or a,b", None),
            ("http://a: both", "http://a", Some("both")),
            (r"feat\: new: a line", "feat: new", Some("a line")),
            (r"feat\: new", "feat: new", None),
            (r"feat\: a\: b: c\: d", "feat: a: b", Some(r"c\: d")),
            ("één: twee", "één", Some("twee")),
            (": nothing", "", Some("nothing")),
        ] {
            let read = read(typed);
            assert_eq!(
                read,
                (answer.to_owned(), leads_to.map(str::to_owned)),
                "{typed}"
            );
        }
    }

    #[test]
    fn what_is_recommended_is_one_of_the_answers_whole_and_the_longest_that_fits() {
        let options = ["feat: a new word", r"feat\: new: a line", "fix"];
        for (typed, answer, why) in [
            ("feat: it is one", 1, "it is one"),
            ("feat: new: it is one", 2, "it is one"),
            (r"feat\: new: it is one", 2, "it is one"),
            ("fix: a: b", 3, "a: b"),
        ] {
            let why = MailText::new(why);
            let advice = Advice::Recommends { answer, why };
            assert_eq!(recommended(typed, &options), Ok(Some(advice)), "{typed}");
        }
        for typed in ["fix", "fix: ", "fixes: it is one", "", "docs: why"] {
            let refused = recommended(typed, &options).unwrap_err().to_string();
            assert!(
                refused.ends_with("The answers are `feat`, `feat: new`, `fix`"),
                "{typed}: {refused}"
            );
        }
        assert_eq!(
            recommended("fix: why", &[]),
            Err(TypedQuestionError::NothingToRecommend)
        );
    }

    #[test]
    fn a_question_is_one_text() {
        let texts = |texts: &[&str]| question(texts.iter().map(|it| (*it).to_owned()).collect());

        assert_eq!(texts(&["Which base?"]), Ok("Which base?".to_owned()));
        assert_eq!(
            texts(&["Which", "base?"]),
            Err(TypedQuestionError::SeveralTexts { given: 2 })
        );
    }
}
