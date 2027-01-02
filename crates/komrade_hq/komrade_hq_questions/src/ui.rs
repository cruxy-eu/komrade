//! The view of the questions, drawn with gpui: the table, or the narrow list with the question that I am at next to it.
//!
//! It draws what [`QuestionsView`] shows and decides nothing: a click runs a command of the questions, through the [`Run`]
//! that the app hands in.

mod briefing;
mod code;
mod delete;
mod leaves;
mod list;
mod question;
mod row;
mod table;
mod written;

pub use leaves::leaves;

use std::rc::Rc;

use gpui::{
    App, Div, Entity, FocusHandle, Focusable, ScrollHandle, SharedString, Stateful, Window, div,
    point, prelude::*, px,
};
use gpui_component::input::{InputEvent, TextareaState};
use komrade_hq_shell::{Clock, Timestamp, Zone};
use komrade_hq_theme::bits::{HEAD_HEIGHT, kbd, nothing, once};
use komrade_hq_theme::{Icon, Theme};
use komrade_questions_api::{QuestionText, Terminals};

use crate::code::Sideways;
use crate::lines;
use crate::state::{Field, Filter, Kept, Look, QuestionsCommand, QuestionsView, RowView};
use crate::wheel::{Distance, Turn};
use crate::words;

/// What a click of the view does: it runs a command of the questions.
pub type Run = Rc<dyn Fn(QuestionsCommand, &mut Window, &mut App)>;

/// What hears of each turn of the wheel in the Briefing.
pub type OnTurn = Rc<dyn Fn(Turn, &mut Window, &mut App)>;

/// What a click on the way back does.
pub type Leave = Rc<dyn Fn(&mut Window, &mut App)>;

/// How many lines the field grows to before it scrolls.
const MOST_LINES: usize = 6;

/// How much is left to see of what waits no more.
const DIMMED: f32 = 0.45;

/// The room that the lights of the window take at the left of the head.
const LIGHTS: f32 = 78.;

/// What the view is told that the questions do not hold.
pub struct Around {
    pub clock: Clock,
    /// How large the window is.
    pub width: f32,
    pub height: f32,
    /// What I go back to from here.
    pub back_to: SharedString,
    pub movement: Movement,
}

/// Whether the system asks for things to move less.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Movement {
    Shown,
    Reduced,
}

/// What the view holds between two frames: how far the list and the question are scrolled.
pub struct QuestionsPane {
    /// The one field for my own words, which is under the question that I am at.
    field: Entity<TextareaState>,
    /// What has the keys while they are in it.
    field_keys: FocusHandle,
    rows: ScrollHandle,
    question: Scrolled,
    /// The question that leaves the Briefing stays as far scrolled as it was.
    leaves: Scrolled,
}

/// How far a question is scrolled, and its code.
#[derive(Default)]
struct Scrolled {
    question: ScrollHandle,
    code: code::CodePane,
}

