//! The view of the journal, drawn with gpui: a line for each entry, and the one that is open next to them.
//!
//! It draws what [`JournalView`] shows and decides nothing: a click runs a command of the journal, through the [`Run`]
//! that the app hands in, and so does how far the list is scrolled.

mod asked;
mod columns;
mod conversation;
mod head;
mod meter;
mod ways;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Div, Entity, Focusable, FontWeight, Hsla, ScrollHandle, ScrollStrategy,
    SharedString, Stateful, UniformListScrollHandle, Window, div, prelude::*, px, relative,
    uniform_list,
};
use gpui_component::input::{InputEvent, InputState};
use komrade_hq_shell::{Clock, Connection, Focus, Timestamp};
use komrade_hq_theme::bits::{icon_button, nothing, once};
use komrade_hq_theme::{Icon, Theme};
use komrade_journal_api::Entry;

use crate::lines::{Line, lines};
use crate::state::{JournalCommand, JournalView, OpenView, ReadingAt};
use crate::words::{self, Sign, Text, Who};

use head::head;

/// What a click of the view does: it runs a command of the journal.
pub type Run = Rc<dyn Fn(JournalCommand, &mut Window, &mut App)>;

/// Every line has one height, a day too, so that only those on the screen are drawn.
const LINE: f32 = 34.;
const MARGIN: f32 = 20.;
const GAP: f32 = 12.;
const TIME_WIDTH: f32 = 64.;
const WHO_WIDTH: f32 = 120.;
const WHO_WIDTH_BESIDE_AN_ENTRY: f32 = 84.;
const ICON_WIDTH: f32 = 18.;
const PULL_REQUEST_WIDTH: f32 = 60.;

/// The least that Where has without an open entry. Its share alone is too narrow for a name in a small window.
const WHERE_IN_A_SMALL_WINDOW: f32 = 160.;

/// The least that What and Where have next to an open entry. With less, Where goes.
const LEAST_WHAT: f32 = 140.;
const LEAST_WHERE: f32 = 84.;

/// The width of the entry that is open. In a small window it has half of the room at most.
const OPEN_WIDTH: f32 = 380.;
const LABEL_WIDTH: f32 = 96.;

/// What the view is told that the journal does not hold.
#[derive(Debug, Clone, Copy)]
pub struct Around {
    /// How the stream of the journal stands, and when it was last known to be live.
    pub connection: Connection,
    pub as_of: Option<Timestamp>,
    pub clock: Clock,
}

/// What the list was last scrolled for: the entry that is selected, and how often it went to the newest.
type ScrolledFor = (Option<u64>, u64);

/// What the view of the journal holds between two frames: the field of its words, and how far its lists are scrolled.
pub struct JournalPane {
    words: Entity<InputState>,
    menu_lines: ScrollHandle,
    /// The line of the menu that was last brought in sight.
    menu_at: Cell<Option<usize>>,
    rows: UniformListScrollHandle,
    scrolled_for: Cell<ScrolledFor>,
    /// The selected entry is brought in sight as the list is drawn next, which knows its line.
    brings: Rc<Cell<Option<Brings>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Brings {
    TheNewest,
    TheSelected,
}

/// How much room the columns have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Room {
    Whole,
    /// An entry is open next to them.
    BesideAnEntry,
}

