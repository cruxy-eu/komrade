//! Answering: what each key says, what goes on by itself, and when no key answers.

use std::collections::BTreeSet;

use chrono::TimeDelta;
use komrade_hq_questions::{
    Field, ItemId, Kind, PartGiven, QuestionText, QuestionsCommand, QuestionsEvent, QuestionsInput,
    QuestionsState, Saying, Shown, fixtures,
};
use komrade_hq_replies::{AnswerCommand, Answers, AnswersEvent, AnswersInput};
use komrade_hq_shell::{Focus, Timestamp};

fn at(milliseconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::milliseconds(1_000_000 + milliseconds)
}

/// The questions with the answers next to them, as the app has them.
struct Desk {
    questions: QuestionsState,
    answers: Answers,
}

impl Desk {
    /// The questions of the fixtures, at the first one, which stands there for a while.
    fn new(shown: Shown) -> Self {
        let mut desk = Self {
            questions: QuestionsState::default(),
            answers: Answers::default(),
        };
        desk.opens(-10_000);
        desk.questions
            .handle(QuestionsInput::Shown(shown), at(-10_000));
        desk
    }

    fn opens(&mut self, now: i64) {
        let open = fixtures::open_at(at(0));
        let ids = open.iter().filter_map(|it| match &it.question.id {
            ItemId::Question(id) => Some(id.clone()),
            ItemId::Terminal { .. } => None,
        });
        self.answers
            .handle(AnswersInput::Waits(ids.collect()), at(now));
        self.answers.handle(AnswersInput::Heard, at(now));
        self.questions.handle(QuestionsInput::Open(open), at(now));
    }

    /// Does it, and returns what I answered with it.
    fn does(&mut self, command: QuestionsCommand, now: i64) -> Option<Vec<PartGiven>> {
        let events = self
            .questions
            .handle(QuestionsInput::Command(command), at(now));
        let mut given = None;
        for event in events {
            let QuestionsEvent::Answer(command) = event else {
                continue;
            };
            if let AnswerCommand::Give { given: it, .. } = &command {
                given = Some(it.clone());
            }
            for event in self.answers.handle(AnswersInput::Command(command), at(now)) {
                let input = match event {
                    AnswersEvent::Changed(mine) => QuestionsInput::Answers(mine),
                    AnswersEvent::TookBack { question } => QuestionsInput::TookBack(question),
                    _ => continue,
                };
                self.questions.handle(input, at(now));
            }
        }
        given
    }

    fn key(&mut self, key: &str, now: i64) -> Option<Vec<PartGiven>> {
        let focus = match self.questions.view().field {
            Field::HasTheKeys => Focus::TextInPlace,
            Field::HasNot => Focus::Tab,
        };
        let command = self.questions.command_for(key, focus)?;
        self.does(command, now)
    }

    fn writes(&mut self, words: &str, now: i64) -> Option<Vec<PartGiven>> {
        self.key("m", now);
        self.does(QuestionsCommand::Write(QuestionText::new(words)), now);
        self.key("enter", now)
    }

    fn goes_to(&mut self, is_it: impl Fn(&komrade_hq_questions::RowView) -> bool, now: i64) {
        let mut rows = self.questions.view().rows.iter();
        let id = rows.find(|it| is_it(it)).expect("it is there");
        let go = QuestionsCommand::GoTo(id.question.id.clone());
        self.does(go, now);
    }

    fn place(&self) -> Option<usize> {
        self.questions.view().place_of_the_selected()
    }

    fn open(&self) -> usize {
        let rows = self.questions.view().rows.iter();
        rows.filter(|it| it.is_open()).count()
    }
}

fn number(number: usize) -> Vec<PartGiven> {
    numbers(&[number])
}

fn numbers(numbers: &[usize]) -> Vec<PartGiven> {
    vec![PartGiven {
        answers: numbers.iter().copied().collect(),
        words: None,
    }]
}

fn words(words: &str) -> Vec<PartGiven> {
    vec![PartGiven {
        answers: BTreeSet::new(),
        words: Some(QuestionText::new(words)),
    }]
}

