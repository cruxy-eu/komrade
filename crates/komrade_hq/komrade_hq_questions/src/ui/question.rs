//! One question with everything that is known of it: who asks, what each answer leads to, and the facts next to it.

use std::rc::Rc;

use crate::answers::{AnswerIs, Holds};
use gpui::{Div, Entity, FontWeight, Hsla, SharedString, Stateful, div, prelude::*, px};
use gpui_component::input::{Textarea, TextareaState};
use komrade_hq_theme::bits::{kbd, once};
use komrade_hq_theme::{Icon, Theme};
use komrade_questions_api::{PartGiven, QuestionText};

use super::code::{self, CodePane};
use super::delete;
use super::written::Writes;
use super::{Around, DIMMED, Run};
use crate::code::CodeIs;
use crate::question::{
    Advice, AnsweredWhere, Asked, Choice, Ended, Kind, Part, Pick, Reference, Undoing,
};
use crate::state::{Another, Field, QuestionsCommand, RowIs, RowView, WritingIs};
use crate::words;
use crate::writing::{Began, Saying, Writing, says};

/// How wide the question is, the facts next to it, and what is between them.
const WIDTH: f32 = 680.;
const FACTS_WIDTH: f32 = 200.;
const GAP: f32 = 44.;

/// What stays free at both sides at least.
const MARGIN: f32 = 24.;

/// What I have for the question that I am at, and its field, of which there is one.
pub(super) struct Answering<'a> {
    pub writing: &'a Writing,
    pub is: WritingIs,
    pub field: &'a Entity<TextareaState>,
    /// Whether I am typing in it.
    pub keys: Field,
}

/// What I have for the part that I am at, and the answer that `⏎` takes for it.
#[derive(Clone, Copy)]
struct Here<'a> {
    began: &'a Began,
    by_enter: Option<usize>,
    /// What I answered before, with what is said of it, while I give another answer.
    before: Option<(&'a PartGiven, &'static str)>,
}

/// The question of `row`, in the middle of so much `width`. Where the facts have no room next to it they are under it.
pub(super) fn question(
    row: &RowView,
    answering: Option<&Answering>,
    (code_is, code): (&CodeIs, &CodePane),
    around: &Around,
    width: f32,
    theme: &Theme,
    run: &Run,
) -> Div {
    let has_room = width >= WIDTH + GAP + FACTS_WIDTH + 2. * MARGIN;
    let not_sent = answering.filter(|it| it.is == WritingIs::NotSent);
    let is_decided = matches!(row.is, RowIs::Decided(_));
    let is_over = row.is == RowIs::Left && not_sent.is_none();
    let given = given_of(row);
    let several = row.question.parts().len() > 1;
    let writes = Writes::new(theme, run);
    let mut code = code::code(row, code_is, code, theme, run);
    let asked = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .map(|it| match has_room {
            true => it.w(px(WIDTH)).flex_none(),
            false => it.w_full().max_w(px(WIDTH)),
        })
        .child(who_asks(row, around, theme))
        .map(|it| match &row.question.asked {
            Asked::Choice { parts }
                if row.takes_an_answer() || not_sent.is_some() && !is_decided =>
            {
                it.child(to_answer(row, parts, answering, code.take(), &writes))
            }
            Asked::Choice { parts } => it
                .children(parts.iter().enumerate().map(|(at, part)| {
                    let given = given.map(|it| it.get(at));
                    let nth = Nth { part, at };
                    part_of(nth, several, code.take(), given, None, &writes)
                }))
                .children(not_sent.map(|it| {
                    let at = it.writing.part;
                    let steps = several.then(|| steps(parts, at, Some(it.writing), theme, run));
                    div().children(steps).child(field_of(Some(it), None, theme))
                })),
            Asked::Plan { title: says, plan } => {
                it.child(writes.title("plan", says))
                    .child(boxed(theme).child(writes.text(
                        "steps",
                        words::written,
                        plan,
                        theme.text_2,
                    )))
            }
            Asked::Alarm { title: says, more } => {
                it.child(writes.title("alarm", says))
                    .children(more.as_ref().map(|it| {
                        let more = writes.text("more", words::written, it, theme.text_2);
                        more.text_size(px(14.))
                    }))
            }
            Asked::Permission { wants } => it
                .child(heading(words::title(&row.question), theme))
                .children(wants.as_ref().map(|wants| {
                    boxed(theme)
                        .child(wants.as_str().to_owned())
                        .font_family(theme.mono.clone())
                        .text_size(theme.code_size)
                })),
            Asked::SomethingElse => it.child(heading(words::title(&row.question), theme)),
        })
        .children(how_it_stands(row, around, theme, run))
        .children(delete::delete(&row.deletion, theme, run))
        .children(not_sent.map(|it| {
            let says = match it.keys {
                Field::HasTheKeys => words::NOTHING_IS_SENT,
                Field::HasNot => words::WAS_NOT_SENT,
            };
            div().text_color(theme.orange).child(says)
        }));
    let facts = facts(row, around, theme, run);
    div()
        .w_full()
        .flex()
        .justify_center()
        .px(px(MARGIN))
        .when(is_over, |it| it.opacity(DIMMED))
        .map(|it| match has_room {
            true => it
                .gap(px(GAP))
                .child(asked)
                .child(facts.w(px(FACTS_WIDTH)).flex_none().flex_col().gap(px(17.))),
            false => it.child(
                div()
                    .w_full()
                    .max_w(px(WIDTH))
                    .flex()
                    .flex_col()
                    .gap(px(24.))
                    .child(asked)
                    .child(facts.flex_wrap().gap_x(px(32.)).gap_y(px(14.))),
            ),
        })
}