impl JournalPane {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            words: cx.new(|cx| InputState::new(window, cx).placeholder("Filter")),
            menu_lines: ScrollHandle::new(),
            menu_at: Cell::default(),
            rows: UniformListScrollHandle::default(),
            scrolled_for: Cell::default(),
            brings: Rc::default(),
        }
    }

    /// The field of the words. What happens to it is told to whoever subscribes, and [`JournalPane::command_of`] says what
    /// that means.
    pub fn field(&self) -> &Entity<InputState> {
        &self.words
    }

    /// The command that something that happened to the field runs, while the journal shows `view` and the keys are at
    /// `focus`.
    pub fn command_of(
        &self,
        event: &InputEvent,
        view: &JournalView,
        focus: Focus,
        window: &Window,
        cx: &App,
    ) -> Option<JournalCommand> {
        match (event, focus) {
            (InputEvent::Change, _) => {
                let words = self.words.read(cx).value().to_string();
                (view.filter.words != words).then_some(JournalCommand::FilterByWords(words))
            }
            (InputEvent::Focus, Focus::Commands | Focus::Tab) => Some(JournalCommand::GoToWords),
            // Behind another window I am where I was.
            (InputEvent::Blur, Focus::TextInPlace) => window
                .is_window_active()
                .then_some(JournalCommand::LeaveWords),
            (InputEvent::Focus | InputEvent::Blur | InputEvent::PressEnter { .. }, _) => None,
        }
    }

    pub fn has_the_keys(&self, window: &Window, cx: &App) -> bool {
        self.words.focus_handle(cx).is_focused(window)
    }

    pub fn take_the_keys(&self, window: &mut Window, cx: &mut App) {
        self.words.update(cx, |words, cx| words.focus(window, cx));
    }

    /// Puts the words of `view` in their field, and remembers what has to come in sight, when it has another entry or line
    /// selected or went to the newest.
    pub fn show(&self, view: &JournalView, window: &mut Window, cx: &mut App) {
        let words = &view.filter.words;
        if self.words.read(cx).value().as_ref() != words {
            self.words
                .update(cx, |field, cx| field.set_value(words.clone(), window, cx));
        }
        let menu_at = view.menu.as_ref().map(|it| it.at);
        if self.menu_at.replace(menu_at) != menu_at
            && let Some(at) = menu_at
        {
            self.menu_lines.scroll_to_item(at);
        }
        let entries = view.entries.as_ref();
        let selected = view.place().and_then(|at| entries?.get(at));
        let selected = selected.map(|it| it.number.get());
        let (selected_before, went_before) = self
            .scrolled_for
            .replace((selected, view.went_to_the_newest));
        if went_before != view.went_to_the_newest {
            self.brings.set(Some(Brings::TheNewest));
        } else if selected.is_some() && selected != selected_before {
            self.brings.set(Some(Brings::TheSelected));
        }
    }

    /// The place, with `before` at the left of its head, and `says` at the right of it: what the app says wherever I am.
    pub fn place(
        &self,
        before: Option<AnyElement>,
        says: Option<Div>,
        view: &JournalView,
        around: Around,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        let as_of = around.as_of.map(|at| around.clock.moment(at));
        let notice = words::notice(around.connection, as_of.as_deref());
        // Without an entry the middle of the place says it.
        let notice = notice.filter(|_| view.entries.is_some());
        let faults = notice.into_iter().chain(words::not_kept(&view.keeping));
        let faults = faults.map(|says| {
            div()
                .flex_none()
                .px(px(MARGIN))
                .pb(px(6.))
                .text_size(theme.small_size)
                .text_color(theme.orange)
                .child(says)
        });
        let room = match view.open() {
            Some(_) => Room::BesideAnEntry,
            None => Room::Whole,
        };
        let list = match view.entries.as_ref().filter(|it| !it.is_empty()) {
            Some(entries) => div()
                .size_full()
                .flex()
                .flex_col()
                .child(names(self, view, room, theme, run))
                .child(self.entries(entries, view, room, around.clock, theme, run)),
            None => {
                let (line, under) = words::no_entry(around.connection, view.older, &view.filter);
                let says = nothing(line, under, theme);
                let says = says.children(view.filter.is_narrowed().then(|| widen(theme, run)));
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .children(
                        view.entries
                            .is_some()
                            .then(|| names(self, view, room, theme, run)),
                    )
                    .child(says)
            }
        };
        let lately = view.lately(around.clock.now);
        let lately = lately.map(|it| asked::lately(it, around.clock, theme, run));
        let came = (view.came > 0).then(|| came(view.came, theme, run));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(head(self, before, says, view, around.clock, theme, run))
            .children(faults)
            .children(lately)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .border_t_1()
                    .border_color(theme.line)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(list)
                            .children(came),
                    )
                    .children(view.open().map(|it| open(it, around.clock, theme, run))),
            )
    }

    fn entries(
        &self,
        entries: &Arc<Vec<Entry>>,
        view: &JournalView,
        room: Room,
        clock: Clock,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        let lines = lines(entries, clock.now, clock.zone);
        let older = words::older(view.older, &view.filter);
        let count = lines.len() + usize::from(older.is_some());
        match self.brings.take() {
            Some(Brings::TheNewest) => self.rows.scroll_to_item(0, ScrollStrategy::Top),
            Some(Brings::TheSelected) => {
                let selected = view.place().map(Line::Entry);
                let place = lines.iter().position(|it| Some(it) == selected.as_ref());
                if let Some(place) = place {
                    // The day over the first entry comes in sight with it.
                    let place = if place == 1 { 0 } else { place };
                    self.rows.scroll_to_item(place, ScrollStrategy::Nearest);
                }
            }
            None => {}
        }
        let (entries, theme, run) = (Arc::clone(entries), theme.clone(), Rc::clone(run));
        let (selected, reading_at) = (view.place(), view.reading_at);
        let row = match view.filter.forge() {
            Some(_) => asked::row,
            None => row,
        };
        uniform_list("entries", count, move |range, window, cx| {
            let is_at = match range.start {
                0 => ReadingAt::TheNewest,
                _ => ReadingAt::FurtherDown,
            };
            // The list is also asked for its first line alone, to measure it.
            let is_drawn = range.len() > 1;
            if is_drawn && is_at != reading_at {
                let run = Rc::clone(&run);
                window.defer(cx, move |window, cx| {
                    run(JournalCommand::Scrolled(is_at), window, cx);
                });
            }
            range
                .map(|at| match lines.get(at) {
                    Some(Line::Day { day, date }) => {
                        self::day(day, date.as_deref(), &theme).into_any_element()
                    }
                    Some(Line::Entry(at)) => {
                        let is_selected = selected == Some(*at);
                        row(&entries[*at], is_selected, room, clock, &theme, &run)
                            .into_any_element()
                    }
                    None => last(older.unwrap_or_default(), &theme).into_any_element(),
                })
                .collect::<Vec<AnyElement>>()
        })
        .track_scroll(&self.rows)
        .flex_1()
        .min_h_0()
    }
}

