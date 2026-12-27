//! The command palette as it is drawn: a search field that has the keys, and under it the lines that the search
//! leaves, under their captions.
//!
//! It draws a [`PaletteView`] and decides nothing: a key and a click run a command of the palette.

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Div, Entity, Focusable, Hsla, IntoElement, ScrollStrategy,
    SharedString, Svg, UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};
use gpui_component::input::{Enter, Escape, Input, InputEvent, InputState, MoveDown, MoveUp};
use komrade_hq_shell::{Mark, Offer, PaletteCommand, PaletteView, Symbol};
use komrade_hq_theme::{Icon, Theme};

use super::over::{fitting, over};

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

/// What a command of the palette is run through.
type Run = Rc<dyn Fn(PaletteCommand, &mut Window, &mut App)>;

/// What the palette holds between two frames: its field, and how far its lines are scrolled.
pub(crate) struct PalettePane {
    field: Entity<InputState>,
    rows: UniformListScrollHandle,
}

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
}

impl PalettePane {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            field: cx.new(|cx| InputState::new(window, cx)),
            rows: UniformListScrollHandle::new(),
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
        let (asks, query) = (view.asks.clone(), view.query.clone());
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
        let runs = |command: PaletteCommand| {
            let run = Rc::clone(run);
            move |window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                run(command.clone(), window, cx);
            }
        };
        let (next, previous) = (runs(PaletteCommand::Next), runs(PaletteCommand::Previous));
        let (choose, escape) = (runs(PaletteCommand::Choose), runs(PaletteCommand::Close));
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
        let most = window.viewport_size().height * LINES_OF_THE_WINDOW;
        let height = px((rows.len().max(1) as f32 * LINE_HEIGHT).min(LINES_HEIGHT)).min(most);
        let panel = div()
            .w(fitting(WIDTH, window))
            .flex()
            .flex_col()
            .text_color(theme.text_2)
            .capture_action(move |_: &MoveDown, window, cx| next(window, cx))
            .capture_action(move |_: &MoveUp, window, cx| previous(window, cx))
            .capture_action(move |_: &Enter, window, cx| choose(window, cx))
            .capture_action(move |_: &Escape, window, cx| escape(window, cx))
            .child(field)
            .child(
                div()
                    .h(height + px(2. * AROUND))
                    .p(px(AROUND))
                    .child(self.lines(rows, theme, run)),
            );
        over(
            panel.into_any_element(),
            FREE_ABOVE,
            window,
            theme,
            Rc::new(runs(PaletteCommand::Close)),
        )
    }

    fn lines(&self, rows: Vec<Row>, theme: &Theme, run: &Run) -> AnyElement {
        if rows.is_empty() {
            return caption("Nothing has these words.".into(), theme).into_any_element();
        }
        let (theme, run) = (theme.clone(), Rc::clone(run));
        uniform_list("lines", rows.len(), move |range, _, _| {
            rows[range]
                .iter()
                .map(|row| match row {
                    Row::Caption(words) => caption(words.clone(), &theme).into_any_element(),
                    Row::Line(line) => drawn(line, &theme, &run).into_any_element(),
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.rows)
        .size_full()
        .into_any_element()
    }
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

fn drawn(line: &Line, theme: &Theme, run: &Run) -> impl IntoElement + use<> {
    let (id, run) = (line.id.clone(), Rc::clone(run));
    let hover = theme.hover;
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
        .on_click(move |_, window, cx| {
            let id = id.to_string();
            run(PaletteCommand::ChooseLine { id }, window, cx);
        })
        // Without an icon its room stays, so every title starts at one edge.
        .child(
            div()
                .flex_none()
                .size(px(14.))
                .children(line.symbol.map(|it| icon(it).in_colour(theme.muted))),
        )
        .child(
            div()
                .flex_shrink(1.)
                .min_w_0()
                .truncate()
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
        Symbol::Session => Icon::Session,
        Symbol::PullRequest => Icon::PullRequest,
        Symbol::Draft => Icon::Draft,
        Symbol::File => Icon::File,
        Symbol::Search => Icon::Search,
        Symbol::Filter => Icon::Filter,
        Symbol::Refresh => Icon::Refresh,
        Symbol::Options => Icon::Options,
        Symbol::Sidebar => Icon::Sidebar,
        Symbol::Files => Icon::Files,
        Symbol::Columns => Icon::Columns,
        Symbol::New => Icon::Plus,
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