/// What I answered, when it is known.
fn given_of(row: &RowView) -> Option<&[PartGiven]> {
    let sent = match &row.is {
        RowIs::Open { sent, .. } => sent.as_ref(),
        RowIs::Left | RowIs::Decided(_) => None,
    };
    // What the daemon has is newer than what I sent from here.
    if let Some(mine) = &row.mine
        && (sent.is_none() || mine.is != AnswerIs::Sent)
    {
        return Some(&mine.given);
    }
    match &row.is {
        RowIs::Open { sent, .. } => sent.as_ref().map(|it| it.given.as_slice()),
        RowIs::Left => None,
        RowIs::Decided(ended) => Some(ended.given()),
    }
}

fn who_asks(row: &RowView, around: &Around, theme: &Theme) -> Div {
    let standing = match &row.is {
        RowIs::Open { standing, .. } => words::standing(*standing, around.clock.now),
        RowIs::Left | RowIs::Decided(_) => None,
    };
    let colour = stands_still_in(row.question.kind(), theme);
    let ring = ring(colour).child(dot(colour));
    div()
        .flex()
        .items_center()
        .gap(px(9.))
        .text_color(theme.muted)
        .children(standing.is_some().then_some(ring))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(theme.mono.clone())
                .text_size(px(12.))
                .text_color(theme.text_2)
                .child(words::whole_name(&row.question.asker)),
        )
        .children(
            row.question
                .references
                .iter()
                .map(|it| reference(it, theme)),
        )
        .children(words::asks_or_asked(row))
        .child(div().flex_1())
        .children(standing.map(|(does, so_long)| {
            div()
                .flex_none()
                .flex()
                .gap(px(4.))
                .child(div().text_color(colour).child(does))
                .child(so_long)
        }))
}

/// The colour of one that stands still.
pub(super) fn stands_still_in(kind: Kind, theme: &Theme) -> Hsla {
    match kind {
        Kind::Alarm => theme.orange,
        Kind::Question | Kind::Final | Kind::Plan | Kind::Permission | Kind::SomethingElse => {
            theme.blue
        }
    }
}

