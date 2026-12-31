//! Answering: what each key says, what goes on by itself, and when no key answers.

use std::collections::BTreeSet;

use chrono::TimeDelta;
use komrade_hq_questions::{
    AnswerOutcome, Field, Filter, ItemId, Kind, LEAVES_AFTER, Look, PartGiven, Pick, QuestionText,
    QuestionsCommand, QuestionsEvent, QuestionsInput, QuestionsState, Saying, Shown, Stands,
    fixtures, words,
};
use komrade_hq_shell::{AnswerStands, Connection, Focus, History, Timestamp, Undo};

fn at(milliseconds: i64) -> Timestamp {
    Timestamp::UNIX_EPOCH + TimeDelta::milliseconds(1_000_000 + milliseconds)
}

struct Desk {
    questions: QuestionsState,
    history: History<()>,
}

impl Desk {
    /// The questions of the fixtures, at the first one, which stands there for a while.
    fn new(shown: Shown) -> Self {
        let mut desk = Self {
            questions: QuestionsState::default(),
            history: History::default(),
        };
        desk.opens(-10_000);
        desk.questions
            .handle(QuestionsInput::Shown(shown), at(-10_000));
        if shown == Shown::List {
            desk.does(QuestionsCommand::GoOn, -10_000);
        }
        desk
    }

    fn opens(&mut self, now: i64) {
        let open = fixtures::open_at(at(0));
        self.questions.handle(fixtures::live_at(at(now)), at(now));
        self.questions.handle(QuestionsInput::Open(open), at(now));
    }

    /// Does it, and returns what I answered with it.
    fn does(&mut self, command: QuestionsCommand, now: i64) -> Option<Vec<PartGiven>> {
        let had = self.answers();
        self.questions
            .handle(QuestionsInput::Command(command), at(now));
        self.is_told();
        let mut given = self.answers().into_iter();
        let given = given.find(|it| !had.contains(it))?.1;
        (!given.is_empty()).then_some(given)
    }

    /// All that I answered, by its question.
    fn answers(&self) -> Vec<(ItemId, Vec<PartGiven>)> {
        let rows = self.questions.view().rows.iter();
        let mine = rows.filter_map(|it| {
            let mine = it.mine.as_ref()?;
            Some((it.question.id.clone(), mine.given.clone()))
        });
        mine.collect()
    }

    fn key(&mut self, key: &str, now: i64) -> Option<Vec<PartGiven>> {
        let focus = match self.questions.view().field {
            Field::HasTheKeys => Focus::TextInPlace,
            Field::HasNot => Focus::Tab,
        };
        let command = self.questions.command_for(key, focus)?;
        self.does(command, now)
    }

    /// Takes back what I did last, as the app does.
    fn undo(&mut self, now: i64) {
        self.is_told();
        let command = match self.history.undo() {
            Some(Undo::Answer(question)) => QuestionsCommand::TakeBack(ItemId::Question(question)),
            Some(Undo::Part(question)) => QuestionsCommand::TakeBackAPart(question),
            _ => return,
        };
        self.does(command, now);
    }

