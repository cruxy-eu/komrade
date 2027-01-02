//! What a question says, as it is typed: `<answer>: <what it leads to>`, and `<answer>: <why>` for the one that is
//! recommended. It asks nobody and prints nothing.

use clap::Args;
use komrade_questions_client::{Advice, Choice, QuestionText, Undoing};

/// Between an answer and what is said of it.
const THEN: &str = ": ";

/// What a question of an agent says next to its words.
#[derive(Args, Default)]
pub struct AsksArgs {
    /// An answer to choose from and what it leads to, as `main: 0.19 ships with the bug`. Once for each, 2 to 8. What it
    /// leads to is Markdown, and may have several lines with a sketch of code. A
    /// `: ` that is part of the answer is written `\: `, and a `\` at its end `\\`. An answer is one line
    #[arg(long = "option", value_name = "ANSWER: LEADS TO", allow_hyphen_values = true, value_parser = text)]
    pub options: Vec<String>,

    /// The answer that you would take, and why, as `main: nothing needs a port`
    #[arg(long, value_name = "ANSWER: WHY", conflicts_with = "no_recommendation", allow_hyphen_values = true, value_parser = text)]
    pub recommend: Option<String>,

    /// Why you recommend none of the answers
    #[arg(long, value_name = "WHY", allow_hyphen_values = true, value_parser = text)]
    pub no_recommendation: Option<String>,

    /// What is decided can be turned round later
    #[arg(long, conflicts_with = "is_final")]
    pub can_undo: bool,

    /// What is decided cannot be turned round
    #[arg(long = "final")]
    pub is_final: bool,

    /// What else waits for the answer, as `the release of 0.19`
    #[arg(long, value_name = "WHAT", allow_hyphen_values = true, value_parser = text)]
    pub holds_up: Option<String>,
}

/// What a question does not say, for somebody who has not seen the work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lacking {
    /// What these answers lead to, by their numbers.
    WhatAnswersLeadTo { answers: Vec<usize> },
    /// Which answer the asker would take, or why they recommend none.
    Advice,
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
    #[error(
        "`--recommend` names an answer and does not say why. Write it as `{}: <why>`",
        as_an_answer(answer)
    )]
    RecommendsWithoutWhy { answer: String },
    /// `ways` is what was typed as it would be written for each answer that it fits.
    #[error(
        "`--recommend` fits more than one answer. Write it as one of these: {}",
        listed(ways)
    )]
    RecommendsSeveral { ways: Vec<String> },
    #[error(
        "it looks like a flag, so the text before it may have been forgotten. A text that is one has a word before it"
    )]
    LooksLikeAFlag,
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

/// A text as it is typed behind a flag. One may start with a dash, and a flag that comes there itself is none.
pub(super) fn text(typed: &str) -> Result<String, TypedQuestionError> {
    let first = typed.split_whitespace().next().unwrap_or_default();
    if typed.starts_with('-') && (first == typed || first.contains('=')) {
        return Err(TypedQuestionError::LooksLikeAFlag);
    }
    Ok(typed.to_owned())
}

/// The answer that `typed` starts with, and what it leads to when that is said.
pub(super) fn choice(typed: &str) -> Choice {
    let (answer, leads_to) = parted(typed);
    Choice {
        answer: QuestionText::new(answer),
        leads_to: leads_to.map(QuestionText::new),
    }
}

/// The answer in the first line of `typed`, and what stands after the first `: ` there that is no part of it, with the
/// lines under that. A colon ends the answer at the end of its line too, and so does the line itself: a `: ` under it is
/// one of a sketch.
fn parted(typed: &str) -> (String, Option<String>) {
    let (first, below) = match typed.trim().split_once('\n') {
        // The space that a colon at its end has not.
        Some((first, below)) => (format!("{first} "), Some(below)),
        None => (typed.to_owned(), None),
    };
    let mut ends = first.match_indices(THEN).map(|(at, _)| at);
    let end = ends.find(|at| backslashes(&first[..*at]).is_multiple_of(2));
    let Some(then) = end.map(|end| end + THEN.len()) else {
        return (
            meant(&first).trim().to_owned(),
            below.map(without_blank_ends),
        );
    };
    let before = meant(&first[..then]);
    let before = before.strip_suffix(THEN).unwrap_or(&before);
    let after = meant(&first[then..]).trim().to_owned();
    let after = match below {
        None => after,
        Some(below) if after.is_empty() => without_blank_ends(below),
        Some(below) => format!("{after}\n{below}"),
    };
    (before.trim().to_owned(), Some(after))
}

