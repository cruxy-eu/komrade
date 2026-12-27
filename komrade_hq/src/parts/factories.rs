//! The switch of factories in the title bar, and the list that drops from it.

use std::rc::Rc;

use gpui::{App, FontWeight, IntoElement, Window, deferred, div, prelude::*, px, rgba};
use gpui_component::tooltip::Tooltip;
use komrade_hq_shell::ShellCommand;
use komrade_hq_theme::bits::letter_mark;
use komrade_hq_theme::{Icon, Theme};

use super::over::OnClick;
use super::titlebar::HEIGHT;
use crate::factories::{FactoriesCommand, FactoryLine, SwitchView, called};

/// Where the list starts, a little left of the switch, and how wide it is.
const LIST_LEFT: f32 = 84.;
const LIST_WIDTH: f32 = 230.;

const LINE_HEIGHT: f32 = 34.;

/// How high the lines are together at most. The others are scrolled to.
const LINES_HEIGHT: f32 = 300.;

/// What a click of the switch does: it opens its list.
pub(crate) type OnShell = Rc<dyn Fn(ShellCommand, &mut Window, &mut App)>;

/// What a click on a line does.
pub(crate) type OnFactories = Rc<dyn Fn(FactoriesCommand, &mut Window, &mut App)>;

/// The factory that the list is about, which opens the list of them all.
pub(crate) fn switch(view: &SwitchView, theme: &Theme, run: &OnShell) -> impl IntoElement + use<> {
    let run = Rc::clone(run);
    let name = called(view.chosen.as_ref()).to_owned();
    div()
        .id("switch-factory")
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(6.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|it| it.bg(rgba(0xffffff12)))
        .tooltip(|window, cx| Tooltip::new("Switch factory").build(window, cx))
        // The title bar would move the window with it.
        .on_any_mouse_down(|_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .on_click(move |_, window, cx| run(ShellCommand::ToggleFactories, window, cx))
        .child(div().min_w_0().truncate().child(name))
        .child(Icon::ChevronDown.in_colour(theme.text))
        .children(view.another_needs_me.then(|| {
            div()
                .id("another-factory")
                .size(px(6.))
                .flex_none()
                .rounded_full()
                .bg(theme.accent)
                .tooltip(|window, cx| Tooltip::new("Another factory needs you").build(window, cx))
        }))
}

/// The list under the switch, over the window. A click beside it does `close`, and nothing else.
pub(crate) fn factories(
    view: &SwitchView,
    theme: &Theme,
    run: &OnFactories,
    close: OnClick,
) -> impl IntoElement + use<> {
    let lines = view.lines.iter().enumerate();
    let list = div()
        .id("factories")
        .occlude()
        .absolute()
        .left(px(LIST_LEFT))
        .top(px(HEIGHT - 2.))
        .w(px(LIST_WIDTH))
        .p(px(6.))
        .rounded(px(11.))
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.overlay)
        .shadow_lg()
        .text_color(theme.text_2)
        .on_any_mouse_down(|_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(
            div()
                .id("factory-lines")
                .max_h(px(LINES_HEIGHT))
                .overflow_y_scroll()
                .children(lines.map(|(at, line)| self::line(at, line, theme, run))),
        );
    let beside = div()
        .id("beside-the-factories")
        .occlude()
        .absolute()
        .inset_0()
        .on_any_mouse_down(move |_, window, cx| {
            // The keys stay where they are until the state moves them.
            window.prevent_default();
            cx.stop_propagation();
            close(window, cx);
        })
        .child(list);
    deferred(beside).with_priority(1)
}

fn line(
    at: usize,
    line: &FactoryLine,
    theme: &Theme,
    run: &OnFactories,
) -> impl IntoElement + use<> {
    let (run, factory, hover) = (Rc::clone(run), line.factory.clone(), theme.hover);
    let name = called(line.factory.as_ref()).to_owned();
    let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    let mark = match line.factory {
        Some(_) => letter_mark(letter, theme).into_any_element(),
        None => Icon::Branch.in_colour(theme.muted).into_any_element(),
    };
    div()
        .id(("factory", at))
        .h(px(LINE_HEIGHT))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .rounded(px(7.))
        .whitespace_nowrap()
        .cursor_pointer()
        .map(|this| match line.is_chosen {
            true => this.bg(theme.select).text_color(theme.text),
            false => this.hover(move |style| style.bg(hover)),
        })
        .on_click(move |_, window, cx| {
            let factory = factory.clone();
            run(FactoriesCommand::Choose { factory }, window, cx);
        })
        .child(mark)
        .child(div().min_w_0().truncate().child(name))
        .child(
            div()
                .ml_auto()
                .flex_none()
                .pl(px(14.))
                .text_size(theme.small_size)
                .text_color(theme.faint)
                .children((line.need_me > 0).then(|| line.need_me.to_string())),
        )
        .children(line.is_chosen.then(|| Icon::Tick.in_colour(theme.text)))
}