fn has_several_parts(it: &komrade_hq_questions::RowView) -> bool {
    it.question.parts().len() > 1
}

#[test]
fn a_number_answers_and_the_next_open_question_comes() {
    for shown in [Shown::List, Shown::Briefing] {
        let mut desk = Desk::new(shown);
        let open = desk.open();
        assert_eq!(desk.key("2", 0), Some(number(2)));
        assert_eq!((desk.place(), desk.open()), (Some(1), open - 1));
        assert_eq!(desk.key("8", 1_000), None, "there is no answer 8");
        assert_eq!(desk.open(), open - 1);
    }
}

#[test]
fn a_key_pressed_twice_does_not_answer_the_next_question_too() {
    for shown in [Shown::List, Shown::Briefing] {
        let mut desk = Desk::new(shown);
        assert!(desk.key("1", 0).is_some());
        for key in ["1", "enter", "d", "p", "l", "0"] {
            assert_eq!(desk.key(key, 239), None, "{key}");
            assert_eq!(desk.place(), Some(1), "{key}");
        }
        assert!(desk.key("1", 240).is_some());
    }
}

#[test]
fn a_key_that_opens_the_screen_does_not_answer_the_question_that_it_shows() {
    for shown in [Shown::List, Shown::Briefing] {
        let mut desk = Desk::new(Shown::Away);
        desk.questions.handle(QuestionsInput::Shown(shown), at(0));
        assert_eq!(desk.key("enter", 239), None);
        assert!(desk.key("enter", 240).is_some());
    }
}

#[test]
fn enter_takes_what_is_recommended_and_nothing_where_nothing_is() {
    let mut desk = Desk::new(Shown::List);
    let recommended = desk
        .questions
        .selected()
        .expect("I am at one")
        .question
        .parts()[0]
        .recommends()
        .expect("the first of the fixtures recommends one")
        .0;
    assert_eq!(desk.key("enter", 0), Some(number(recommended)));

    let recommends_nothing = |it: &komrade_hq_questions::RowView| {
        it.takes_an_answer()
            && it
                .question
                .parts()
                .iter()
                .all(|it| it.recommends().is_none())
    };
    desk.goes_to(recommends_nothing, 1_000);
    assert_eq!(desk.key("enter", 2_000), None);
}

#[test]
fn what_nothing_takes_back_needs_its_number_and_a_second_there() {
    let mut desk = Desk::new(Shown::List);
    desk.goes_to(|it| it.question.kind() == Kind::Final, 0);
    assert_eq!(desk.key("1", 999), None);
    assert_eq!(desk.key("enter", 5_000), None);
    assert_eq!(desk.key("d", 5_000), None, "it is not left to the agent");
    assert_eq!(desk.key("1", 5_000), Some(number(1)));
}

#[test]
fn one_key_says_that_the_agent_decides_explains_or_that_none_fits() {
    let says = |key: &str| Desk::new(Shown::List).key(key, 0);
    assert_eq!(says("d"), Some(words("You decide.")));
    assert_eq!(says("p"), Some(words("Explain it, and ask me again.")));
    assert_eq!(says("0"), Some(words("None of these.")));

    let mut desk = Desk::new(Shown::List);
    let recommends_nothing = |it: &komrade_hq_questions::RowView| {
        it.takes_an_answer()
            && it.question.parts()[0].recommends().is_none()
            && it.question.parts().len() == 1
    };
    desk.goes_to(recommends_nothing, 0);
    let explain = QuestionsCommand::Say(Saying::Explain);
    assert_eq!(
        desk.does(explain, 1_000),
        Some(words("What do you recommend?"))
    );
}