impl QuestionsPane {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let field = cx.new(|cx| {
            let field = TextareaState::new(window, cx).placeholder(words::OWN_WORDS);
            field.auto_grow(1, MOST_LINES).submit_on_enter(true)
        });
        Self {
            field_keys: field.focus_handle(cx),
            field,
            rows: ScrollHandle::new(),
            question: Scrolled::default(),
            leaves: Scrolled::default(),
        }
    }

    /// The field. What happens to it is told to whoever subscribes, and [`QuestionsPane::command_of`] says what that means.
    pub fn field(&self) -> &Entity<TextareaState> {
        &self.field
    }

    /// The command that something that happened to the field runs, while the questions show `view`.
    pub fn command_of(
        &self,
        event: &InputEvent,
        view: &QuestionsView,
        window: &Window,
        cx: &App,
    ) -> Option<QuestionsCommand> {
        let here = view.writing.as_ref()?.here()?;
        match (event, view.field) {
            (InputEvent::Change, _) => {
                let words = self.field.read(cx).value();
                let is_new = words.as_ref() != here.words.as_str();
                let words = QuestionText::new(words.to_string());
                is_new.then_some(QuestionsCommand::Write(words))
            }
            (InputEvent::Focus, Field::HasNot) => Some(QuestionsCommand::EnterField),
            // Behind another window I am where I was.
            (InputEvent::Blur, Field::HasTheKeys) => window
                .is_window_active()
                .then_some(QuestionsCommand::LeaveField),
            (InputEvent::Focus | InputEvent::Blur | InputEvent::PressEnter { .. }, _) => None,
        }
    }

    pub fn has_the_keys(&self, window: &Window) -> bool {
        self.field_keys.is_focused(window)
    }

    pub fn take_the_keys(&self, window: &mut Window, cx: &mut App) {
        self.field.update(cx, |field, cx| field.focus(window, cx));
    }

    /// Puts what I have for the question of `view` in the field.
    pub fn show(&self, view: &QuestionsView, window: &mut Window, cx: &mut App) {
        let here = view.writing.as_ref().and_then(|it| it.here());
        let words = here.map_or("", |it| it.words.as_str());
        if self.field.read(cx).value().as_ref() != words {
            let words = words.to_owned();
            self.field
                .update(cx, |field, cx| field.set_value(words, window, cx));
        }
    }

    /// What I have for the question that I am at in `view`, with the field.
    fn answering<'a>(&'a self, view: &'a QuestionsView) -> Option<question::Answering<'a>> {
        let writing = view.writing.as_ref()?;
        Some(question::Answering {
            writing,
            is: view.writing_is,
            field: &self.field,
            keys: view.field,
        })
    }

    /// Has the row that I am at in sight, and its question from the top.
    pub fn show_the_selected(&self, view: &QuestionsView, now: Timestamp, zone: Zone) {
        if let Some(at) = lines::place_of_the_selected(&lines::lines(view, now, zone), view) {
            self.rows.scroll_to_item(at);
        }
        let (here, leaves) = (&self.question, &self.leaves);
        leaves.question.set_offset(here.question.offset());
        leaves.code.as_far_as(&here.code);
        here.question.set_offset(point(px(0.), px(0.)));
        here.code.to_the_left();
    }

    /// Scrolls the question in the Briefing.
    pub fn scroll(&self, by: Distance) {
        let question = &self.question.question;
        let offset = question.offset();
        let most = question.max_offset().y;
        let y = (offset.y - px(by.as_pixels())).clamp(-most, px(0.));
        question.set_offset(point(offset.x, y));
    }

    /// Scrolls the code of the question that I am at.
    pub fn scroll_the_code(&self, toward: Sideways) {
        self.question.code.scroll(toward);
    }

    /// The question that I am at alone, in the whole window.
    pub fn briefing(
        &self,
        view: &QuestionsView,
        around: &Around,
        theme: &Theme,
        run: &Run,
        turned: OnTurn,
        leave: Leave,
    ) -> impl IntoElement + use<> {
        briefing::screen(self, view, around, theme, run, turned, leave)
    }

    /// The whole screen.
    pub fn screen(
        &self,
        view: &QuestionsView,
        around: &Around,
        theme: &Theme,
        run: &Run,
        leave: Leave,
    ) -> impl IntoElement + use<> {
        if view.look == Look::Table {
            return table::table(view, &self.rows, around, theme, run, leave);
        }
        let list_width = list::width_in(around.width);
        let selected = view.selected.as_ref();
        let selected = view
            .rows
            .iter()
            .find(|it| Some(&it.question.id) == selected);
        let shown = match selected {
            Some(row) => self.scrolled(row, view, around, around.width - list_width, theme, run),
            None => no_question(view, around, theme, run),
        };
        div()
            .size_full()
            .flex()
            .bg(theme.bg)
            .child(list::list(view, &self.rows, around, list_width, theme, run))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(head(view, around, theme, run, leave))
                    .child(shown),
            )
    }

    fn scrolled(
        &self,
        row: &RowView,
        view: &QuestionsView,
        around: &Around,
        width: f32,
        theme: &Theme,
        run: &Run,
    ) -> Div {
        let question = question::question(
            row,
            self.answering(view).as_ref(),
            (&view.code_is, &self.question.code),
            around,
            width,
            theme,
            run,
        );
        div().flex_1().min_h_0().child(
            div()
                // As in the Briefing: what is scrolled in it is scrolled for this question alone.
                .id(row::name_of(&row.question.id))
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.question.question)
                .child(question.pt(px(60.)).pb(px(40.))),
        )
    }
}

