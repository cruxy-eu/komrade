//! The lists that drop down in the dialog.

use gpui::{AnyElement, Div, FontWeight, Stateful, deferred, div, prelude::*, px};
use gpui_component::input::Input;
use komrade_hq_theme::{Icon, Theme};

use super::{Run, StartPane, form::icon, runs};
use crate::menu::MenuOf;
use crate::state::StartCommand;
use crate::view::{FormView, MenuLine, MenuView};

const LINE_HEIGHT: f32 = 34.;

/// How high the lines are together at most. The others are scrolled to.
const LINES_HEIGHT: f32 = 300.;

/// Over the dialog, which is over the window.
const PRIORITY: usize = 2;

/// The letter that marks a project.
pub(super) fn mark(letter: String, theme: &Theme) -> Div {
    div()
        .size(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .bg(theme.select)
        .text_size(px(10.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_2)
        .child(letter)
}

/// The list `of`, when it is open, under the control that it drops down from.
pub(super) fn under(
    pane: &StartPane,
    form: &FormView,
    of: MenuOf,
    theme: &Theme,
    run: &Run,
) -> Option<AnyElement> {
    let menu = form.menu.as_ref().filter(|menu| menu.of == of)?;
    let list = list(pane, menu, theme, run).top_full().mt(px(6.));
    // One that is wider than its control stays within the dialog.
    let list = match of {
        MenuOf::Folder => list.right_0(),
        MenuOf::Project | MenuOf::Base | MenuOf::Session => list.left_0(),
    };
    Some(on_top(list.w_full().min_w(px(240.))))
}

/// The list `of` above its control, where there is no room under it.
pub(super) fn above(
    pane: &StartPane,
    form: &FormView,
    of: MenuOf,
    theme: &Theme,
    run: &Run,
) -> Option<AnyElement> {
    let menu = form.menu.as_ref().filter(|menu| menu.of == of)?;
    // Over the control, which is 40 high, and the 6 between them.
    let list = list(pane, menu, theme, run).bottom(px(46.)).left_0();
    Some(on_top(list.w_full()))
}

/// The branches to start from, at the right edge under the one that is chosen.
pub(super) fn under_the_base(
    pane: &StartPane,
    form: &FormView,
    theme: &Theme,
    run: &Run,
) -> Option<AnyElement> {
    let menu = form.menu.as_ref().filter(|menu| menu.of == MenuOf::Base)?;
    let list = list(pane, menu, theme, run).top(px(30.)).right_0();
    Some(on_top(list.w(px(320.))))
}

fn on_top(list: Stateful<Div>) -> AnyElement {
    deferred(list).with_priority(PRIORITY).into_any_element()
}

fn list(pane: &StartPane, menu: &MenuView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let search = div()
        .h(px(36.))
        .mb(px(4.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(9.))
        .child(Icon::Search.in_colour(theme.faint))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&pane.search).appearance(false).bordered(false)),
        );
    let lines = menu.lines.iter().enumerate();
    div()
        .id("menu")
        .occlude()
        .absolute()
        .p(px(6.))
        .rounded(px(11.))
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.overlay)
        .shadow_lg()
        .text_color(theme.text_2)
        .on_any_mouse_down(|_, window, cx| {
            // The keys stay in its search.
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(search)
        .child(
            div()
                .id("menu-lines")
                .max_h(px(LINES_HEIGHT))
                .overflow_y_scroll()
                .track_scroll(&pane.lines)
                .children(lines.map(|(at, line)| {
                    let heading = line.heading.as_ref().map(|it| self::heading(it, theme));
                    div()
                        .flex_none()
                        .children(heading)
                        .child(self::line(at, line, menu.of, theme, run))
                })),
        )
        .children(menu.note.as_ref().map(|note| {
            div()
                .px(px(10.))
                .py(px(8.))
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(note.clone())
        }))
}

/// What stands above the first line of several that belong together.
fn heading(text: &str, theme: &Theme) -> Div {
    div()
        .px(px(10.))
        .pt(px(8.))
        .pb(px(4.))
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .child(text.to_owned())
}

fn line(at: usize, line: &MenuLine, of: MenuOf, theme: &Theme, run: &Run) -> Stateful<Div> {
    let hover = theme.hover;
    let letter = || {
        line.label
            .chars()
            .take(1)
            .flat_map(char::to_uppercase)
            .collect()
    };
    let marks = of == MenuOf::Project;
    div()
        .id(("line", at))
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
        .map(|this| match line.is_at {
            true => this.bg(theme.select).text_color(theme.text),
            false => this.hover(move |style| style.bg(hover)),
        })
        .on_click(runs(run, StartCommand::ChooseLine { at }))
        .children(marks.then(|| mark(letter(), theme)))
        .children(line.symbol.map(|it| icon(it).in_colour(theme.muted)))
        .child(
            div()
                .min_w_0()
                .truncate()
                // The name of a project stays whole, and of its repositories there is as much as fits.
                .when(marks, |this| this.flex_none())
                .when(line.is_name, |this| {
                    this.font_family(theme.mono.clone())
                        .text_size(theme.small_size)
                })
                .child(line.label.clone()),
        )
        .child(
            div()
                .ml_auto()
                .map(|this| match marks {
                    true => this.flex_shrink(1.).min_w_0(),
                    false => this.flex_none(),
                })
                .pl(px(14.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(theme.small_size)
                .text_color(theme.faint)
                .child(div().min_w_0().truncate().child(line.hint.clone()))
                .children(line.is_chosen.then(|| Icon::Tick.in_colour(theme.text))),
        )
}