/// What stands before who asks: with a dot in it, that one stands still.
pub(super) fn ring(colour: Hsla) -> Div {
    div()
        .size(px(12.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(colour)
}

pub(super) fn dot(colour: Hsla) -> Div {
    div().flex_none().size(px(5.)).rounded_full().bg(colour)
}

fn reference(it: &Reference, theme: &Theme) -> Div {
    let icon = match it {
        Reference::PullRequest(_) => Some(Icon::PullRequest),
        Reference::Ticket(_) => None,
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(6.))
        .py(px(1.))
        .rounded(px(5.))
        .bg(theme.raised)
        .text_size(theme.small_size)
        .text_color(theme.text_2)
        .children(icon.map(|it| it.in_colour(theme.muted)))
        .child(words::reference(it))
}

fn heading(says: String, theme: &Theme) -> Div {
    div()
        .text_size(px(20.))
        .line_height(px(27.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text)
        .child(says)
}

/// A text of more than a line that is not mine and not its question.
fn boxed(theme: &Theme) -> Div {
    div()
        .p(px(12.))
        .rounded(px(8.))
        .bg(theme.panel_2)
        .text_color(theme.text_2)
}

/// The question while I can answer it: one part, with what I have for it, and under it what I can say else.
fn to_answer(
    row: &RowView,
    parts: &[Part],
    answering: Option<&Answering>,
    code: Option<Div>,
    writes: &Writes<'_>,
) -> Div {
    let Writes { theme, run, .. } = *writes;
    let at = answering.map_or(0, |it| it.writing.part);
    let Some(part) = parts.get(at) else {
        return div();
    };
    let began = answering.and_then(|it| it.writing.here());
    let is_taken = began.is_some_and(|it| !it.taken().is_empty());
    let several = parts.len() > 1;
    let steps = several.then(|| steps(parts, at, answering.map(|it| it.writing), theme, run));
    let that_is_all = (part.pick == Pick::Several).then(|| {
        let go_on = button("that-is-all", QuestionsCommand::GoOn, theme, run);
        go_on
            .when(is_taken, |it| it.bg(theme.accent).text_color(gpui::white()))
            .child(words::THAT_IS_ALL)
            .child(kbd("↵", theme))
    });
    let say = |name: &'static str, saying| {
        row.question.takes(saying).then(|| {
            button(name, QuestionsCommand::Say(saying), theme, run).child(name_of(saying, part))
        })
    };
    let you_decide = say("you-decide", Saying::YouDecide);
    let explain = say("explain", Saying::Explain);
    let none = say("none-of-these", Saying::NoneOfThese);
    let is_left = answering.is_some_and(|it| it.keys == Field::HasNot);
    let is_a_draft = is_left && row.takes_an_answer() && began.is_some_and(Began::has_a_draft);
    let draft = is_a_draft.then(|| {
        div()
            .flex_none()
            .text_size(theme.small_size)
            .text_color(theme.orange)
            .child(words::DRAFT)
    });
    let by_enter = answering.filter(|_| row.takes_an_answer());
    let by_enter = by_enter.and_then(|it| it.writing.enter_takes(&row.question));
    let before = match (&row.is, row.another) {
        (RowIs::Decided(ended), Another::IsWritten) => {
            let given = ended.given().get(at);
            given.map(|it| (it, words::is_the_one_before(ended)))
        }
        _ => None,
    };
    let here = began.map(|began| Here {
        began,
        by_enter,
        before,
    });
    let by_its_number = row
        .takes_an_answer()
        .then(|| words::by_its_number(&row.question, part));
    let by_its_number = by_its_number.flatten().map(|says| {
        div()
            .mt(px(8.))
            .text_size(theme.small_size)
            .text_color(theme.muted)
            .child(says)
    });
    let is_changed = row.another == Another::IsWritten;
    let later =
        (!is_changed).then(|| button("later", QuestionsCommand::Later, theme, run).child("Later"));
    div()
        .flex()
        .flex_col()
        .children(steps.map(|it| it.mb(px(12.))))
        .child(part_of(Nth { part, at }, false, code, None, here, writes))
        .children(by_its_number)
        .children(row.takes_an_answer().then(|| {
            div()
                .mt(px(12.))
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .children(that_is_all)
                .children(you_decide)
                .children(explain)
                .children(later)
                .children(none)
        }))
        .child(field_of(answering, draft, theme))
}

/// The field for my own words, with what is said next to it.
fn field_of(answering: Option<&Answering>, says: Option<Div>, theme: &Theme) -> Div {
    let field = match answering {
        Some(it) => div()
            .flex_1()
            .min_w_0()
            .child(Textarea::new(it.field).appearance(false).bordered(false)),
        None => div().text_color(theme.faint).child(words::OWN_WORDS),
    };
    div()
        .mt(px(9.))
        .min_h(px(38.))
        .flex()
        .items_center()
        .px(px(12.))
        .py(px(4.))
        .rounded(px(9.))
        .bg(theme.raised)
        .gap(px(12.))
        .child(field)
        .children(says)
}

fn name_of(saying: Saying, part: &Part) -> &'static str {
    match saying {
        Saying::YouDecide => "You decide",
        Saying::Explain if part.recommends().is_some() => "Explain",
        Saying::Explain => says(saying, part),
        Saying::NoneOfThese => "None of these",
    }
}

/// The parts of a question by their names, of which I am at one. Those that I have something for have a tick.
fn steps(parts: &[Part], at: usize, writing: Option<&Writing>, theme: &Theme, run: &Run) -> Div {
    let step = |(number, part): (usize, &Part)| {
        let is_here = number == at;
        let began = writing.and_then(|it| it.parts.get(number));
        let is_done = !is_here && began.is_some_and(|it| !it.is_empty());
        let name = part.title.as_ref().map(words::without_marks);
        let name = name.unwrap_or_else(|| format!("{}", number + 1));
        let run = Rc::clone(run);
        let hover = theme.hover;
        div()
            .id(("part", number))
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(26.))
            .px(px(10.))
            .rounded(px(7.))
            .cursor_pointer()
            .map(|it| match is_here {
                true => it.bg(theme.select).text_color(theme.text),
                false => it
                    .text_color(theme.muted)
                    .hover(move |style| style.bg(hover)),
            })
            .on_click(once(move |window, cx| {
                run(QuestionsCommand::GoToPart(number), window, cx);
            }))
            .children(is_done.then(|| Icon::Tick.in_colour(theme.green)))
            .child(name)
    };
    let steps = parts.iter().enumerate().map(step);
    div().flex().flex_wrap().gap(px(4.)).children(steps)
}

