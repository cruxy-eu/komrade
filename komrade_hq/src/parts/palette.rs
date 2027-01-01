//! The command palette as it is drawn: a search field that has the keys, and under it the lines that the search
//! leaves, under their captions. The menu of the "+" is a page of it that drops from there.
//!
//! It draws a [`PaletteView`] and decides nothing: a key and a click run a command of the palette.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, Div, Entity, Focusable, Hsla, IntoElement,
    ScrollHandle, ScrollStrategy, SharedString, Svg, UniformListScrollHandle, Window, div,
    prelude::*, px, uniform_list,
};
use gpui_component::input::{Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp};
use komrade_hq_shell::{Mark, Offer, PaletteCommand, PaletteView, Symbol, Then};
use komrade_hq_theme::bits::once;
use komrade_hq_theme::{Icon, Theme};

use super::over::{DropsFrom, dropped, fitting, heading, line_of_a_menu, over};

const WIDTH: f32 = 620.;
const FIELD_HEIGHT: f32 = 42.;
const LINE_HEIGHT: f32 = 30.;

/// How high the lines are together at most. The others are scrolled to.
const LINES_HEIGHT: f32 = 440.;

/// The part of the height of the window that the lines take at most, and that is free above the palette.
const LINES_OF_THE_WINDOW: f32 = 0.6;
const FREE_ABOVE: f32 = 0.12;

/// The room around the lines.
const AROUND: f32 = 5.;

/// How wide the menu of the "+" is, and how high its lines are together at most.
const MENU_WIDTH: f32 = 300.;
const MENU_LINES_HEIGHT: f32 = 420.;

const NOTHING_FOUND: &str = "Nothing has these words.";

/// What a command of the palette is run through.
type Run = Rc<dyn Fn(PaletteCommand, &mut Window, &mut App)>;

/// What the palette holds between two frames: its field, and how far its lines are scrolled.
pub(crate) struct PalettePane {
    field: Entity<InputState>,
    rows: UniformListScrollHandle,
    /// How far the lines of the menu of the "+" are scrolled.
    lines: ScrollHandle,
    clicked: Clicked,
}

/// The line that the last click that did something was on, by its name.
type Clicked = Rc<RefCell<Option<SharedString>>>;

/// One row of the list. They are all of one height, so that only the ones in sight are drawn.
#[derive(Clone)]
enum Row {
    Caption(SharedString),
    Line(Line),
}

#[derive(Clone)]
struct Line {
    /// What names it. A click is on a line by its name, so one that moves away under the mouse while I press it is not
    /// another one chosen.
    id: SharedString,
    symbol: Option<Symbol>,
    title: SharedString,
    beside: SharedString,
    right: SharedString,
    mark: Option<Mark>,
    is_at: bool,
    then: Then,
}