/// What a line has in its columns.
struct Cells {
    time: Div,
    who: Div,
    icon: Div,
    what: Div,
    pull_request: Div,
    /// Without one, what happened has the room of it, and that of the pull request.
    place: Option<Div>,
}

/// What becomes of Where when it has no room next to an open entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Without {
    /// It is not seen.
    Where,
    /// It is under the others, and the line is as high as both.
    Nothing,
}

fn cells<E: Styled + ParentElement>(line: E, cells: Cells, room: Room, without: Without) -> E {
    let Cells {
        time,
        who,
        icon,
        what,
        pull_request,
        place,
    } = cells;
    let fixed = |cell: Div, width: f32| cell.w(px(width)).flex_none().min_w_0().overflow_hidden();
    let what = what.min_w_0().overflow_hidden();
    let place = place.map(|it| it.min_w_0().truncate());
    let who_width = match room {
        Room::Whole => WHO_WIDTH,
        Room::BesideAnEntry => WHO_WIDTH_BESIDE_AN_ENTRY,
    };
    let rest = div().flex_1().min_w_0().flex().gap_x(px(GAP));
    let (line, rest) = match without {
        Without::Where => (line.h(px(LINE)), rest.h_full()),
        Without::Nothing => (line.min_h(px(LINE)), rest),
    };
    let rest = match room {
        Room::Whole => {
            let where_it_was = place.map(|place| {
                let pull_request = fixed(pull_request, PULL_REQUEST_WIDTH);
                [
                    pull_request,
                    place
                        .flex_none()
                        .w(relative(0.3))
                        .min_w(px(WHERE_IN_A_SMALL_WINDOW)),
                ]
            });
            rest.items_center()
                .child(what.flex_1())
                .children(where_it_was.into_iter().flatten())
        }
        // How wide the list is, is known only as it is laid out. Where wraps when it has no room, and the line under this
        // one is not seen.
        Room::BesideAnEntry => {
            let in_line = |cell: Div, least: f32| {
                let line = match without {
                    Without::Where => div().h_full(),
                    Without::Nothing => div().h(px(LINE)),
                };
                let line = line.min_w_0().flex().items_center();
                line.flex_basis(px(least)).child(cell.flex_1())
            };
            rest.flex_wrap()
                .content_start()
                .overflow_hidden()
                .child(in_line(what, LEAST_WHAT).flex_grow(3.))
                .children(place.map(|it| in_line(it, LEAST_WHERE).flex_grow(1.)))
        }
    };
    line.w_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(GAP))
        .px(px(MARGIN))
        .border_b_1()
        .whitespace_nowrap()
        .child(fixed(time, TIME_WIDTH))
        .child(fixed(who, who_width).truncate())
        .child(fixed(icon, ICON_WIDTH))
        .child(rest)
}