pub(super) fn button(
    name: &'static str,
    command: QuestionsCommand,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let run = Rc::clone(run);
    let hover = theme.hover;
    div()
        .id(name)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(30.))
        .px(px(12.))
        .rounded(px(7.))
        .bg(theme.raised)
        .text_color(theme.text_2)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .on_click(once(move |window, cx| run(command.clone(), window, cx)))
}

/// A part of a question, and which one it is, from 0.
#[derive(Clone, Copy)]
struct Nth<'a> {
    part: &'a Part,
    at: usize,
}

/// One part of a question, with the `code` of the question before its answers. `here` is there while I can answer it, and `given` is there once it is answered or over, and has what I said to it, if I did.
fn part_of(
    nth: Nth,
    is_one_of_several: bool,
    code: Option<Div>,
    given: Option<Option<&PartGiven>>,
    here: Option<Here>,
    writes: &Writes<'_>,
) -> Div {
    let Nth { part, at } = nth;
    let theme = writes.theme;
    let title = writes.title(&format!("asks:{at}"), &part.text);
    let more = part.more.as_ref().map(|it| {
        let id = format!("more:{at}");
        writes.text(&id, words::written, it, theme.text_2)
    });
    let quiet = |says: String| {
        div()
            .text_size(theme.small_size)
            .text_color(theme.muted)
            .child(says)
    };
    let name = part.title.as_ref().filter(|_| is_one_of_several);
    let words = given.flatten().and_then(|it| it.words.as_ref());
    let choices = part.choices.iter().zip(1..);
    let choices: Vec<_> = choices
        .map(|(choice, number)| choice_of(nth, choice, number, given, here, writes))
        .collect();
    // It stands under the choices, so it takes of the limits after them.
    let nothing_recommended = match &part.advice {
        Some(Advice::Nothing { why }) => {
            let id = format!("nothing:{at}");
            let why = writes.text(&id, words::recommends_nothing, why, theme.muted);
            Some(why.text_size(theme.small_size))
        }
        Some(Advice::Recommends { .. } | Advice::Unknown) | None => None,
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .children(name.map(|it| quiet(words::without_marks(it))))
        .child(title)
        .children(more.map(|it| it.text_size(px(14.)).mb(px(4.))))
        .children(code)
        .children((part.pick == Pick::Several).then(|| quiet(words::SEVERAL.to_owned())))
        .children(choices)
        .children(nothing_recommended.filter(|_| given.is_none()))
        .children(part.is_cut.then(|| quiet(words::CUT.to_owned())))
        .children(words.map(|it| {
            boxed(theme)
                .child(it.as_str().to_owned())
                .border_1()
                .border_color(theme.green)
                .text_color(theme.text)
        }))
}

fn choice_of(
    Nth { part, at }: Nth,
    choice: &Choice,
    number: usize,
    given: Option<Option<&PartGiven>>,
    here: Option<Here>,
    writes: &Writes<'_>,
) -> Stateful<Div> {
    let theme = writes.theme;
    let recommended = part.recommends().filter(|(answer, _)| *answer == number);
    let is_mine = given
        .flatten()
        .is_some_and(|it| it.answers.contains(&number));
    let is_taken = here.is_some_and(|it| it.began.taken().contains(&number));
    let id = |what: &str| format!("{what}:{at}:{number}");
    let run = Rc::clone(writes.run);
    let bright = theme.accent;
    // The frame says that `⏎` takes it.
    let is_marked = here.is_some_and(|it| it.by_enter == Some(number));
    let before = here.and_then(|it| it.before);
    let before = before.filter(|(given, _)| given.answers.contains(&number));
    let before = before.map(|(_, says)| div().text_color(theme.green).child(says));
    let label = match (is_mine, recommended.is_some()) {
        (true, _) => Some(("your answer", theme.green)),
        (false, true) => Some(("recommended", theme.accent_text)),
        (false, false) => None,
    };
    let why = recommended.and_then(|(_, why)| why);
    let answer = writes.strong(&id("answer"), &choice.answer, theme.text);
    let leads_to = choice.leads_to.as_ref();
    let leads_to = leads_to.map(|it| writes.text(&id("leads-to"), words::written, it, theme.muted));
    let why = why.map(|why| writes.text(&id("why"), words::because, why, theme.text_2));
    div()
        .id(SharedString::from(format!("choice:{number}")))
        .when(here.is_some(), |it| {
            it.cursor_pointer()
                .hover(move |style| style.border_color(bright))
                .on_click(once(move |window, cx| {
                    run(QuestionsCommand::Choose(number), window, cx);
                }))
        })
        .flex()
        .items_start()
        .gap(px(12.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(8.))
        .border_1()
        .map(|it| match (is_mine || is_taken, is_marked) {
            (true, _) => it.border_color(theme.green).bg(theme.green_soft),
            (false, true) => it.border_color(theme.accent).bg(theme.accent_soft),
            (false, false) => it.border_color(theme.line_2).bg(theme.panel_2),
        })
        .when(given.is_some() && !is_mine, |it| it.opacity(DIMMED))
        .child(kbd(&number.to_string(), theme).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .text_size(px(12.5))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(9.))
                        .child(answer.text_size(theme.text_size))
                        .children(before)
                        .children(label.map(|(says, colour)| div().text_color(colour).child(says))),
                )
                .children(leads_to)
                .children(why),
        )
        .children(is_taken.then(|| Icon::Tick.in_colour(theme.green)))
}