#[test]
fn my_own_words_answer_and_a_number_before_them_takes_that_answer() {
    let writes = |says: &str| Desk::new(Shown::List).writes(says, 0);
    let with = |answer: usize, says: &str| {
        Some(vec![PartGiven {
            answers: BTreeSet::from([answer]),
            words: Some(QuestionText::new(says)),
        }])
    };
    assert_eq!(
        writes("Neither, ask Yuri"),
        Some(words("Neither, ask Yuri"))
    );
    assert_eq!(writes("1, but not on Friday"), with(1, "but not on Friday"));
    assert_eq!(writes(" 2 "), Some(number(2)));
    for says in ["1,000 is enough", "2:30", "9, or so", "1 but later"] {
        assert_eq!(writes(says), Some(words(says)), "{says}");
    }
    assert_eq!(writes("  "), None);
}

#[test]
fn a_key_is_a_letter_in_the_field_and_escape_leaves_it_with_my_words() {
    let mut desk = Desk::new(Shown::Briefing);
    desk.key("m", 0);
    assert_eq!(desk.questions.view().field, Field::HasTheKeys);
    for key in ["1", "d", "j", "b"] {
        assert_eq!(desk.questions.command_for(key, Focus::TextInPlace), None);
    }
    desk.does(QuestionsCommand::Write(QuestionText::new("Not yet")), 0);
    desk.key("escape", 0);
    assert_eq!(desk.questions.view().field, Field::HasNot);

    desk.key("j", 0);
    desk.key("k", 1_000);
    let writing = desk.questions.view().writing.clone();
    let writing = writing.expect("I can answer it");
    assert_eq!(writing.parts[0].words.as_str(), "Not yet");
    assert_eq!(desk.key("enter", 2_000), Some(words("Not yet")));
}

#[test]
fn the_field_takes_the_keys_at_once_and_sends_nothing_while_the_keys_rest() {
    let mut desk = Desk::new(Shown::Briefing);
    desk.key("1", 0);
    assert_eq!(desk.writes("Yes", 100), None);
    assert_eq!(desk.questions.view().field, Field::HasTheKeys);
    assert_eq!(desk.key("enter", 300), Some(words("Yes")));
}

#[test]
fn undo_brings_the_question_back_with_my_words() {
    let mut desk = Desk::new(Shown::Briefing);
    let open = desk.open();
    desk.writes("Ask Yuri", 0);
    assert_eq!(desk.place(), Some(1));
    desk.key("cmd-z", 100);
    assert_eq!((desk.place(), desk.open()), (Some(0), open));
    let writing = desk.questions.view().writing.clone();
    let writing = writing.expect("I can answer it again");
    assert_eq!(writing.parts[0].words.as_str(), "Ask Yuri");
}

#[test]
fn after_undo_enter_takes_what_is_recommended_and_not_the_number_that_i_took() {
    let mut desk = Desk::new(Shown::List);
    let first = desk.questions.selected().expect("I am at one").clone();
    let (recommended, _) = first.question.parts()[0].recommends().expect("it does");
    let other = if recommended == 1 { 2 } else { 1 };
    desk.does(QuestionsCommand::Choose(other), 0);
    desk.key("cmd-z", 1_000);
    assert_eq!(desk.key("enter", 2_000), Some(number(recommended)));
}

#[test]
fn a_question_of_several_parts_is_answered_as_a_whole() {
    let mut desk = Desk::new(Shown::Briefing);
    desk.goes_to(has_several_parts, 0);
    let parts = desk
        .questions
        .selected()
        .expect("I am at it")
        .question
        .parts()
        .to_vec();
    let mut now = 1_000;
    let mut last = None;
    for part in &parts {
        now += 1_000;
        assert_eq!(last, None, "it goes with the last part");
        last = desk.key("1", now);
        if part.pick == komrade_hq_questions::Pick::Several {
            desk.key("2", now);
            last = desk.key("enter", now);
        }
    }
    let expected = parts.iter().flat_map(|part| match part.pick {
        komrade_hq_questions::Pick::One => number(1),
        komrade_hq_questions::Pick::Several => numbers(&[1, 2]),
    });
    assert_eq!(last, Some(expected.collect()));
}