/// The line that says what each column has.
fn names(pane: &JournalPane, view: &JournalView, room: Room, theme: &Theme, run: &Run) -> Div {
    match view.filter.forge() {
        Some(_) => asked::names(room)
            .border_color(theme.line)
            .text_size(theme.small_size)
            .text_color(theme.faint),
        None => columns::names(pane, view, room, theme, run),
    }
}

fn day(day: &str, date: Option<&str>, theme: &Theme) -> Div {
    div()
        .h(px(LINE))
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(MARGIN))
        .border_b_1()
        .border_color(theme.line)
        .bg(theme.panel)
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child(day.to_owned()),
        )
        .children(date.map(|it| div().text_color(theme.muted).child(it.to_owned())))
}

fn last(says: &'static str, theme: &Theme) -> Div {
    div()
        .h(px(LINE))
        .w_full()
        .flex()
        .items_center()
        .px(px(MARGIN))
        .text_size(theme.small_size)
        .text_color(theme.faint)
        .child(says)
}

fn row(
    entry: &Entry,
    is_selected: bool,
    room: Room,
    clock: Clock,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let says = words::says(entry, clock);
    let who = words::who(entry.actor.as_ref());
    let who_colour = match who {
        Who::Me => theme.accent_text,
        Who::Named(_) => theme.text_2,
        Who::NotSaid => theme.faint,
    };
    let place = words::place(entry).map(|place| {
        let within = match room {
            Room::Whole => Some(
                div()
                    .flex_none()
                    .text_color(theme.muted)
                    .child(place.within),
            ),
            Room::BesideAnEntry => None,
        };
        let name = div().min_w_0().truncate().child(place.name);
        div().flex().children(within).child(name)
    });
    let cells_of_it = Cells {
        time: div()
            .text_color(theme.muted)
            .child(words::time(entry.at, clock.zone)),
        who: div()
            .text_color(who_colour)
            .child(words::who_in_a_row(&who).to_owned()),
        icon: div().child(icon(says.sign, theme)),
        what: div()
            .flex()
            .gap(px(8.))
            .child(
                div()
                    .debug_selector(|| format!("what:{}", entry.number))
                    .flex_none()
                    .max_w_full()
                    .truncate()
                    .text_color(theme.text)
                    .child(says.what),
            )
            .children(says.branch.map(|branch| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.muted)
                    .child(branch)
            })),
        pull_request: div()
            .flex()
            .children(says.pull_request.map(|it| pill(it, theme))),
        place: place.map(|place| {
            div()
                .debug_selector(|| format!("where:{}", entry.number))
                .text_color(theme.text_2)
                .child(place)
        }),
    };
    let line = pressed(entry, is_selected, theme, run);
    cells(line, cells_of_it, room, Without::Where)
}

/// The line of an entry, without what is in it. A click opens the entry or closes it.
fn pressed(entry: &Entry, is_selected: bool, theme: &Theme, run: &Run) -> Stateful<Div> {
    let number = entry.number;
    let (run, hover) = (Rc::clone(run), theme.hover);
    div()
        .id(SharedString::from(format!("entry:{number}")))
        .debug_selector(|| format!("entry:{number}"))
        .border_color(theme.line)
        .cursor_pointer()
        .on_click(once(move |window, cx| {
            run(JournalCommand::Press(number), window, cx);
        }))
        .map(|it| match is_selected {
            true => it.bg(theme.select),
            false => it.hover(move |style| style.bg(hover)),
        })
}

fn pill(says: String, theme: &Theme) -> Div {
    div()
        .flex_none()
        .px(px(7.))
        .rounded_full()
        .border_1()
        .border_color(theme.line_2)
        .text_size(px(12.))
        .text_color(theme.text_2)
        .child(says)
}

