//! One example or more of everything that a question that is kept can hold.

use std::num::NonZeroU32;

use komrade_kernel::{CommitId, ItemNumber, TicketKey};
use komrade_questions::{
    Advice, AgentStart, Asked, Asker, Change, Choice, Code, CodeFrom, CodeLines, CodePath,
    CodePiece, Facts, Given, How, KeptQuestion, KeptQuestionError, OwnWords, Part, PartGiven,
    Parts, Pick, Question, QuestionRef, Reached, Sent, Standing, Undoing,
};

use crate::{first_moment, later, named};

/// A question of an agent with an address, with everything that one can say.
fn whole(character: char) -> Question {
    let colours = vec![
        Choice::new(
            "Red",
            Some("It stands out:\n\n```\nfn red() {\n    loud();\n}\n```"),
        ),
        // Longer than there is room for, so it was cut before it was kept.
        Choice::new(&"blue".repeat(100), Some("It is calm.")),
    ];
    let colour = Part::new(
        "Which colour?\n\nIt is on every page.",
        Some("Colour"),
        colours,
        Some(Advice::recommends(
            1,
            Some("It is seen from afar.\n\nNobody misses it."),
        )),
        Pick::One,
    );
    let colour = colour.with_background("The old one is grey.\n\nNobody chose it.");
    let pages = vec![
        Choice::new("The start", None),
        Choice::new("The rest", None),
    ];
    let pages = Part::new("On which pages?", None, pages, None, Pick::Several);
    let pages = pages.with_more_in_its_dialog();
    let name_it = Part::new(
        "What is it called?",
        None,
        Vec::new(),
        Advice::nothing("It is about taste."),
        Pick::One,
    );
    Question {
        id: named(character),
        asker: Asker {
            session: "a1b2c3d4".into(),
            start: AgentStart::new("0c7e55aa"),
            standing: Standing::StandsStill,
            process: Some(4711),
            helper: Some("a7".to_owned()),
            prompt: Some("7c41e0b2".to_owned()),
            order: 814,
        },
        address: Some("claude@kp/0.19/api".parse().expect("an address")),
        refs: refs(),
        asked: Asked::Choice(Parts::new(vec![colour, pages, name_it]).expect("a question")),
        facts: Facts::new(
            Some("the release of 0.19"),
            Some("I take red."),
            Some(Undoing::Final),
        ),
        code: Some(Code::new(code()).expect("code")),
        asked_at: first_moment(),
    }
}

/// One of each kind. It does not compile while there is a kind without one.
fn refs() -> Vec<QuestionRef> {
    let _has_an_example = |it: &QuestionRef| match it {
        QuestionRef::PullRequest { .. } | QuestionRef::Ticket { .. } => (),
    };
    let ticket = TicketKey::new("SHOP-41").expect("a key");
    let pull_request = QuestionRef::PullRequest {
        repository: "github.com/acme/widgets".parse().expect("a repository"),
        number: ItemNumber::new(13).expect("a number"),
    };
    vec![QuestionRef::Ticket { key: ticket }, pull_request]
}

/// A piece of each kind, one with lines that were cleaned. It does not compile while there is a kind without one.
fn code() -> Vec<CodePiece> {
    let _has_an_example = |it: &CodeFrom| match it {
        CodeFrom::Commit(_) | CodeFrom::NotCommitted => (),
    };
    let _has_an_example = |it: &CodeLines| match it {
        CodeLines::AsRead | CodeLines::Cleaned => (),
    };
    let path = |path| CodePath::new(path).expect("a path");
    let line = |number| NonZeroU32::new(number).expect("a line");
    let commit = CommitId::new(&"4f2c1e9a".repeat(5)).expect("a commit");
    let pieces = [
        CodePiece::new(
            Some("github.com/acme/widgets".parse().expect("a repository")),
            path("src/colour.rs"),
            CodeFrom::Commit(commit),
            line(88),
            ["fn colour() -> &'static str {", "\t\"grey\"", "", "}"],
        ),
        CodePiece::new(
            None,
            path("notes/my colours.md"),
            CodeFrom::NotCommitted,
            line(1),
            ["Gr\u{200b}ey."],
        ),
    ];
    pieces.map(|it| it.expect("a piece")).into()
}

