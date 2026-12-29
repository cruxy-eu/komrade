//! The list in the whole window: a table in groups, with a column for each thing that tells one question from another.

use std::rc::Rc;

use gpui::{AnyElement, Div, FontWeight, Hsla, ScrollHandle, Stateful, div, prelude::*, px};
use komrade_hq_theme::bits::{HEAD_HEIGHT, once};
use komrade_hq_theme::{Icon, Theme};

use super::list::{self, Child};
use super::question::{dot, ring};
use super::{Around, DIMMED, LIGHTS, Leave, Run, row};
use crate::answers::{AnswerIs, MyAnswer};
use crate::question::{Asked, Kind, Standing};
use crate::state::{Filter, QuestionsCommand, QuestionsView, RowIs, RowView, Section};
use crate::words::{self, Outcome};

const ROW_HEIGHT: f32 = 38.;
const GROUP_HEIGHT: f32 = 34.;
const NAMES_HEIGHT: f32 = 28.;

/// The room at both sides, between two columns, and of the icon before a question.
const MARGIN: f32 = 20.;
const GAP: f32 = 12.;
const ICON_WIDTH: f32 = 18.;

/// Below which width a window has narrower columns, so that a question can still be read.
const SMALL_WINDOW: f32 = 1100.;

/// How wide each column is. The question has the rest.
struct Columns {
    waits: f32,
    answer: f32,
    who: f32,
    when: f32,
}

impl Columns {
    fn of(filter: Filter, window: f32) -> Self {
        let is_small = window < SMALL_WINDOW;
        let (waits, answer) = match (filter, is_small) {
            (Filter::Open, false) => (150., 246.),
            (Filter::Decided, false) => (130., 313.),
            (Filter::Open | Filter::Decided, true) => (100., 180.),
        };
        let who = if is_small { 105. } else { 135. };
        Self {
            waits,
            answer,
            who,
            when: 78.,
        }
    }
}

pub(super) fn table(
    view: &QuestionsView,
    scrolled: &ScrollHandle,
    around: &Around,
    theme: &Theme,
    run: &Run,
    leave: Leave,
) -> Div {
    let columns = Columns::of(view.filter, around.width);
    let children = list::children(view, around.now, around.zone).into_iter();
    let children = children.map(|child| match child {
        Child::Group(section, waits) => {
            let says = words::section(section).to_owned();
            group(says, Some(waits), Some(icon_of(section, theme)), theme).into_any_element()
        }
        Child::Day(day, many) => group(day, many, None, theme).into_any_element(),
        Child::Row(it) => {
            let is_at = view.selected.as_ref() == Some(&it.question.id);
            line(it, is_at, view, &columns, around, theme, run).into_any_element()
        }
        Child::Older => under(list::older(theme, run)).into_any_element(),
        Child::Later(count) => {
            under(list::later(count, view.is_at_later, theme, run)).into_any_element()
        }
    });
    let children: Vec<AnyElement> = children.collect();
    let screen = div()
        .size_full()
        .flex()
        .flex_col()
        .bg(theme.bg)
        .child(head(view, around, theme, run, leave))
        .children(
            list::faults(view)
                .into_iter()
                .map(|says| list::fault(says, theme).pb(px(8.))),
        );
    if view.rows.is_empty() && view.for_later == 0 {
        return screen.child(super::no_question(view, theme, run));
    }
    screen.child(names(view.filter, &columns, theme)).child(
        div()
            .id("questions")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(scrolled)
            .pb(px(20.))
            .children(children),
    )
}

fn head(view: &QuestionsView, around: &Around, theme: &Theme, run: &Run, leave: Leave) -> Div {
    let back = super::way_back(around.back_to.clone(), theme, leave);
    div()
        .h(px(HEAD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(16.))
        .pl(px(LIGHTS))
        .pr(px(MARGIN))
        .text_color(theme.muted)
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child("Hotline"),
        )
        .child(list::filters(view, theme, run))
        .child(div().flex_1())
        .child(back)
        .children(super::to_the_briefing(view, theme, run))
}

/// The line that says what each column has.
fn names(filter: Filter, columns: &Columns, theme: &Theme) -> Div {
    let (waits, answer, when) = match filter {
        Filter::Open => ("Waits", "Recommended", "Still for"),
        Filter::Decided => ("Waited", "Answer", "At"),
    };
    cells(
        div().h(px(NAMES_HEIGHT)).border_t_1(),
        [
            div(),
            div().child("Question"),
            div().child(waits),
            div().child(answer),
            div().child("From"),
            div().child(when),
        ],
        columns,
    )
    .border_color(theme.line)
    .text_size(theme.small_size)
    .text_color(theme.faint)
}