impl PalettePane {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            field: cx.new(|cx| InputState::new(window, cx)),
            rows: UniformListScrollHandle::new(),
            lines: ScrollHandle::new(),
            clicked: Clicked::default(),
        }
    }

    /// Its search field, which tells whoever subscribes that its text changed.
    pub(crate) fn field(&self) -> &Entity<InputState> {
        &self.field
    }

    /// The command that something that happened to the field runs, while the palette shows `view`.
    pub(crate) fn command_of<C>(
        &self,
        event: &InputEvent,
        view: &PaletteView<C>,
        cx: &App,
    ) -> Option<PaletteCommand> {
        let InputEvent::Change = event else {
            return None;
        };
        let query = self.field.read(cx).value().to_string();
        (query != view.query).then_some(PaletteCommand::Search { query })
    }

    pub(crate) fn has_the_keys(&self, window: &Window, cx: &App) -> bool {
        self.field.focus_handle(cx).is_focused(window)
    }

    pub(crate) fn take_the_keys(&self, window: &mut Window, cx: &mut App) {
        self.field.update(cx, |field, cx| field.focus(window, cx));
    }

    /// Puts what `view` says in the field, and the line that I am at in sight.
    pub(crate) fn show<C>(&self, view: &PaletteView<C>, window: &mut Window, cx: &mut App) {
        let (asks, query) = (view.page.asks.clone(), view.query.clone());
        self.field.update(cx, |field, cx| {
            field.set_placeholder(SharedString::from(asks), window, cx);
            if field.value().as_ref() != query {
                field.set_value(query, window, cx);
            }
        });
        self.show_the_selected(view);
    }

    /// Puts the line that I am at in sight.
    pub(crate) fn show_the_selected<C>(&self, view: &PaletteView<C>) {
        self.rows
            .scroll_to_item(selected_row(view), ScrollStrategy::Nearest);
        if let Some(at) = view.at {
            self.lines.scroll_to_item(at);
        }
    }

    /// Whether the line that I am at is drawn whole.
    #[cfg(test)]
    pub(crate) fn has_the_selected_in_sight<C>(&self, view: &PaletteView<C>) -> bool {
        let list = self.rows.0.borrow().base_handle.clone();
        let top = px(selected_row(view) as f32 * LINE_HEIGHT) + list.offset().y;
        top >= px(0.) && top + px(LINE_HEIGHT) <= list.bounds().size.height
    }

    /// The palette over the window, as `view` says it is.
    pub(crate) fn draw<C>(
        &self,
        view: &PaletteView<C>,
        window: &Window,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<C> {
        let field = div()
            .h(px(FIELD_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(13.))
            .border_b_1()
            .border_color(theme.line_2)
            .text_size(px(14.))
            .child(Icon::Search.in_colour(theme.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.field).appearance(false).bordered(false)),
            );
        let rows = rows(view);
        let note = view.note.clone();
        // That nothing was found is not said of what could not be looked through.
        let has_lines = !rows.is_empty() || note.is_none();
        let most = window.viewport_size().height * LINES_OF_THE_WINDOW;
        let height = px((rows.len().max(1) as f32 * LINE_HEIGHT).min(LINES_HEIGHT)).min(most);
        let panel = with_the_keys(div(), run)
            .w(fitting(WIDTH, window))
            .flex()
            .flex_col()
            .text_color(theme.text_2)
            .child(field)
            .children(has_lines.then(|| {
                div()
                    .h(height + px(2. * AROUND))
                    .p(px(AROUND))
                    .child(self.lines(rows, theme, run))
            }))
            .children(note.map(|note| {
                let note = caption(note.into(), theme).debug_selector(|| "palette note".to_owned());
                div().flex_none().px(px(AROUND)).child(note)
            }));
        over(
            panel.into_any_element(),
            FREE_ABOVE,
            window,
            theme,
            Rc::new(does(PaletteCommand::Close, run)),
        )
    }

    /// The same as the menu that drops from the "+", which holds it.
    pub(crate) fn menu<C>(
        &self,
        view: &PaletteView<C>,
        window: &Window,
        theme: &Theme,
        run: &Run,
    ) -> AnyElement {
        let search = div()
            .h(px(36.))
            .mb(px(4.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(9.))
            .child(Icon::Search.in_colour(theme.faint))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.field)
                        .appearance(false)
                        .bordered(false)
                        .px_0(),
                ),
            );
        let lines = view.lines.iter().enumerate().map(|(at, offer)| {
            let caption = starts_a_caption(&view.lines, at).then(|| heading(offer.under, theme));
            let id = SharedString::from(offer.id.clone());
            let choose = does(
                PaletteCommand::ChooseLine {
                    id: offer.id.clone(),
                },
                run,
            );
            let line = line_of_a_menu(
                id,
                offer.symbol.map(icon),
                &offer.title,
                &offer.right,
                view.at == Some(at),
                theme,
            );
            div()
                .flex_none()
                .children(caption)
                .child(line.on_click(once(choose)))
        });
        let has_none = view.lines.is_empty();
        let list = div()
            .id("menu-lines")
            .max_h(px(MENU_LINES_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.lines)
            .children(lines)
            .children(has_none.then(|| heading(NOTHING_FOUND, theme)));
        let menu = with_the_keys(div(), run)
            .w(px(MENU_WIDTH))
            .child(search)
            .child(list);
        let close = Rc::new(does(PaletteCommand::Close, run));
        dropped(menu, DropsFrom::ItsLeft, window, theme, close)
    }

    fn lines(&self, rows: Vec<Row>, theme: &Theme, run: &Run) -> AnyElement {
        if rows.is_empty() {
            return caption(NOTHING_FOUND.into(), theme).into_any_element();
        }
        let (theme, run) = (theme.clone(), Rc::clone(run));
        let clicked = Rc::clone(&self.clicked);
        uniform_list("lines", rows.len(), move |range, _, _| {
            rows[range]
                .iter()
                .map(|row| match row {
                    Row::Caption(words) => caption(words.clone(), &theme).into_any_element(),
                    Row::Line(line) => drawn(line, &clicked, &theme, &run).into_any_element(),
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.rows)
        .size_full()
        .into_any_element()
    }
}

/// What runs `command` of the palette, which has the key or the click for itself.
fn does(command: PaletteCommand, run: &Run) -> impl Fn(&mut Window, &mut App) + use<> {
    let run = Rc::clone(run);
    move |window: &mut Window, cx: &mut App| {
        cx.stop_propagation();
        run(command.clone(), window, cx);
    }
}

/// `panel`, around the search field, with the keys that go through its lines: the field has them for itself otherwise.
fn with_the_keys(panel: Div, run: &Run) -> Div {
    let [next, previous, choose, close] = [
        PaletteCommand::Next,
        PaletteCommand::Previous,
        PaletteCommand::Choose,
        PaletteCommand::Close,
    ]
    .map(|command| does(command, run));
    panel
        .capture_action(move |_: &MoveDown, window, cx| next(window, cx))
        .capture_action(move |_: &MoveUp, window, cx| previous(window, cx))
        .capture_action(move |_: &Enter, window, cx| choose(window, cx))
        .capture_action(move |_: &Escape, window, cx| close(window, cx))
}

/// Whether the line at `at` is the first one under its caption, and has one.
fn starts_a_caption<C>(lines: &[Offer<C>], at: usize) -> bool {
    let under = lines[at].under;
    let above = at.checked_sub(1).map(|above| lines[above].under);
    !under.is_empty() && above != Some(under)
}

/// The row at which the line at `at` is, among the captions.
fn row_of<C>(view: &PaletteView<C>, at: usize) -> usize {
    let captions = (0..=at).filter(|at| starts_a_caption(&view.lines, *at));
    at + captions.count()
}

/// The row to have in sight for the line that I am at: the caption over the first line is seen with it.
pub(crate) fn selected_row<C>(view: &PaletteView<C>) -> usize {
    match view.at {
        Some(0) | None => 0,
        Some(at) => row_of(view, at),
    }
}

fn rows<C>(view: &PaletteView<C>) -> Vec<Row> {
    let lines = view.lines.iter().enumerate();
    lines
        .flat_map(|(at, offer)| {
            let caption = starts_a_caption(&view.lines, at)
                .then(|| Row::Caption(SharedString::from(offer.under)));
            let line = Row::Line(Line {
                id: offer.id.clone().into(),
                symbol: offer.symbol,
                title: offer.title.clone().into(),
                beside: offer.beside.clone().into(),
                right: offer.right.clone().into(),
                mark: offer.mark,
                is_at: view.at == Some(at),
                then: offer.then,
            });
            caption.into_iter().chain([line])
        })
        .collect()
}

fn caption(words: SharedString, theme: &Theme) -> Div {
    div()
        .h(px(LINE_HEIGHT))
        .flex()
        .items_center()
        .px(px(9.))
        .text_size(theme.small_size)
        .text_color(theme.faint)
        .child(words)
}

/// Whether `click` on `line` is meant for it. One that comes quickly after another is when both were on this line and it
/// stays where it is, as one of Display options does: I click through its values. Any other line may have come under the
/// mouse in between.
fn is_meant(click: &ClickEvent, line: &Line, clicked: &Clicked) -> bool {
    let is_again = clicked.borrow().as_ref() == Some(&line.id);
    let is_meant = click.click_count() <= 1 || (is_again && line.then == Then::Stays);
    if is_meant {
        clicked.replace(Some(line.id.clone()));
    }
    is_meant
}

fn drawn(line: &Line, clicked: &Clicked, theme: &Theme, run: &Run) -> impl IntoElement + use<> {
    let (pressed, clicked, run) = (line.clone(), Rc::clone(clicked), Rc::clone(run));
    let hover = theme.hover;
    let is_gone = matches!(line.symbol, Some(Symbol::GoneFile | Symbol::ViewedGoneFile));
    let is_viewed = matches!(
        line.symbol,
        Some(Symbol::ViewedFile | Symbol::ViewedGoneFile)
    );
    let of_the_icon = match is_viewed {
        true => theme.accent_text,
        false => theme.muted,
    };
    let small = |words: &SharedString, colour: Hsla| {
        div()
            .text_size(theme.small_size)
            .text_color(colour)
            .child(words.clone())
    };
    div()
        .id(line.id.clone())
        .h(px(LINE_HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .gap(px(9.))
        .px(px(9.))
        .rounded(px(6.))
        .whitespace_nowrap()
        .cursor_pointer()
        .map(|this| match line.is_at {
            true => this.bg(theme.select).text_color(theme.text),
            false => this.hover(move |style| style.bg(hover)),
        })
        .debug_selector(|| line.title.to_string())
        .on_click(move |click, window, cx| {
            if is_meant(click, &pressed, &clicked) {
                let id = pressed.id.to_string();
                run(PaletteCommand::ChooseLine { id }, window, cx);
            }
        })
        // Without an icon its room stays, so every title starts at one edge.
        .child(
            div()
                .flex_none()
                .size(px(14.))
                .children(line.symbol.map(|it| icon(it).in_colour(of_the_icon))),
        )
        .child(
            div()
                .flex_shrink(1.)
                .min_w_0()
                .truncate()
                .when(is_gone, Styled::line_through)
                .child(line.title.clone()),
        )
        .children((!line.beside.is_empty()).then(|| {
            small(&line.beside, theme.faint)
                .flex_shrink(1.)
                .min_w_0()
                .truncate()
        }))
        .child(
            small(&line.right, theme.muted)
                .flex_none()
                .ml_auto()
                .pl(px(12.)),
        )
        .children(line.mark.map(|mark| marked(mark, theme)))
}

fn icon(symbol: Symbol) -> Icon {
    match symbol {
        Symbol::Workspace => Icon::Branch,
        Symbol::WalkieTalkie | Symbol::Hotline => Icon::WalkieTalkie,
        Symbol::Journal => Icon::Journal,
        Symbol::Session => Icon::Session,
        Symbol::Claude => Icon::Claude,
        Symbol::PullRequest => Icon::PullRequest,
        Symbol::Draft => Icon::Draft,
        Symbol::File | Symbol::GoneFile => Icon::File,
        Symbol::ViewedFile | Symbol::ViewedGoneFile => Icon::Check,
        Symbol::Search => Icon::Search,
        Symbol::Filter => Icon::Filter,
        Symbol::Refresh => Icon::Refresh,
        Symbol::Options => Icon::Options,
        Symbol::Sidebar => Icon::Sidebar,
        Symbol::Files | Symbol::Pane => Icon::Files,
        Symbol::Columns => Icon::Columns,
        Symbol::New => Icon::Plus,
        Symbol::Stop => Icon::Alert,
    }
}

fn marked(mark: Mark, theme: &Theme) -> AnyElement {
    let icon = |icon: Icon, colour: Hsla| -> Svg { icon.in_colour(colour) };
    match mark {
        Mark::Passed => icon(Icon::Check, theme.green).into_any_element(),
        Mark::Running => icon(Icon::Running, theme.yellow).into_any_element(),
        Mark::Failed => icon(Icon::Failed, theme.red).into_any_element(),
        Mark::Unread => div()
            .flex_none()
            .size(px(6.))
            .rounded_full()
            .bg(theme.accent)
            .into_any_element(),
    }
}