/// A question of a free session, with nothing that may be left out.
pub(crate) fn bare(character: char) -> Question {
    let choices = vec![Choice::new("Yes", None), Choice::new("No", None)];
    let part = Part::new("Shall I?", None, choices, None, Pick::One);
    Question {
        id: named(character),
        asker: Asker {
            session: "b2c3d4e5".into(),
            start: AgentStart::new("one"),
            standing: Standing::StandsStill,
            process: None,
            helper: None,
            prompt: None,
            order: 1,
        },
        address: None,
        refs: Vec::new(),
        asked: Asked::Choice(Parts::new(vec![part]).expect("a question")),
        facts: Facts::default(),
        code: None,
        asked_at: first_moment(),
    }
}

/// `given` to `question`, one for each part.
pub(crate) fn given(question: &Question, given: Vec<PartGiven>) -> Given {
    let Asked::Choice(parts) = &question.asked;
    Given::to(parts, given).expect("an answer to it")
}

pub(crate) fn number(answer: usize) -> PartGiven {
    PartGiven {
        answers: [answer].into(),
        words: None,
    }
}

pub(crate) fn words(answers: &[usize], words: &str) -> PartGiven {
    PartGiven {
        answers: answers.iter().copied().collect(),
        words: Some(OwnWords::new(words).expect("words")),
    }
}

/// An example of each way in which a question ended. It does not compile while there is one without.
fn ways(question: &Question) -> Vec<(How, Option<Sent>)> {
    let sent = |answer| {
        Some(Sent {
            given: given(question, vec![number(answer)]),
            at: later(3),
        })
    };
    let _has_an_example = |how: &How| match how {
        How::Answered
        | How::InItsMailbox
        | How::InItsTerminal {
            given: Some(_) | None,
        }
        | How::WentOn
        | How::NotKnown
        | How::AskerGone => (),
    };
    vec![
        (How::Answered, sent(1)),
        (How::InItsMailbox, sent(1)),
        (
            How::InItsTerminal {
                given: Some(given(question, vec![number(2)])),
            },
            sent(1),
        ),
        (How::InItsTerminal { given: None }, None),
        (How::WentOn, None),
        (How::NotKnown, None),
        (How::NotKnown, sent(1)),
        (How::AskerGone, None),
    ]
}

/// One that has another answer than the first, four times: one for each way in which that reached somebody or nobody.
fn changed() -> Result<KeptQuestion, KeptQuestionError> {
    let question = bare('l');
    let sent = |answer, seconds| Sent {
        given: given(&question, vec![number(answer)]),
        at: later(seconds),
    };
    let _has_an_example = |it: &Reached| match it {
        Reached::NotYet | Reached::ItsSession | Reached::ItsMailbox | Reached::Nobody => (),
    };
    let changes = [
        (sent(2, 6), Reached::Nobody),
        (sent(1, 7), Reached::ItsSession),
        (sent(2, 8), Reached::ItsMailbox),
        (sent(1, 9), Reached::NotYet),
    ];
    let changes = changes.map(|(sent, reached)| Change { sent, reached });
    let first = Some(sent(1, 3));
    let over = KeptQuestion::new(question, first, Some((How::Answered, later(5))))?;
    over.with_changes(changes.into())
}

/// Every example, each with an ID of its own, by which they are in order.
pub fn examples() -> Vec<KeptQuestion> {
    let question = whole('a');
    let answer = vec![
        number(2),
        words(&[1, 2], "But not today."),
        words(&[], "Ada\n\nOr Bea."),
    ];
    let sent = Sent {
        given: given(&question, answer),
        at: later(2),
    };
    let answered = KeptQuestion::new(question, Some(sent), None);
    let asked = KeptQuestion::new(bare('j'), None, None);
    let of_one_that_works_on = bare('k');
    let of_one_that_works_on = Question {
        asker: Asker {
            standing: Standing::WorksOn,
            ..of_one_that_works_on.asker
        },
        facts: Facts::new(None, None, Some(Undoing::CanBeUndone)),
        ..of_one_that_works_on
    };
    let of_one_that_works_on = KeptQuestion::new(of_one_that_works_on, None, None);
    let ways = ways(&bare('b'));
    assert_eq!(ways.len(), 8, "each has an ID");
    let over = ('b'..='i')
        .zip(ways)
        .map(|(it, (how, sent))| KeptQuestion::new(bare(it), sent, Some((how, later(5)))));
    let all = std::iter::once(answered)
        .chain(over)
        .chain([asked, of_one_that_works_on, changed()]);
    all.map(|it| it.expect("a question to keep")).collect()
}