fn icon(sign: Sign, theme: &Theme) -> gpui::Svg {
    let (icon, colour) = sign_as_drawn(sign, theme);
    icon.in_colour(colour)
}

fn sign_as_drawn(sign: Sign, theme: &Theme) -> (Icon, Hsla) {
    match sign {
        Sign::Done => (Icon::Tick, theme.green),
        Sign::Failed => (Icon::Cross, theme.red),
        Sign::Waits => (Icon::StandsStill, theme.blue),
        Sign::Blocked => (Icon::StandsStill, theme.orange),
        Sign::Session => (Icon::Session, theme.muted),
        Sign::Message => (Icon::Comment, theme.muted),
        Sign::Workspace => (Icon::Stack, theme.muted),
        Sign::Branch => (Icon::Branch, theme.muted),
        Sign::PullRequest => (Icon::PullRequest, theme.muted),
        Sign::Merged => (Icon::Merged, theme.muted),
        Sign::Review => (Icon::Check, theme.muted),
        Sign::Forge => (Icon::LeadsOut, theme.muted),
        Sign::Daemon => (Icon::Daemon, theme.muted),
        Sign::Unknown => (Icon::Question, theme.muted),
    }
}

/// What lists everything again that the filter leaves out.
fn widen(theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    div()
        .id("widen-the-journal")
        .debug_selector(|| "widen-the-journal".to_owned())
        .mt(px(8.))
        .cursor_pointer()
        .text_color(theme.accent_text)
        .on_click(once(move |window, cx| {
            run(JournalCommand::Widen, window, cx);
        }))
        .child("End the filter")
}

/// What came while I read, over the top of the list.
fn came(count: usize, theme: &Theme, run: &Run) -> Div {
    let run = Rc::clone(run);
    let button = div()
        .id("came")
        .debug_selector(|| "came".to_owned())
        .occlude()
        .px(px(12.))
        .py(px(4.))
        .rounded_full()
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.overlay)
        .shadow_lg()
        .cursor_pointer()
        .text_size(theme.small_size)
        .text_color(theme.accent_text)
        .on_click(once(move |window, cx| {
            run(JournalCommand::GoToTheNewest, window, cx);
        }))
        .child(words::came(count));
    div()
        .absolute()
        .top(px(LINE + 8.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(button)
}

fn open(open: &OpenView, clock: Clock, theme: &Theme, run: &Run) -> Stateful<Div> {
    let number = open.entry.number;
    let conversation = open.conversation.as_ref();
    let conversation =
        conversation.map(|it| conversation::conversation(it, number, clock, theme, run));
    let ways = ways::ways(&open.ways, theme, run);
    let run = Rc::clone(run);
    let sign = words::says(&open.entry, clock).sign;
    let fields = words::fields(open, clock).into_iter().map(|field| {
        let says = div().flex_1().min_w_0().text_color(theme.text_2);
        let says = match field.is {
            Text::Words => says,
            Text::Name => says
                .font_family(theme.mono.clone())
                .text_size(theme.code_size),
        };
        div()
            .flex()
            .gap(px(GAP))
            .child(
                div()
                    .w(px(LABEL_WIDTH))
                    .flex_none()
                    .text_color(theme.muted)
                    .child(field.label),
            )
            .child(says.child(field.says))
    });
    div()
        .id("open-entry")
        .debug_selector(|| "open-entry".to_owned())
        .w(px(OPEN_WIDTH))
        .max_w(relative(0.5))
        .h_full()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(8.))
        .overflow_y_scroll()
        .p(px(MARGIN))
        .border_l_1()
        .border_color(theme.line)
        .bg(theme.panel)
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(10.))
                .pb(px(8.))
                .child(div().pt(px(3.)).child(icon(sign, theme)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(words::title(&open.entry, clock)),
                )
                .child(
                    icon_button("close-the-entry", Icon::Cross, "Close  esc", theme)
                        .on_click(move |_, window, cx| run(JournalCommand::Leave, window, cx)),
                ),
        )
        .children(fields)
        .children(ways)
        .children(conversation)
}
