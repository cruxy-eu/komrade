//! The row of tabs over the main area, and what stands under it while no tab is open.

use std::rc::Rc;

use gpui::{AnyElement, Div, FontWeight, SharedString, Stateful, div, prelude::*, px};
use gpui_component::tooltip::Tooltip;
use komrade_hq_shell::{Area, OpenWorkspace, ShellCommand, Tab, TabCommand, TabView, TabsView};
use komrade_hq_theme::bits::HEAD_HEIGHT;
use komrade_hq_theme::{Icon, Theme};

use super::factories::OnShell;

const WIDEST_TAB: f32 = 220.;

/// The keys go to the first nine tabs by their place.
const TABS_WITH_A_KEY: usize = 9;

/// What stands in the row next to the tabs.
#[derive(Default)]
pub(crate) struct Beside {
    /// At its left: how the list comes back, while that is hidden.
    pub before: Option<AnyElement>,
    /// At its right: how the files come back, while those are hidden.
    pub after: Option<AnyElement>,
}

/// The tabs of the open workspace, underlined while the keys are in the main area.
pub(crate) fn tabs(
    view: &TabsView<'_>,
    keys_in: Area,
    beside: Beside,
    theme: &Theme,
    run: &OnShell,
) -> Div {
    let underline = match keys_in {
        Area::Main => theme.accent,
        Area::List => theme.line,
    };
    let tabs = view.tabs.iter().enumerate();
    div()
        .relative()
        .h(px(HEAD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(3.))
        .pl(px(if beside.before.is_some() { 0. } else { 10. }))
        .pr(px(10.))
        .border_b_1()
        .border_color(underline)
        // The line is twice as thick while the keys are here, and the tabs stay where they are.
        .when(keys_in == Area::Main, |row| {
            let second = div().absolute().left_0().right_0().bottom_0().h(px(1.));
            row.child(second.bg(underline))
        })
        .children(beside.before)
        .children(tabs.map(|(at, shown)| tab(at + 1, *shown, theme, run)))
        .child(div().flex_1())
        .children(beside.after)
}

/// The tab at `place`, counted from one, with the button that closes it while it is in front or the mouse is on it.
fn tab(place: usize, shown: TabView<'_>, theme: &Theme, run: &OnShell) -> Stateful<Div> {
    let TabView {
        tab,
        name,
        in_front,
    } = shown;
    let icon = match tab {
        Tab::Session(_) => Icon::Session,
        Tab::Changes => Icon::File,
    };
    let does = |command: TabCommand| {
        let run = Rc::clone(run);
        move |window: &mut gpui::Window, cx: &mut gpui::App| {
            run(ShellCommand::Tabs(command.clone()), window, cx);
        }
    };
    let (go, close) = (
        does(TabCommand::GoTo(tab.clone())),
        does(TabCommand::Close(tab.clone())),
    );
    let (colour, hovered) = match in_front {
        true => (theme.text, theme.text),
        false => (theme.muted, theme.text),
    };
    let group = SharedString::from(format!("tab {place}"));
    let cross = div()
        .id("close")
        .flex_none()
        .mr(px(-4.))
        .cursor_pointer()
        .when(!in_front, |cross| {
            cross
                .invisible()
                .group_hover(group.clone(), |cross| cross.visible())
        })
        .tooltip(|window, cx| Tooltip::new("Close the tab  ⌘W").build(window, cx))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            close(window, cx);
        })
        .child(Icon::Cross.in_colour(theme.muted).size(px(13.)));
    div()
        .id(("tab", place))
        .group(group)
        // A press on it does not move the window.
        .occlude()
        .h(px(30.))
        .min_w_0()
        .max_w(px(WIDEST_TAB))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(11.))
        .rounded(px(7.))
        .text_color(colour)
        .hover(move |it| it.text_color(hovered))
        .when(in_front, |it| it.bg(theme.select))
        .when(place <= TABS_WITH_A_KEY, |it| {
            it.tooltip(move |window, cx| Tooltip::new(format!("⌘{place}")).build(window, cx))
        })
        .on_click(move |_, window, cx| go(window, cx))
        .child(
            div()
                .size(px(18.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(icon.in_colour(colour).size(px(14.))),
        )
        .child(div().min_w_0().truncate().child(name.to_owned()))
        .child(cross)
}

/// What the main area says while no tab is open in `open`, with the button that opens Changes when there are any.
pub(crate) fn no_tab(open: Option<&OpenWorkspace>, theme: &Theme, run: &OnShell) -> Div {
    let (line, under) = match open {
        None => ("No workspace is selected".to_owned(), None),
        Some(open) => {
            let under = match open.sessions.is_empty() {
                true => "It has no session yet.",
                false => "Its sessions run on.",
            };
            (format!("No tab is open in {}", open.name), Some(under))
        }
    };
    let has_changes = open.is_some_and(|open| open.has_changes);
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .px(px(24.))
        .text_color(theme.muted)
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text)
                .child(line),
        )
        .children(under)
        .children(has_changes.then(|| {
            let run = Rc::clone(run);
            let (select, text) = (theme.select, theme.text);
            div()
                .id("open Changes")
                .mt(px(16.))
                .h(px(34.))
                .px(px(13.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(8.))
                .cursor_pointer()
                .bg(theme.raised)
                .text_color(theme.text_2)
                .hover(move |it| it.bg(select).text_color(text))
                .on_click(move |_, window, cx| {
                    let changes = TabCommand::GoTo(Tab::Changes);
                    run(ShellCommand::Tabs(changes), window, cx);
                })
                .child(Icon::File.in_colour(theme.text_2))
                .child("Changes")
        }))
}