/// What is to say under it: where it is answered, or how it ended.
fn how_it_stands(row: &RowView, around: &Around, theme: &Theme, run: &Run) -> Option<Div> {
    let quiet = |says: String| div().text_color(theme.muted).child(says);
    if let Some(mine) = &row.mine
        && !row.is_open()
    {
        let id = &row.question.id;
        let says = words::how_mine_stands(&mine.is, around.clock.now, around.clock.zone);
        let undo = matches!(mine.is, AnswerIs::Held(_) | AnswerIs::Later { .. }).then(|| {
            button(
                "take-back",
                QuestionsCommand::TakeBack(id.clone()),
                theme,
                run,
            )
            .child("Undo")
        });
        let all_the_same = matches!(mine.is, AnswerIs::Held(Holds::NotHeard | Holds::NotKnown));
        let all_the_same = all_the_same.then(|| {
            let send = QuestionsCommand::SendAllTheSame(id.clone());
            button("all-the-same", send, theme, run).child("Send all the same")
        });
        return Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(quiet(says).mr(px(6.)))
                .children(undo)
                .children(all_the_same),
        );
    }
    match &row.is {
        RowIs::Open { sent: Some(_), .. } if !row.is_open() => Some(quiet(words::SENT.to_owned())),
        RowIs::Open {
            answered: AnsweredWhere::InItsTerminal,
            sent,
            ..
        } => Some(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(to_its_terminal(theme, run))
                .child(quiet(match sent {
                    Some(_) => words::NOT_TAKEN.to_owned(),
                    None => words::in_its_terminal(&row.question).to_owned(),
                })),
        ),
        RowIs::Open { .. } => None,
        RowIs::Left => Some(quiet(row.ended.unwrap_or(words::LEFT).to_owned())),
        RowIs::Decided(ended) => came_of_it(row, ended, around, theme, run),
    }
}