/// Puts what a line has in its columns: the icon, the question, what waits, the answer, who asks and since when.
fn cells<E: Styled + ParentElement>(line: E, cells: [Div; 6], columns: &Columns) -> E {
    let [icon, question, waits, answer, who, when] = cells;
    let fixed = |cell: Div, width: f32| cell.w(px(width)).flex_none().min_w_0().overflow_hidden();
    line.flex_none()
        .flex()
        .items_center()
        .gap(px(GAP))
        .px(px(MARGIN))
        .border_b_1()
        .child(fixed(icon, ICON_WIDTH))
        .child(question.flex_1().min_w_0())
        .child(fixed(waits, columns.waits))
        .child(fixed(answer, columns.answer))
        .child(fixed(who, columns.who))
        .child(fixed(when, columns.when).flex().justify_end())
}

fn group(says: String, many: Option<usize>, icon: Option<gpui::Svg>, theme: &Theme) -> Div {
    let icon = icon.map(|it| div().w(px(ICON_WIDTH)).flex_none().child(it));
    let many = many.map(|it| div().text_color(theme.muted).child(it.to_string()));
    div()
        .h(px(GROUP_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(GAP))
        .px(px(MARGIN))
        .border_b_1()
        .border_color(theme.line)
        .bg(theme.panel)
        .children(icon)
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child(says),
        )
        .children(many)
}

fn icon_of(section: Section, theme: &Theme) -> gpui::Svg {
    match section {
        Section::HoldsSomethingUp => Icon::HoldsUp.in_colour(theme.orange),
        Section::StandsStill => Icon::StandsStill.in_colour(theme.blue),
        Section::CanWait => Icon::CanWait.in_colour(theme.muted),
        Section::CameSince => Icon::Plus.in_colour(theme.muted),
    }
}

/// A last line, which begins where the questions do.
fn under(line: Stateful<Div>) -> Div {
    let before = MARGIN + ICON_WIDTH + GAP - 10.;
    div().flex_none().pl(px(before)).pt(px(4.)).child(line)
}

fn line(
    row: &RowView,
    is_at: bool,
    view: &QuestionsView,
    columns: &Columns,
    around: &Around,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let id = row.question.id.clone();
    let goes = Rc::clone(run);
    let hover = theme.hover;
    let line = div()
        .id(row::name_of(&id))
        .h(px(ROW_HEIGHT))
        .border_color(theme.line)
        .cursor_pointer()
        .on_click(once(move |window, cx| {
            goes(QuestionsCommand::GoTo(id.clone()), window, cx);
        }))
        .map(|it| match is_at {
            true => it.bg(theme.select),
            false => it.hover(move |style| style.bg(hover)),
        });
    let is_over = matches!(row.is, RowIs::Open { .. } | RowIs::Left) && !row.is_open();
    let faint = |cell: Div| cell.when(is_over, |it| it.opacity(DIMMED));
    let (answer, when) = answer_and_when(row, around, theme, run);
    let cells_of_it = [
        div().child(kind(row, theme)),
        faint(asks(row, theme)),
        faint(waits(row, theme)),
        answer,
        faint(who(row, view, theme)),
        div()
            .text_size(px(12.5))
            .text_color(theme.muted)
            .children(when),
    ];
    cells(line, cells_of_it, columns)
}

/// What tells a plan or something to do from a question.
fn kind(row: &RowView, theme: &Theme) -> gpui::Svg {
    if matches!(row.is, RowIs::Open { .. } | RowIs::Left) && row.mine.is_some() && !row.is_open() {
        return Icon::Tick.in_colour(theme.green);
    }
    match row.question.kind() {
        Kind::Question | Kind::Final => Icon::Question.in_colour(theme.muted),
        Kind::Plan => Icon::File.in_colour(theme.muted),
        Kind::Permission | Kind::SomethingElse => Icon::Session.in_colour(theme.muted),
        Kind::Alarm => Icon::Alert.in_colour(theme.orange),
    }
}

fn asks(row: &RowView, theme: &Theme) -> Div {
    let more = words::more_parts(&row.question);
    let is_final = row.question.kind() == Kind::Final;
    div()
        .flex()
        .items_center()
        .gap(px(9.))
        .text_color(theme.text)
        .child(div().min_w_0().truncate().child(words::asks(&row.question)))
        .children(more.map(|it| div().flex_none().text_color(theme.faint).child(it)))
        .children(is_final.then(|| Icon::Lock.in_colour(theme.muted)))
}