/// `text` without the blank lines around it. Its first line may be code that is set in.
fn without_blank_ends(text: &str) -> String {
    let lines = text.lines().skip_while(|it| it.trim().is_empty());
    let text: Vec<_> = lines.collect();
    text.join("\n").trim_end().to_owned()
}

/// How many `text` ends in.
fn backslashes(text: &str) -> usize {
    text.len() - text.trim_end_matches('\\').len()
}

/// `typed`, which is one line, without the backslashes that say something of a `: `: one makes it a part of the text, and two are one that is
/// itself a part of it.
fn meant(typed: &str) -> String {
    let mut parts = typed.split(THEN).peekable();
    let mut meant = String::new();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            meant.push_str(part);
            break;
        }
        meant.push_str(&part[..part.len() - backslashes(part).div_ceil(2)]);
        meant.push_str(THEN);
    }
    meant
}

/// `text` with each `: ` in it written as a part of it.
fn as_a_part(text: &str) -> String {
    let mut parts = text.split(THEN).peekable();
    let mut written = String::new();
    while let Some(part) = parts.next() {
        written.push_str(part);
        if parts.peek().is_some() {
            written.push_str(&"\\".repeat(backslashes(part) + 1));
            written.push_str(THEN);
        }
    }
    written
}

/// `text` with `change` made in its first line. A `: ` under that says nothing, so no backslash is before it.
fn in_its_first_line(text: &str, change: fn(&str) -> String) -> String {
    match text.split_once('\n') {
        Some((first, below)) => format!("{}\n{below}", change(first)),
        None => change(text),
    }
}

/// `answer` as it is typed before a `: `.
fn as_an_answer(answer: &str) -> String {
    let end = "\\".repeat(backslashes(answer));
    format!("{}{end}", as_a_part(answer))
}

/// What the asker would do, over the answers in `options`.
pub(super) fn advice(
    args: &AsksArgs,
    options: &[Choice],
) -> Result<Option<Advice>, TypedQuestionError> {
    if let Some(why) = &args.no_recommendation {
        let why = QuestionText::new(why.as_str());
        return Ok(Some(Advice::Nothing { why }));
    }
    let Some(typed) = &args.recommend else {
        return Ok(None);
    };
    if options.is_empty() {
        return Err(TypedQuestionError::NothingToRecommend);
    }
    let answers: Vec<_> = options.iter().map(|it| it.answer.as_str()).collect();
    // Looked at first: with the answers `feat` and `feat: new`, the second one alone would recommend the first.
    if let Some(answer) = answers.iter().find(|it| is_whole(typed, it)) {
        return Err(TypedQuestionError::RecommendsWithoutWhy {
            answer: (*answer).to_owned(),
        });
    }
    let fits = answers.iter().enumerate().filter_map(|(at, answer)| {
        // The daemon says of two that are the same that they are.
        let is_there_before = answers[..at].contains(answer);
        let why = why_of(typed, answer).filter(|_| !is_there_before)?;
        Some((at, *answer, why))
    });
    let fits: Vec<_> = fits.collect();
    match fits.as_slice() {
        [(at, _, why)] => Ok(Some(Advice::Recommends {
            answer: at + 1,
            why: Some(QuestionText::new(why.as_str())),
        })),
        [] => Err(TypedQuestionError::RecommendsNoAnswer {
            answers: answers.iter().map(|it| (*it).to_owned()).collect(),
        }),
        // One answer is the beginning of another one, `feat` and `feat: new`.
        several => {
            let ways = several.iter().map(|(_, answer, why)| {
                format!(
                    "{}{THEN}{}",
                    as_an_answer(answer),
                    in_its_first_line(why, as_a_part)
                )
            });
            Err(TypedQuestionError::RecommendsSeveral {
                ways: ways.collect(),
            })
        }
    }
}

/// Whether `typed` is `answer` and says no more, however it is typed.
fn is_whole(typed: &str, answer: &str) -> bool {
    let typed = typed.trim();
    let without_end = typed.strip_suffix(THEN.trim_end()).unwrap_or(typed);
    [typed, without_end]
        .into_iter()
        .any(|it| it == answer || meant(it) == answer)
}