#[test]
fn undo_goes_one_part_back_and_a_part_can_be_gone_to() {
    let mut desk = Desk::new(Shown::List);
    desk.goes_to(has_several_parts, 0);
    let part = |desk: &Desk| {
        let writing = desk.questions.view().writing.as_ref();
        writing.map(|it| it.part)
    };
    desk.key("1", 1_000);
    assert_eq!(part(&desk), Some(1));
    desk.key("cmd-z", 1_000);
    assert_eq!(part(&desk), Some(0));
    desk.does(QuestionsCommand::GoToPart(1), 1_000);
    assert_eq!(part(&desk), Some(1));
    desk.does(QuestionsCommand::GoToPart(99), 1_000);
    assert_eq!(part(&desk), Some(1));
}

#[test]
fn what_is_answered_in_its_terminal_takes_no_key_here() {
    let mut desk = Desk::new(Shown::List);
    for kind in [Kind::Plan, Kind::Permission, Kind::Alarm] {
        desk.goes_to(|it| it.question.kind() == kind, 0);
        let place = desk.place();
        for key in ["1", "enter", "d", "p", "0", "l", "m"] {
            assert_eq!(desk.key(key, 5_000), None, "{kind:?} {key}");
        }
        assert_eq!(desk.place(), place);
        assert_eq!(desk.questions.view().writing, None);
        assert_eq!(desk.questions.view().field, Field::HasNot);
    }
}

#[test]
fn the_keys_that_answer_rest_when_the_question_changes_under_me() {
    let mut desk = Desk::new(Shown::List);
    let mut open = fixtures::open_at(at(0));
    let first = desk.questions.view().selected.clone();
    let changed = open
        .iter_mut()
        .find(|it| Some(&it.question.id) == first.as_ref());
    if let Some(komrade_hq_questions::Asked::Choice { parts }) =
        changed.map(|it| &mut it.question.asked)
    {
        parts[0].text = QuestionText::new("Something else?");
    }
    desk.questions
        .handle(QuestionsInput::Open(open.clone()), at(0));
    assert_eq!(desk.key("1", 699), None);
    // The same again is no change.
    desk.questions.handle(QuestionsInput::Open(open), at(699));
    assert_eq!(desk.key("1", 700), Some(number(1)));
}

#[test]
fn later_leaves_the_question_out_until_it_is_back() {
    let mut desk = Desk::new(Shown::List);
    let first = desk.questions.view().selected.clone();
    let waits = desk.questions.view().waits;
    desk.key("l", 0);
    assert_eq!(desk.place(), Some(1));
    assert_eq!(desk.questions.view().waits, waits - 1);

    // I come in anew.
    for shown in [Shown::Away, Shown::List] {
        desk.questions
            .handle(QuestionsInput::Shown(shown), at(10_000));
    }
    let is_there = |desk: &Desk| {
        let mut rows = desk.questions.view().rows.iter();
        rows.any(|it| Some(&it.question.id) == first.as_ref())
    };
    assert!(!is_there(&desk));
    let back_at = at(0) + komrade_hq_replies::LATER_IS;
    for event in desk.answers.handle(AnswersInput::TimePassed, back_at) {
        if let AnswersEvent::Changed(mine) = event {
            desk.questions
                .handle(QuestionsInput::Answers(mine), back_at);
        }
    }
    assert!(is_there(&desk));
    assert_eq!(desk.questions.view().waits, waits);
}

#[test]
fn what_i_said_to_a_question_that_ended_is_told_with_its_words() {
    let mut desk = Desk::new(Shown::List);
    let Some(ItemId::Question(question)) = desk.questions.view().selected.clone() else {
        panic!("it is a question")
    };
    let given = vec![PartGiven {
        answers: BTreeSet::from([1]),
        words: Some(QuestionText::new("but not on Friday")),
    }];
    let events = desk
        .questions
        .handle(QuestionsInput::Dropped { question, given }, at(0));
    let [QuestionsEvent::NotAnswered { reason, .. }] = events.as_slice() else {
        panic!("it is told, and nothing else: {events:?}")
    };
    assert!(reason.contains("but not on Friday"), "{reason}");
}
