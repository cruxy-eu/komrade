//! A list of choices that drops from what I pressed.

use std::rc::Rc;

use gpui::{
    App, Hsla, IntoElement, RenderOnce, ScrollHandle, SharedString, Window, anchored, deferred,
    div, point, prelude::*, px,
};

use crate::bits::floating;
use crate::{Icon, Theme};

/// The room that stays free between the list and the edge of the window.
const FREE_BESIDE: f32 = 8.;
const WIDTH: f32 = 220.;
const LINE: f32 = 30.;
/// How high the lines are together at most. The others are scrolled to.
const LINES: f32 = 330.;

/// One choice.
pub struct DropDownLine {
    pub icon: Option<(Icon, Hsla)>,
    pub says: SharedString,
    /// The keys are at it.
    pub is_at: bool,
    /// It is what was chosen before.
    pub is_chosen: bool,
}

/// What was done with the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropDownDid {
    /// The line at this place was chosen.
    Chose(usize),
    /// A press beside it, which does nothing else.
    Closed,
}

type Did = Rc<dyn Fn(DropDownDid, &mut Window, &mut App)>;

/// The list, over the window and inside its edges, under the relative element that holds it.
#[derive(IntoElement)]
pub struct DropDown {
    lines: Vec<DropDownLine>,
    scrolled: ScrollHandle,
    did: Did,
}

impl DropDown {
    pub fn new(
        lines: Vec<DropDownLine>,
        scrolled: &ScrollHandle,
        did: impl Fn(DropDownDid, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            lines,
            scrolled: scrolled.clone(),
            did: Rc::new(did),
        }
    }
}

impl RenderOnce for DropDown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let Self {
            lines,
            scrolled,
            did,
        } = self;
        let size = window.viewport_size();
        let closes = Rc::clone(&did);
        let beside = div()
            .id("beside-the-drop-down")
            .occlude()
            .w(size.width)
            .h(size.height)
            .on_any_mouse_down(move |_, window, cx| {
                // The keys stay where they are until the state moves them.
                window.prevent_default();
                cx.stop_propagation();
                closes(DropDownDid::Closed, window, cx);
            });
        let lines = lines.into_iter().enumerate();
        let lines = lines.map(|(at, it)| line(at, it, Rc::clone(&did), &theme));
        let list = floating("drop-down", div(), &theme)
            .w(px(WIDTH))
            .p(px(5.))
            .text_color(theme.text_2)
            .text_size(theme.text_size)
            .child(
                div()
                    .id("drop-down-lines")
                    .max_h(px(LINES))
                    .overflow_y_scroll()
                    .track_scroll(&scrolled)
                    .children(lines),
            );
        let list = anchored()
            .snap_to_window_with_margin(px(FREE_BESIDE))
            .child(list);
        let beside = anchored().position(point(px(0.), px(0.))).child(beside);
        div()
            .absolute()
            .top_full()
            .left_0()
            .child(deferred(beside).with_priority(1))
            .child(deferred(list).with_priority(2))
    }
}

fn line(at: usize, line: DropDownLine, did: Did, theme: &Theme) -> impl IntoElement + use<> {
    let hover = theme.hover;
    div()
        .id(("drop-down-line", at))
        .debug_selector(|| format!("drop-down-line:{at}"))
        .h(px(LINE))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(9.))
        .px(px(9.))
        .rounded(px(6.))
        .whitespace_nowrap()
        .cursor_pointer()
        .map(|it| match line.is_at {
            true => it.bg(theme.select).text_color(theme.text),
            false => it.hover(move |style| style.bg(hover)),
        })
        .on_click(move |_, window, cx| did(DropDownDid::Chose(at), window, cx))
        .children(line.icon.map(|(icon, colour)| icon.in_colour(colour)))
        .child(div().flex_1().min_w_0().truncate().child(line.says))
        .children(line.is_chosen.then(|| Icon::Tick.in_colour(theme.green)))
}