/// Why `typed` recommends `answer`, when it does: the answer may be typed as in `--option`, or as it is.
fn why_of(typed: &str, answer: &str) -> Option<String> {
    let why = match parted(typed) {
        (before, Some(why)) if before == answer => why,
        _ => {
            let rest = typed.trim().strip_prefix(answer)?;
            in_its_first_line(rest.strip_prefix(THEN)?, meant)
                .trim()
                .to_owned()
        }
    };
    Some(why).filter(|it| !it.is_empty())
}

/// Why a question went back to its asker, and which flags say what is missing.
pub(super) fn goes_back(lacks: &[Lacking]) -> String {
    let mut lines = vec![
        "the user reads it in a list, without your context, and cannot tell from it".to_owned(),
    ];
    lines.extend(lacks.iter().map(|lacking| {
        match lacking {
            Lacking::WhatAnswersLeadTo { answers } => {
                let numbers: Vec<_> = answers.iter().map(ToString::to_string).collect();
                let which = match numbers.as_slice() {
                    [one] => format!("answer {one} leads"),
                    several => format!("the answers {} lead", several.join(", ")),
                };
                format!("- what {which} to: `--option '<answer>: <what happens then>'`")
            }
            Lacking::Advice => "- what you would do: `--recommend '<answer>: <why>'`, or \
                            `--no-recommendation '<why>'`"
                .to_owned(),
        }
    }));
    lines.push("Say it and ask again".to_owned());
    lines.join("\n")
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
            (r"feat\: a\: b: c\: d", "feat: a: b", Some("c: d")),
            (r"C:\\: the old disk", r"C:\", Some("the old disk")),
            (r"C:\\\: old: gone", r"C:\: old", Some("gone")),
            (r"C:\", r"C:\", None),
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
    fn a_sketch_behind_an_answer_is_as_it_was_typed() {
        let sketch =
            "it is read once\n\n```rust\nfn read(file: File) -> Rows {\n    let a: u8 = b\\n;\n```";
        let (answer, leads_to) = read(&format!("the reader: {sketch}"));
        assert_eq!(answer, "the reader");
        assert_eq!(leads_to.as_deref(), Some(sketch));
    }

    #[test]
    fn an_answer_ends_in_its_first_line_and_never_in_the_code_under_it() {
        const SKETCH: &str = "```rust\nfn read(file: File)\n```";
        for (first, answer, before) in [
            ("the reader", "the reader", ""),
            ("the reader:", "the reader", ""),
            ("the reader: once", "the reader", "once\n"),
            (r"feat\: new", "feat: new", ""),
            (r"feat\:", "feat:", ""),
        ] {
            for between in ["\n", "\n\n"] {
                let (read, leads_to) = read(&format!("{first}{between}{SKETCH}"));
                assert_eq!(read, answer, "{first}");
                let leads_to = leads_to.expect("its sketch").replace("\n\n", "\n");
                assert_eq!(leads_to, format!("{before}{SKETCH}"), "{first}");
            }
        }
        let indented = read("the reader:\n\n    let a: u8;\n    let b;\n").1;
        assert_eq!(indented.as_deref(), Some("    let a: u8;\n    let b;"));
    }

    #[test]
    fn a_reason_with_a_sketch_recommends_the_answer_in_its_first_line() {
        let options = ["the reader: once", "the caller: again"];
        let why = "```\nfn read(file: File)\n```";
        for typed in [format!("the caller:\n{why}"), format!("the caller\n{why}")] {
            let why = Some(QuestionText::new(why));
            let advice = Advice::Recommends { answer: 2, why };
            assert_eq!(recommended(&typed, &options), Ok(Some(advice)), "{typed}");
        }
    }

    #[test]
    fn what_is_recommended_is_one_of_the_answers_whole() {
        let options = [
            "feat: a new word",
            r"feat\: new: a line",
            "fix",
            r"C:\\: gone",
        ];
        for (typed, answer, why) in [
            ("feat: it is one", 1, "it is one"),
            (r"feat: new\: it is one", 1, "new: it is one"),
            (r"feat\: new: it is one", 2, "it is one"),
            ("fix: a: b", 3, "a: b"),
            (r"C:\: it is old", 4, "it is old"),
            (r"C:\\: it is old", 4, "it is old"),
        ] {
            let why = Some(QuestionText::new(why));
            let advice = Advice::Recommends { answer, why };
            assert_eq!(recommended(typed, &options), Ok(Some(advice)), "{typed}");
        }
        let several = recommended("feat: new: a: b", &options).unwrap_err();
        assert_eq!(
            several.to_string(),
            r"`--recommend` fits more than one answer. Write it as one of these: `feat: new\: a\: b`, `feat\: new: a\: b`"
        );
        let TypedQuestionError::RecommendsSeveral { ways } = several else {
            panic!("it fits two: {several}")
        };
        for (answer, way) in (1..).zip(ways) {
            let Ok(Some(Advice::Recommends { answer: read, .. })) = recommended(&way, &options)
            else {
                panic!("it says how to write each: {way}")
            };
            assert_eq!(read, answer, "{way}");
        }
        for (typed, answer, way) in [
            ("feat: new", "feat: new", r"feat\: new: <why>"),
            ("feat: new: ", "feat: new", r"feat\: new: <why>"),
            (r"feat\: new", "feat: new", r"feat\: new: <why>"),
            ("feat", "feat", "feat: <why>"),
            ("fix: ", "fix", "fix: <why>"),
            (r"C:\", r"C:\", r"C:\\: <why>"),
        ] {
            let refused = recommended(typed, &options).unwrap_err();
            let answer = answer.to_owned();
            assert_eq!(
                refused,
                TypedQuestionError::RecommendsWithoutWhy { answer },
                "{typed}"
            );
            assert!(
                refused.to_string().ends_with(&format!("`{way}`")),
                "{refused}"
            );
        }
        for typed in ["fixes: it is one", "", "docs: why"] {
            let refused = recommended(typed, &options).unwrap_err().to_string();
            assert!(
                refused.ends_with(r"The answers are `feat`, `feat: new`, `fix`, `C:\`"),
                "{typed}: {refused}"
            );
        }
        assert_eq!(
            recommended("fix: why", &[]),
            Err(TypedQuestionError::NothingToRecommend)
        );
    }

    #[test]
    fn a_text_may_start_with_a_dash_and_never_takes_the_place_of_a_flag() {
        #[derive(clap::Parser)]
        struct Asking {
            #[command(flatten)]
            asks: AsksArgs,
        }
        let read = |words: &[&str]| {
            let words = ["ask"].iter().chain(words);
            <Asking as clap::Parser>::try_parse_from(words).map(|it| it.asks)
        };

        let asks = read(&[
            "--option",
            "--force: it overwrites the branch",
            "--recommend",
            "--force: nobody has it",
            "--holds-up=-1 is what waits",
        ])
        .ok()
        .unwrap();
        assert_eq!(asks.options, ["--force: it overwrites the branch"]);
        assert_eq!(asks.recommend.as_deref(), Some("--force: nobody has it"));
        assert_eq!(asks.holds_up.as_deref(), Some("-1 is what waits"));

        for forgotten in [
            &["--recommend", "--final"][..],
            &["--holds-up", "--recommend=main: it ships"],
            &["--no-recommendation", "-h"],
            &["--option", "--final"],
        ] {
            let refused = read(forgotten).err().expect("a text is missing");
            assert!(
                refused.to_string().contains("looks like a flag"),
                "{forgotten:?}: {refused}"
            );
        }
        assert!(read(&["--can-undo", "--final"]).is_err());
        assert!(read(&["--recommend", "a: b", "--no-recommendation", "c"]).is_err());
    }

    #[test]
    fn a_question_that_goes_back_says_how_to_say_what_is_missing() {
        let one = Lacking::WhatAnswersLeadTo { answers: vec![2] };
        let several = Lacking::WhatAnswersLeadTo {
            answers: vec![1, 3],
        };

        assert_eq!(
            goes_back(&[one, Lacking::Advice]),
            "the user reads it in a list, without your context, and cannot tell from it\n\
             - what answer 2 leads to: `--option '<answer>: <what happens then>'`\n\
             - what you would do: `--recommend '<answer>: <why>'`, or `--no-recommendation '<why>'`\n\
             Say it and ask again"
        );
        assert!(goes_back(&[several]).contains("what the answers 1, 3 lead to"));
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