/// The head over the question, with the way back.
fn head(view: &QuestionsView, around: &Around, theme: &Theme, run: &Run, leave: Leave) -> Div {
    let back = match view.selected {
        Some(_) => {
            let run = Rc::clone(run);
            let to_the_table = Rc::new(move |window: &mut Window, cx: &mut App| {
                run(QuestionsCommand::ShowTable, window, cx);
            });
            way_back(words::ALL_OF_THEM.into(), theme, to_the_table)
        }
        None => way_back(around.back_to.clone(), theme, leave),
    };
    div()
        .h(px(HEAD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(16.))
        .text_color(theme.muted)
        .child(back)
        .child(leaves::between(
            view.leaves.as_ref(),
            around.clock.now,
            around.clock.zone,
            theme,
            run,
        ))
        .children(to_the_briefing(view, theme, run))
}

/// The word that leads to the Briefing, where there is something for it.
fn to_the_briefing(view: &QuestionsView, theme: &Theme, run: &Run) -> Option<Stateful<Div>> {
    if view.filter != Filter::Open || view.selected.is_none() {
        return None;
    }
    let bright = theme.text;
    let run = Rc::clone(run);
    let to_the_briefing = div()
        .id("to-the-briefing")
        .occlude()
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::ToggleBriefing, window, cx);
        }))
        .child("Briefing");
    Some(to_the_briefing)
}

fn way_back(to: SharedString, theme: &Theme, leave: Leave) -> Stateful<Div> {
    let bright = theme.text;
    div()
        .id("back")
        .occlude()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click(once(move |window, cx| leave(window, cx)))
        .child("‹")
        .child(to)
}

/// What stands in the place of a question when I am at none.
fn no_question(view: &QuestionsView, around: &Around, theme: &Theme, run: &Run) -> Div {
    match view.filter {
        Filter::Decided => {
            let (says, under) = match (&view.not_read, view.kept) {
                (Some(reason), _) => (words::NOT_READ, reason.as_str()),
                (None, Kept::NotSaidYet) => (words::NOT_READ_YET, ""),
                (None, Kept::Kept) => (words::NOTHING_DECIDED, ""),
                (None, Kept::NotYet) => (words::NOT_KEPT, words::NOT_KEPT_WHY),
            };
            nothing(says, under, theme)
        }
        Filter::Open => match view.instead_of_the_silence() {
            Some(why) => {
                let clock = &around.clock;
                let (says, under) = words::not_known(why, clock.now, clock.zone);
                nothing(says, &under, theme)
            }
            None => {
                let under = match (view.terminals, view.rows.is_empty()) {
                    (Terminals::NotKnown, _) => words::NOTHING_IS_KNOWN_TO_WAIT,
                    (Terminals::Known, true) => words::NOTHING_WAITS,
                    (Terminals::Known, false) => words::NOTHING_MORE_WAITS,
                };
                silence(view, under, theme, run)
            }
        },
    }
}

/// That nothing is open any more, with the way back, or how many came since.
fn silence(view: &QuestionsView, waits: &str, theme: &Theme, run: &Run) -> Div {
    let came = view.came;
    let (title, under, button) = match came {
        _ if view.is_at_later => (
            words::for_later(view.later),
            words::LATER_WAITS,
            words::BRING_BACK,
        ),
        0 => (words::SILENCE.to_owned(), waits, words::GO_BACK),
        _ => (words::came(came), "", words::show(came)),
    };
    let run = Rc::clone(run);
    let hover = theme.hover;
    let button = div()
        .id("on-from-the-silence")
        .flex_none()
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(12.))
        .py(px(5.))
        .rounded(px(7.))
        .bg(theme.raised)
        .text_color(theme.text_2)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::GoOn, window, cx);
        }))
        .child(button)
        .child(kbd("↵", theme));
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(14.))
        .pb(px(HEAD_HEIGHT))
        .child(Icon::WalkieTalkie.in_colour(theme.faint).size(px(26.)))
        .child(nothing(&title, under, theme).flex_none())
        .child(button)
}
