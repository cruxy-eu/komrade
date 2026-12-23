//! A menu that I search by typing: a field that has the keys, and the lines under it that the search leaves.
//!
//! It opens at a line of the window and lies over everything. It is drawn from what its owner holds, a `SearchMenu` of
//! `komrade_hq_shell`, and tells it each key and each click.

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Div, Entity, Focusable, IntoElement, MouseButton, Pixels,
    ScrollStrategy, SharedString, Size, UniformListScrollHandle, Window, anchored, deferred, div,
    point, prelude::*, px, uniform_list,
};
use gpui_component::input::{Enter, Escape, Input, InputState, MoveDown, MoveUp};

use crate::icons::Icon;
use crate::theme::Theme;

const WIDTH: f32 = 380.;
const FIELD_HEIGHT: f32 = 36.;
const LINE_HEIGHT: f32 = 28.;

/// How many lines are in sight at most. The others are scrolled to.
const LINES_IN_SIGHT: usize = 10;

/// The room around the lines, and the border on both sides.
const AROUND: f32 = 10.;

/// The room that stays free between the menu and an end of the window.
const FREE: f32 = 8.;

/// Something I did in a menu that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuInput {
    Next,
    Previous,
    /// Choose the line I am at.
    Choose,
    /// Choose the line at this place.
    ChooseAt(usize),
    Close,
}

/// What an input of a menu does.
pub type OnMenuInput = Rc<dyn Fn(MenuInput, &mut Window, &mut App)>;

/// Where a menu opens, in the window: under a line of it, or above that when there is no room under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub left: Pixels,
    pub top: Pixels,
    pub bottom: Pixels,
    pub window: Size<Pixels>,
}

/// What a menu shows.
pub struct Lines {
    /// What names each line that the search leaves. A click is on a line by its name, so one that moves away under the
    /// mouse while I press it is not another one chosen.
    pub names: Rc<[SharedString]>,
    /// How many there are without a search.
    pub all: usize,
    /// The one I am at.
    pub at: Option<usize>,
    /// Draws what is in the line at a place. It is asked for the ones in sight alone.
    pub line: Rc<dyn Fn(usize) -> Div>,
    /// What stands there when the search leaves no line.
    pub none: SharedString,
}

/// What a menu holds between two frames: its field, and how far its lines are scrolled.
pub struct SearchMenu {
    field: Entity<InputState>,
    lines: UniformListScrollHandle,
}

impl SearchMenu {
    pub fn new(placeholder: &'static str, window: &mut Window, cx: &mut App) -> Self {
        Self {
            field: cx.new(|cx| InputState::new(window, cx).placeholder(placeholder)),
            lines: UniformListScrollHandle::new(),
        }
    }

    /// Its search field, which tells whoever subscribes that its text changed.
    pub fn field(&self) -> &Entity<InputState> {
        &self.field
    }

    pub fn has_the_keys(&self, window: &Window, cx: &App) -> bool {
        self.field.focus_handle(cx).is_focused(window)
    }

    pub fn take_the_keys(&self, window: &mut Window, cx: &mut App) {
        self.field.update(cx, |field, cx| field.focus(window, cx));
    }