    /// The history of the window hears what there is to take back, as it does after each input.
    fn is_told(&mut self) {
        let answers = self.questions.answers_to_take_back();
        self.history.answers_are(answers);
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
        if shown == Shown::List {
            assert_eq!(desk.key("enter", 0), None, "it opens the question");
        }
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
    assert!(writing.parts[0].has_a_draft());
    assert_eq!(desk.key("enter", 2_000), None, "I left it as a draft");
    desk.key("m", 3_000);
    assert_eq!(desk.key("enter", 3_000), Some(words("Not yet")));
}

#[test]
fn the_answer_that_is_framed_is_the_one_that_enter_takes() {
    let framed = |desk: &Desk| {
        let view = desk.questions.view();
        let question = &desk.questions.selected()?.question;
        view.writing.as_ref()?.enter_takes(question)
    };
    let mut desk = Desk::new(Shown::List);
    let first = framed(&desk).expect("the first one recommends an answer");
    desk.does(QuestionsCommand::Write(QuestionText::new("But")), 0);
    assert_eq!(framed(&desk), None, "there is a draft");
    desk.does(QuestionsCommand::Write(QuestionText::new("")), 0);
    assert_eq!(framed(&desk), Some(first));
    assert_eq!(desk.key("enter", 0), Some(number(first)));

    desk.goes_to(|it| it.question.kind() == Kind::Final, 1_000);
    let question = &desk.questions.selected().expect("I am at it").question;
    let part = &question.parts()[0];
    assert!(part.recommends().is_some());
    let says = komrade_hq_questions::words::by_its_number(question, part);
    assert_eq!(says, Some("Cannot be undone: press its number"));
    assert_eq!(framed(&desk), None);
}

#[test]
fn no_key_answers_in_the_table_and_enter_opens_the_question() {
    let mut desk = Desk::new(Shown::Briefing);
    desk.questions
        .handle(QuestionsInput::Shown(Shown::Away), at(0));
    desk.questions
        .handle(QuestionsInput::Shown(Shown::List), at(0));
    assert_eq!(desk.questions.view().look, Look::Table);
    assert!(desk.questions.view().writing.is_none());
    for key in ["1", "d", "p", "0", "l", "m"] {
        assert_eq!(desk.key(key, 5_000), None, "{key}");
        assert_eq!(desk.questions.view().look, Look::Table, "{key}");
        assert_eq!(desk.questions.view().field, Field::HasNot, "{key}");
    }
    assert!(desk.answers().is_empty());

    assert_eq!(desk.key("enter", 6_000), None);
    assert_eq!(desk.questions.view().look, Look::WithTheQuestion);
    assert_eq!(desk.key("enter", 6_100), None, "it was pressed twice");
    assert!(desk.key("1", 6_300).is_some());

    let back = desk.questions.goes_back_by("escape");
    desk.does(back.expect("it goes to the table"), 7_000);
    assert_eq!(desk.questions.view().look, Look::Table);
    assert_eq!(desk.questions.goes_back_by("escape"), None);
}

#[test]
fn a_draft_goes_out_by_enter_in_the_field_alone() {
    let with_a_draft = |is_it: fn(&komrade_hq_questions::RowView) -> bool| {
        let mut desk = Desk::new(Shown::List);
        desk.goes_to(is_it, 0);
        desk.key("m", 1_000);
        desk.does(QuestionsCommand::Write(QuestionText::new("1, but")), 1_000);
        desk.key("escape", 1_000);
        desk
    };
    let is_final = |it: &komrade_hq_questions::RowView| it.question.kind() == Kind::Final;
    assert_eq!(with_a_draft(is_final).key("enter", 5_000), None);
    assert_eq!(with_a_draft(is_final).key("1", 5_000), Some(number(1)));
    let is_first = |_: &komrade_hq_questions::RowView| true;
    assert_eq!(with_a_draft(is_first).key("enter", 5_000), None);
    let none = Some(words("None of these."));
    assert_eq!(with_a_draft(is_first).key("0", 5_000), none);

    // It is no answer to its part either.
    let mut desk = with_a_draft(has_several_parts);
    desk.does(QuestionsCommand::GoToPart(1), 5_000);
    desk.key("1", 5_000);
    desk.key("enter", 5_000);
    desk.key("1", 5_000);
    let writing = desk.questions.view().writing.clone();
    let writing = writing.expect("the first part has no answer yet");
    assert!(writing.part == 0 && writing.parts[0].is_empty());
}

#[test]
fn an_answer_that_i_sent_from_the_field_and_took_out_again_is_none() {
    let mut desk = Desk::new(Shown::List);
    desk.goes_to(has_several_parts, 0);
    let several = |desk: &Desk| {
        let question = &desk.questions.selected().expect("I am at it").question;
        let mut parts = question.parts().iter();
        let several = parts.position(|it| it.pick == Pick::Several);
        several.expect("it has a part where I can choose several")
    };
    let several = several(&desk);
    desk.does(QuestionsCommand::GoToPart(several), 1_000);
    assert_eq!(desk.writes("1", 1_000), None);
    desk.key("escape", 1_000);
    desk.does(QuestionsCommand::GoToPart(several), 1_000);
    desk.key("1", 1_000);
    let part = |desk: &Desk| {
        let writing = desk.questions.view().writing.clone();
        writing.expect("I can answer it").parts[several].clone()
    };
    assert!(part(&desk).is_empty());

    // The others have an answer, and it is not sent without this one.
    desk.key("enter", 1_000);
    for other in 0..part_count(&desk) {
        if other != several {
            desk.does(QuestionsCommand::GoToPart(other), 1_000);
            assert_eq!(desk.key("1", 1_000), None);
        }
    }
    assert!(part(&desk).is_empty());
    desk.does(QuestionsCommand::GoToPart(several), 1_000);
    desk.key("2", 1_000);
    let given = desk.key("enter", 1_000).expect("each part has one now");
    assert_eq!(given[several], numbers(&[2])[0]);
}

fn part_count(desk: &Desk) -> usize {
    let selected = desk.questions.selected();
    selected.map_or(0, |it| it.question.parts().len())
}

#[test]
fn undo_brings_back_all_that_i_typed_and_sending_it_says_the_same() {
    let mut desk = Desk::new(Shown::List);
    let given = desk.writes("1, but not on Friday", 0);
    assert!(given.is_some());
    desk.undo(1_000);
    let here = |desk: &Desk| {
        let writing = desk.questions.view().writing.clone();
        let writing = writing.expect("I can answer it again");
        writing.parts[writing.part].clone()
    };
    assert_eq!(here(&desk).words.as_str(), "1, but not on Friday");
    assert!(here(&desk).taken().is_empty());
    assert_eq!(desk.key("enter", 2_000), None, "it is a draft again");
    desk.key("m", 3_000);
    assert_eq!(desk.key("enter", 3_000), given);

    // The same for a part.
    let mut desk = Desk::new(Shown::List);
    desk.goes_to(has_several_parts, 0);
    assert_eq!(desk.writes("2, for now", 1_000), None);
    desk.key("escape", 1_000);
    desk.undo(2_000);
    assert_eq!(here(&desk).words.as_str(), "2, for now");
    assert!(here(&desk).is_empty() && here(&desk).has_a_draft());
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
    desk.undo(100);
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
    desk.undo(1_000);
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
    desk.undo(1_000);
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
    assert_eq!(desk.questions.view().waits, waits, "it is open still");
    assert_eq!(desk.questions.view().for_later, 0, "its row is there");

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
    let view = desk.questions.view();
    assert_eq!((view.for_later, view.waits), (1, waits));
    assert_eq!(view.rows.len() + view.for_later, waits);
    let back_at = at(0) + komrade_hq_questions::LATER_IS;
    desk.questions.handle(QuestionsInput::TimePassed, back_at);
    assert!(is_there(&desk));
    assert_eq!(desk.questions.view().waits, waits);
}

#[test]
fn a_line_under_the_list_brings_back_what_is_for_later() {
    let mut desk = Desk::new(Shown::List);
    let first = desk.questions.view().selected.clone();
    desk.key("l", 0);
    for shown in [Shown::Away, Shown::List] {
        desk.questions
            .handle(QuestionsInput::Shown(shown), at(10_000));
    }
    let many = desk.questions.view().rows.len();
    for _ in 0..many {
        assert!(!desk.questions.view().is_at_later);
        desk.key("j", 20_000);
    }
    assert!(desk.questions.view().is_at_later);
    desk.key("j", 20_000);
    assert!(desk.questions.view().is_at_later, "it is the last line");
    desk.key("k", 20_000);
    assert_eq!(desk.place(), Some(many - 1));

    desk.key("j", 20_000);
    desk.key("enter", 20_000);
    let view = desk.questions.view();
    assert_eq!((view.for_later, view.is_at_later), (0, false));
    assert_eq!(view.selected, first);
}

#[test]
fn when_all_that_is_open_is_for_later_enter_brings_it_back_and_it_is_no_silence() {
    for shown in [Shown::List, Shown::Briefing] {
        let mut desk = Desk::new(shown);
        let mut open = fixtures::open_at(at(0));
        let first = desk.questions.view().selected.clone();
        open.retain(|it| Some(&it.question.id) == first.as_ref());
        desk.questions.handle(QuestionsInput::Open(open), at(0));
        desk.key("l", 1_000);
        let view = desk.questions.view();
        assert_eq!((view.waits, view.later, view.is_at_later), (1, 1, true));
        desk.key("enter", 5_000);
        let view = desk.questions.view();
        assert_eq!((view.later, view.is_at_later), (0, false));
        assert!(view.selected.is_some());
    }
}

/// Types `sentence` as the window does: a key that runs a command does that, and writes nothing.
fn types(desk: &mut Desk, sentence: &str, now: i64) {
    for letter in sentence.chars() {
        let key = letter.to_string();
        let focus = match desk.questions.view().field {
            Field::HasTheKeys => Focus::TextInPlace,
            Field::HasNot => Focus::Tab,
        };
        assert_eq!(focus, Focus::TextInPlace, "{key} would be a command");
        assert_eq!(desk.questions.command_for(&key, focus), None);
        let words = format!("{}{key}", typed(desk));
        desk.does(QuestionsCommand::Write(QuestionText::new(words)), now);
    }
}

fn typed(desk: &Desk) -> String {
    let writing = desk.questions.view().writing.as_ref();
    let here = writing
        .and_then(|it| it.here())
        .expect("the field is there");
    here.words.as_str().to_owned()
}

#[test]
fn the_rest_of_my_sentence_stays_in_the_field_when_its_question_ends() {
    let first = Desk::new(Shown::List).questions.view().selected.clone();
    let is_first =
        |it: &komrade_hq_questions::OpenQuestion| Some(&it.question.id) == first.as_ref();
    let fewer = || {
        let mut open = fixtures::open_at(at(0));
        open.retain(|it| !is_first(it));
        QuestionsInput::Open(open)
    };
    let answered = || {
        let mut open = fixtures::open_at(at(0));
        let mine = open.iter_mut().find(|it| is_first(it));
        let mine = mine.expect("I am at one");
        mine.waits_for_me = false;
        mine.sent = Some(komrade_hq_questions::Sent {
            given: number(1),
            at: at(0),
        });
        QuestionsInput::Open(open)
    };
    let none = || QuestionsInput::Open(Vec::new());
    let not_served = || {
        QuestionsInput::Stands(Stands {
            connection: Connection::NotServed,
            live_at: None,
        })
    };
    let ends: [&dyn Fn() -> QuestionsInput; 4] = [&fewer, &answered, &none, &not_served];
    for shown in [Shown::List, Shown::Briefing] {
        for end in ends {
            let mut desk = Desk::new(shown);
            desk.key("m", 0);
            types(&mut desk, "do not ", 0);
            let events = desk.questions.handle(end(), at(1_000));
            assert!(!events.contains(&QuestionsEvent::FieldLeft));
            let rest = "touch the old table, just add 1";
            types(&mut desk, rest, 5_000);

            assert_eq!(typed(&desk), format!("do not {rest}"));
            assert_eq!(desk.place(), Some(0));
        }
        let mut desk = Desk::new(shown);
        desk.key("m", 0);
        types(&mut desk, "do not ", 0);
        desk.questions.handle(fewer(), at(1_000));
        types(&mut desk, "touch", 5_000);
        assert_eq!(desk.key("enter", 5_000), None, "nobody waits for it");
        assert_eq!(typed(&desk), "do not touch");
        assert!(desk.questions.view().rows[0].ended.is_some());
        desk.key("escape", 5_000);
        assert_eq!(desk.questions.view().field, Field::HasNot);
        assert_eq!(typed(&desk), "do not touch", "it stays with its question");
        assert_eq!(desk.key("enter", 9_000), None);
        assert_eq!(desk.questions.view().leaves, None, "nothing is sent");
    }
}

#[test]
fn undo_takes_back_what_i_did_last_whether_it_is_a_part_or_an_answer() {
    let mut desk = Desk::new(Shown::List);
    let part = |desk: &Desk| {
        let writing = desk.questions.view().writing.as_ref();
        writing.map(|it| it.part)
    };
    // An answer, and then a part of another question.
    desk.key("1", 0);
    desk.goes_to(has_several_parts, 1_000);
    desk.key("1", 2_000);
    desk.undo(2_100);
    assert_eq!(part(&desk), Some(0));
    assert_eq!(desk.answers().len(), 1);
    desk.undo(2_200);
    assert!(desk.answers().is_empty());
    assert_eq!(desk.place(), Some(0));

    // A part, and then the answer to another one.
    let mut desk = Desk::new(Shown::List);
    desk.goes_to(has_several_parts, 0);
    desk.key("1", 1_000);
    desk.goes_to(|it| !has_several_parts(it), 2_000);
    desk.key("1", 3_000);
    desk.goes_to(has_several_parts, 4_000);
    desk.undo(4_100);
    assert!(desk.answers().is_empty());
    desk.undo(4_200);
    assert_eq!(part(&desk), Some(0));
}

#[test]
fn undo_is_mine_from_anywhere_for_a_moment_after_an_answer_left() {
    let mut desk = Desk::new(Shown::List);
    desk.key("1", 0);
    desk.questions
        .handle(QuestionsInput::Shown(Shown::Away), at(1_000));
    let left = 8_000;
    desk.questions.handle(QuestionsInput::TimePassed, at(left));
    let [just_left] = &desk.questions.answers_to_take_back()[..] else {
        panic!("there is one")
    };
    assert_eq!(just_left.stands, AnswerStands::JustLeft);
    let id = ItemId::Question(just_left.question.clone());
    let undo = QuestionsInput::Command(QuestionsCommand::TakeBack(id));
    let events = desk.questions.handle(undo, at(left + 100));
    assert!(matches!(events[..], [QuestionsEvent::TooLate { .. }]));

    desk.questions
        .handle(QuestionsInput::TimePassed, at(left + 5_000));
    assert_eq!(desk.questions.answers_to_take_back(), []);
}

#[test]
fn the_parts_of_an_answer_that_was_sent_are_nothing_to_take_back_any_more() {
    let mut desk = Desk::new(Shown::List);
    desk.goes_to(has_several_parts, 0);
    let here = desk.questions.selected().expect("I am at it");
    let parts = here.question.parts().to_vec();
    let mut now = 1_000;
    let mut sent = None;
    for part in &parts {
        now += 1_000;
        sent = desk.key("1", now);
        if part.pick == Pick::Several {
            sent = desk.key("enter", now);
        }
    }
    assert!(sent.is_some());
    let steps = desk.questions.answers_to_take_back();
    assert!(steps.len() > 1, "undo goes from the answer into its parts");

    let left = now + 8_000;
    let events = desk.questions.handle(QuestionsInput::TimePassed, at(left));
    let [QuestionsEvent::Answer { question, .. }] = &events[..] else {
        panic!("the answer leaves: {events:?}");
    };
    let came = QuestionsInput::Came {
        question: question.clone(),
        outcome: AnswerOutcome::Sent,
    };
    desk.questions.handle(came, at(left));
    desk.questions
        .handle(QuestionsInput::TimePassed, at(left + 5_000));
    assert_eq!(desk.questions.answers_to_take_back(), []);
}

#[test]
fn enter_opens_what_came_after_all_was_over_and_does_not_stop_at_the_table() {
    let mut questions = QuestionsState::default();
    questions.handle(fixtures::live_at(at(0)), at(0));
    questions.handle(QuestionsInput::Open(Vec::new()), at(0));
    questions.handle(QuestionsInput::Shown(Shown::List), at(0));
    let open = fixtures::open_at(at(0));
    questions.handle(QuestionsInput::Open(open), at(1_000));
    if questions.view().selected.is_some() {
        panic!("nobody chose one")
    }
    let go_on = QuestionsInput::Command(QuestionsCommand::GoOn);
    questions.handle(go_on, at(2_000));
    assert_eq!(questions.view().look, Look::WithTheQuestion);
    assert!(questions.view().selected.is_some());
}

#[test]
fn undo_in_the_table_takes_back_no_part_that_is_out_of_sight() {
    let mut desk = Desk::new(Shown::List);
    desk.goes_to(has_several_parts, 0);
    assert_eq!(desk.does(QuestionsCommand::Choose(1), 1_000), None);
    let part = |desk: &Desk| {
        let writing = desk.questions.view().writing.as_ref();
        writing.map(|it| it.part)
    };
    assert_eq!(part(&desk), Some(1));

    desk.does(QuestionsCommand::ShowTable, 2_000);
    assert!(!desk.history.can_undo());
    desk.undo(3_000);
    desk.does(QuestionsCommand::GoOn, 4_000);
    assert_eq!(part(&desk), Some(1), "it is as it was");
    desk.undo(5_000);
    assert_eq!(part(&desk), Some(0));
}

#[test]
fn undo_next_to_an_answer_takes_back_that_one_and_no_part_that_i_gave_after_it() {
    let mut desk = Desk::new(Shown::Briefing);
    desk.goes_to(|it| !has_several_parts(it), 0);
    desk.does(QuestionsCommand::Choose(1), 1_000);
    let last = desk.questions.view().answered_last.clone();
    let last = last.expect("the Briefing says it");
    desk.goes_to(has_several_parts, 2_000);
    desk.does(QuestionsCommand::Choose(1), 3_000);
    let parts = |desk: &Desk| {
        let steps = desk.questions.answers_to_take_back().into_iter();
        let parts = steps.filter(|it| matches!(it.stands, AnswerStands::Part { .. }));
        parts.count()
    };
    assert_eq!(parts(&desk), 1);

    desk.does(QuestionsCommand::TakeBack(last), 4_000);

    assert!(desk.answers().is_empty());
    assert_eq!(parts(&desk), 1);
}

#[test]
fn no_key_answers_for_a_moment_when_i_come_back_from_what_is_decided() {
    let mut desk = Desk::new(Shown::List);
    desk.does(QuestionsCommand::ToggleDecided, 0);
    desk.does(QuestionsCommand::ToggleDecided, 1_000);
    assert_eq!(desk.does(QuestionsCommand::Choose(1), 1_100), None);
    assert!(desk.does(QuestionsCommand::Choose(1), 1_300).is_some());
}

#[test]
fn what_did_not_leave_yet_is_told_wherever_no_row_says_it() {
    let mut desk = Desk::new(Shown::List);
    let first = desk.questions.view().selected.clone();
    desk.does(QuestionsCommand::Choose(1), 0);
    assert_eq!(desk.questions.view().leaves, None, "its row says it");

    let leaves = |desk: &Desk| {
        let leaves = desk.questions.view().leaves.as_ref();
        leaves.map(|it| (it.question.id.clone(), it.others))
    };
    let first = first.expect("there is one");
    desk.does(QuestionsCommand::Show(Filter::Decided), 1_000);
    assert_eq!(leaves(&desk), Some((first.clone(), 0)));
    desk.does(QuestionsCommand::Show(Filter::Open), 1_000);
    assert_eq!(leaves(&desk), None);

    let second = desk.questions.view().selected.clone();
    let second = second.expect("there is another one");
    desk.does(QuestionsCommand::Choose(1), 2_000);
    desk.questions
        .handle(QuestionsInput::Shown(Shown::Away), at(3_000));
    assert_eq!(leaves(&desk), Some((second.clone(), 1)));

    desk.does(QuestionsCommand::TakeBack(second), 4_000);
    assert_eq!(leaves(&desk), Some((first, 0)));
    let left = LEAVES_AFTER.num_milliseconds();
    desk.questions.handle(QuestionsInput::TimePassed, at(left));
    assert_eq!(leaves(&desk), None);
}

#[test]
fn the_key_takes_back_the_answer_that_is_said_to_leave_whatever_i_did_after_it() {
    let mut desk = Desk::new(Shown::List);
    let answered = desk.questions.view().selected.clone();
    desk.does(QuestionsCommand::Choose(1), 0);
    let waits = |it: &komrade_hq_questions::RowView| it.is_open() && it.mine.is_none();
    desk.goes_to(|it| waits(it) && !has_several_parts(it), 1_000);
    desk.does(QuestionsCommand::Later, 2_000);
    desk.goes_to(has_several_parts, 3_000);
    desk.does(QuestionsCommand::Choose(1), 4_000);
    desk.does(QuestionsCommand::Show(Filter::Decided), 5_000);
    let leaves = |desk: &Desk| {
        let leaves = desk.questions.view().leaves.as_ref();
        leaves.map(|it| it.question.id.clone())
    };
    assert_eq!(leaves(&desk), answered);

    desk.undo(6_000);
    assert_eq!(leaves(&desk), None);
    assert_eq!(desk.questions.view().selected, answered);
}

#[test]
fn the_line_has_an_answer_that_i_chose_whole_and_the_beginning_of_long_words_of_my_own() {
    let mut desk = Desk::new(Shown::List);
    desk.does(QuestionsCommand::Choose(1), 0);
    desk.questions
        .handle(QuestionsInput::Shown(Shown::Away), at(1_000));
    let mut leaves = desk.questions.view().leaves.clone().expect("it is held");
    let chosen = leaves.question.parts()[0].choices[0].answer.as_str();
    assert_eq!(words::leaves(&leaves), chosen.trim_end_matches('.'));

    let mine =
        "Take the first one, but only once the shops are closed, and tell me when it is done";
    leaves.mine.given = vec![PartGiven {
        answers: BTreeSet::new(),
        words: Some(QuestionText::new(mine)),
    }];
    let says = "“Take the first one, but only once the shops are closed, and…”";
    assert_eq!(words::leaves(&leaves), says);
}

#[test]
fn what_is_for_later_is_not_about_to_leave() {
    let mut desk = Desk::new(Shown::List);
    desk.does(QuestionsCommand::Later, 0);
    desk.questions
        .handle(QuestionsInput::Shown(Shown::Away), at(1_000));
    assert!(desk.questions.view().answered_last.is_some());
    assert_eq!(desk.questions.view().leaves, None);
}