/// What else waits for the answer, or did.
fn waits(row: &RowView, theme: &Theme) -> Div {
    let colour = match &row.is {
        RowIs::Open { .. } => theme.orange,
        RowIs::Left | RowIs::Decided(_) => theme.faint,
    };
    let holds_up = row.question.facts.holds_up.as_ref();
    div().flex().children(holds_up.map(|it| {
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(2.))
            .rounded_full()
            .border_1()
            .border_color(theme.line_2)
            .text_size(px(12.))
            .text_color(theme.text_2)
            .child(dot(colour))
            .child(div().min_w_0().truncate().child(it.as_str().to_owned()))
    }))
}

fn who(row: &RowView, view: &QuestionsView, theme: &Theme) -> Div {
    let still = match row.question.kind() {
        Kind::Alarm => theme.orange,
        Kind::Question | Kind::Final | Kind::Plan | Kind::Permission | Kind::SomethingElse => {
            theme.blue
        }
    };
    let mark = match &row.is {
        RowIs::Open { standing, .. } => match standing {
            Standing::StandsStill { .. } => Some(ring(still).child(dot(still))),
            Standing::WorksOn => Some(ring(theme.faint)),
            Standing::NotKnown => None,
        },
        RowIs::Left | RowIs::Decided(_) => None,
    };
    div()
        .flex()
        .items_center()
        .gap(px(7.))
        .text_color(theme.text_2)
        .children(mark)
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(words::who(row, &view.names)),
        )
}

/// What is recommended or what I answered, and since when it is so.
fn answer_and_when(
    row: &RowView,
    around: &Around,
    theme: &Theme,
    run: &Run,
) -> (Div, Option<String>) {
    let mine = row.mine.as_ref();
    let said = mine.and_then(|it| words::mine(&row.question, it, around.now, around.zone));
    if let (Some(mine), Some((says, is))) = (mine, said) {
        let undo = row::undo(row, mine, theme, run);
        let answer = answer(None, says, colour_of(mine, theme)).gap(px(10.));
        return (answer.children(undo), Some(is));
    }
    match &row.is {
        RowIs::Open { standing, .. } => (
            before_an_answer(row, theme),
            words::standing(*standing, around.now).map(|(does, so_long)| {
                match so_long.is_empty() {
                    true => does.to_owned(),
                    false => so_long,
                }
            }),
        ),
        RowIs::Left => (div(), None),
        RowIs::Decided(ended) => {
            let answer = match words::outcome(&row.question, ended) {
                Outcome::Answered(says) => answer(Some(Icon::Tick), says, theme.green),
                Outcome::NotKnown(says) => answer(None, says, theme.muted).italic(),
                Outcome::NotAnswered(says) => {
                    let arrow = div().flex_none().child("→");
                    let says = div().min_w_0().truncate().italic().child(says);
                    let line = div().flex().gap(px(7.)).text_color(theme.muted);
                    line.child(arrow).child(says)
                }
            };
            (answer, Some(words::time(ended.at, around.zone)))
        }
    }
}

fn colour_of(mine: &MyAnswer, theme: &Theme) -> Hsla {
    match mine.is {
        AnswerIs::Held(_) | AnswerIs::MayBeSent { .. } | AnswerIs::OnItsWay | AnswerIs::Sent => {
            theme.green
        }
        AnswerIs::Later { .. } | AnswerIs::Dropped => theme.muted,
    }
}

fn answer(icon: Option<Icon>, says: String, colour: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(7.))
        .text_color(colour)
        .children(icon.map(|it| it.in_colour(colour)))
        .child(div().min_w_0().truncate().child(says))
}

/// What is recommended, or the command that its agent wants to run.
fn before_an_answer(row: &RowView, theme: &Theme) -> Div {
    let quiet = div().truncate().text_color(theme.muted);
    match &row.question.asked {
        Asked::Permission { wants: Some(wants) } => quiet
            .font_family(theme.mono.clone())
            .text_size(theme.code_size)
            .child(words::on_one_line(wants.as_str())),
        Asked::Choice { .. }
        | Asked::Plan { .. }
        | Asked::Permission { wants: None }
        | Asked::Alarm { .. }
        | Asked::SomethingElse => quiet.children(words::recommended(&row.question)),
    }
}