    /// Puts `query` in its field, and the line `at` in sight.
    pub fn show(&self, query: &str, at: Option<usize>, window: &mut Window, cx: &mut App) {
        if self.field.read(cx).value().as_ref() != query {
            let query = query.to_owned();
            self.field
                .update(cx, |field, cx| field.set_value(query, window, cx));
        }
        if let Some(at) = at {
            self.lines.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    /// The menu at `place`, over the whole window: a click beside it closes it, and does nothing else.
    pub fn draw(
        &self,
        place: Place,
        lines: Lines,
        theme: &Theme,
        on: &OnMenuInput,
    ) -> impl IntoElement + use<> {
        let run = |input: MenuInput| {
            let on = Rc::clone(on);
            move |window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                on(input, window, cx);
            }
        };
        let (next, previous) = (run(MenuInput::Next), run(MenuInput::Previous));
        let (choose, escape) = (run(MenuInput::Choose), run(MenuInput::Close));
        let beside = run(MenuInput::Close);
        let field = div()
            .h(px(FIELD_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(7.))
            .px(px(11.))
            .border_b_1()
            .border_color(theme.line_2)
            .child(Icon::Search.in_colour(theme.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.field).appearance(false).bordered(false)),
            );
        let (top, in_sight) = placed(place, lines.names.len(), lines.all);
        let panel = div()
            .id("search-menu")
            .occlude()
            .absolute()
            .left(place.left)
            .top(top)
            .w(px(WIDTH))
            .flex()
            .flex_col()
            .rounded(px(8.))
            .border_1()
            .border_color(theme.line_2)
            .bg(theme.panel_2)
            .shadow_lg()
            .overflow_hidden()
            .text_size(theme.small_size)
            .text_color(theme.text_2)
            // The keys stay in the field, wherever in the menu I click.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .capture_action(move |_: &MoveDown, window, cx| next(window, cx))
            .capture_action(move |_: &MoveUp, window, cx| previous(window, cx))
            .capture_action(move |_: &Enter, window, cx| choose(window, cx))
            .capture_action(move |_: &Escape, window, cx| escape(window, cx))
            .child(field)
            .child(
                div()
                    .h(px(in_sight + AROUND - 2.))
                    .p(px(4.))
                    .child(self.lines(lines, theme, on)),
            );
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("beside-the-menu")
                    .occlude()
                    .relative()
                    .w(place.window.width)
                    .h(place.window.height)
                    .on_any_mouse_down(move |_, window, cx| {
                        window.prevent_default();
                        beside(window, cx);
                    })
                    .child(panel),
            ),
        )
        .with_priority(1)
    }

    fn lines(&self, lines: Lines, theme: &Theme, on: &OnMenuInput) -> AnyElement {
        let Lines {
            names,
            at,
            line,
            none,
            ..
        } = lines;
        if names.is_empty() {
            return div()
                .h(px(LINE_HEIGHT))
                .flex()
                .items_center()
                .px(px(8.))
                .text_color(theme.muted)
                .child(none)
                .into_any_element();
        }
        let on = Rc::clone(on);
        let (select, hover) = (theme.select, theme.hover);
        uniform_list("lines", names.len(), move |range, _, _| {
            range
                .map(|place| {
                    let on = Rc::clone(&on);
                    div()
                        .id(names[place].clone())
                        .h(px(LINE_HEIGHT))
                        .w_full()
                        .flex()
                        .items_center()
                        .px(px(8.))
                        .rounded(px(5.))
                        .whitespace_nowrap()
                        .cursor_pointer()
                        .map(|this| match at == Some(place) {
                            true => this.bg(select),
                            false => this.hover(move |style| style.bg(hover)),
                        })
                        .on_click(move |_, window, cx| on(MenuInput::ChooseAt(place), window, cx))
                        .child(line(place).w_full().min_w_0())
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(&self.lines)
        .size_full()
        .into_any_element()
    }
}

/// How high the lines are that are in sight of `count`. One line says that there is none.
fn height_of_lines(count: usize) -> f32 {
    // A menu has ten lines in sight at most, which a float holds as they are.
    count.clamp(1, LINES_IN_SIGHT) as f32 * LINE_HEIGHT
}

/// Where the top of a menu is, and how high its lines are, when a search leaves `count` of `all`.
///
/// Under its line it is as high as what the search leaves. Above it, it stays as high as it opened, so the field does not
/// move while I type.
fn placed(place: Place, count: usize, all: usize) -> (Pixels, f32) {
    let most = height_of_lines(all);
    let height = FIELD_HEIGHT + most + AROUND;
    let lowest = place.window.height - px(height + FREE);
    if place.bottom <= lowest {
        (place.bottom, height_of_lines(count))
    } else {
        ((place.top - px(height)).min(lowest).max(px(FREE)), most)
    }
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    fn at(top: f32) -> Place {
        Place {
            left: px(0.),
            top: px(top),
            bottom: px(top + 30.),
            window: size(px(900.), px(600.)),
        }
    }

    #[test]
    fn a_menu_is_under_its_line_and_above_it_where_there_is_no_room() {
        assert_eq!(placed(at(100.), 2, 96), (px(130.), height_of_lines(2)));

        let (top, lines) = placed(at(500.), 96, 96);
        assert_eq!(top + px(FIELD_HEIGHT + lines + AROUND), px(500.));
        assert_eq!(
            placed(at(500.), 2, 96),
            (top, lines),
            "the field stays where it is while I type"
        );
    }

    #[test]
    fn a_menu_stays_in_a_window_that_is_too_low_for_it() {
        let low = Place {
            window: size(px(900.), px(300.)),
            ..at(200.)
        };
        assert_eq!(placed(low, 96, 96).0, px(FREE));
    }

    #[test]
    fn a_menu_grows_with_its_lines_up_to_a_height() {
        assert_eq!(height_of_lines(0), height_of_lines(1));
        assert!(height_of_lines(3) < height_of_lines(10));
        assert_eq!(height_of_lines(10), height_of_lines(500));
    }
}