/// What is known of an answer that is over, what I answered before it, and the way to another one.
fn came_of_it(
    row: &RowView,
    ended: &Ended,
    around: &Around,
    theme: &Theme,
    run: &Run,
) -> Option<Div> {
    let quiet = |says: String| div().text_color(theme.muted).child(says);
    let line = div().flex().flex_wrap().items_center().gap(px(12.));
    let change = match row.another {
        Another::IsWritten => {
            let told = words::was_told(&row.question, ended);
            let leave = button("leave-it", QuestionsCommand::LeaveChange, theme, run);
            let leave = leave.child(words::LEAVE_IT).child(kbd("esc", theme));
            return Some(line.child(leave).child(quiet(told)));
        }
        Another::Offered => {
            let change = button("change", QuestionsCommand::Change, theme, run);
            Some(change.child(words::CHANGE).child(kbd("C", theme)))
        }
        Another::NotOffered => None,
    };
    let is_not_known = words::without_an_answer(ended).map(|it| quiet(it).italic());
    let before =
        words::before_that(&row.question, ended, around.clock.now, around.clock.zone).map(quiet);
    if change.is_none() && is_not_known.is_none() && before.is_none() {
        return None;
    }
    Some(
        line.children(change)
            .children(is_not_known)
            .children(before),
    )
}

fn to_its_terminal(theme: &Theme, run: &Run) -> Stateful<Div> {
    button("its-terminal", QuestionsCommand::GoToSession, theme, run)
        .child(Icon::Session.in_colour(theme.muted))
        .child("Open its terminal")
        .child(kbd("T", theme))
}

/// What is known around the question. What nobody said has no line.
fn facts(row: &RowView, around: &Around, theme: &Theme, run: &Run) -> Div {
    let known = &row.question.facts;
    let fact = |name: &'static str| {
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .text_size(px(12.5))
            .text_color(theme.text_2)
            .child(div().text_color(theme.faint).child(name))
    };
    let said = |name, says: &Option<QuestionText>| {
        let says = says.as_ref()?;
        Some(fact(name).child(words::without_marks(says)))
    };
    let undoing = known.undoing.map(|it| {
        let colour = match it {
            Undoing::CanBeUndone => theme.text_2,
            Undoing::Final | Undoing::Unknown => theme.orange,
        };
        fact("Can be undone").child(div().text_color(colour).child(words::undoing(it)))
    });
    let answered = match &row.is {
        RowIs::Decided(ended) => Some(
            fact(words::answered_as(row, ended)).child(around.clock.moment(ended.answered_at())),
        ),
        RowIs::Open { .. } | RowIs::Left => None,
    };
    let run = Rc::clone(run);
    let session = div()
        .id("its-session")
        .flex()
        .items_center()
        .gap(px(7.))
        .text_color(theme.accent_text)
        .cursor_pointer()
        .hover(|style| style.underline())
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::GoToSession, window, cx);
        }))
        .child(Icon::Session.in_colour(theme.accent_text))
        .child("Its session");
    div()
        .flex()
        .children(answered)
        .children(said("Waits for it", &known.holds_up))
        .children(said("If you say nothing", &known.without_an_answer))
        .children(undoing)
        .child(fact("More").child(session))
}
