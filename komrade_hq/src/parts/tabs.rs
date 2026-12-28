//! The row of tabs over the main area, and what stands under it while no tab is open.

use std::rc::Rc;

use gpui::{
    AnyElement, Div, FontWeight, MouseButton, MouseDownEvent, SharedString, Stateful, div,
    prelude::*, px,
};
use gpui_component::tooltip::Tooltip;
use komrade_hq_shell::{Area, MenuAt, Page, ShellCommand, Tab, TabCommand, TabView, TabsView};
use komrade_hq_theme::bits::{HEAD_HEIGHT, icon_button, once};
use komrade_hq_theme::{Icon, Theme};
use komrade_kernel::SessionId;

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
    /// The menu of the "+" after the tabs, while it is open.
    pub new_tab: Option<AnyElement>,
    /// The menu of the session in front, while it is open.
    pub session_menu: Option<AnyElement>,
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
        .children(view.is_of_a_workspace().then(|| {
            let run = Rc::clone(run);
            let button = icon_button("new-tab", Icon::Plus, "New tab  ⌘T", theme)
                .on_click(move |_, window, cx| run(NEW_TAB, window, cx));
            holding(button, beside.new_tab)
        }))
        .child(div().flex_1())
        .children(session_in_front(view).map(|(session, name)| {
            let (run, session) = (Rc::clone(run), session.clone());
            let says = format!("Menu of {name}");
            let button = icon_button("session-menu-button", Icon::More, says, theme);
            let button = button.on_click(move |_, window, cx| {
                let (session, at) = (session.clone(), MenuAt::Button);
                run(ShellCommand::OpenSessionMenu { session, at }, window, cx);
            });
            holding(button, beside.session_menu)
        }))
        .children(beside.after)
}

const NEW_TAB: ShellCommand = ShellCommand::Open(Page::NEW_TAB);

/// `button`, with the menu that drops from it.
fn holding(button: Stateful<Div>, menu: Option<AnyElement>) -> Div {
    div().relative().flex_none().child(button).children(menu)
}

fn session_in_front<'a>(view: &TabsView<'a>) -> Option<(&'a SessionId, &'a str)> {
    let mut tabs = view.tabs.iter();
    let front = tabs.find(|it| it.in_front)?;
    match front.tab {
        Tab::Session(session) => Some((session, front.name)),
        Tab::Changes => None,
    }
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
    let menu = match tab {
        Tab::Session(session) => {
            let (run, session) = (Rc::clone(run), session.clone());
            Some(
                move |event: &MouseDownEvent, window: &mut gpui::Window, cx: &mut gpui::App| {
                    let at = MenuAt::Pointer {
                        x: f32::from(event.position.x) as i32,
                        y: f32::from(event.position.y) as i32,
                    };
                    let session = session.clone();
                    run(ShellCommand::OpenSessionMenu { session, at }, window, cx);
                },
            )
        }
        Tab::Changes => None,
    };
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
        .when_some(menu, |it, menu| {
            it.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                // The keys stay where they are until the state moves them.
                window.prevent_default();
                cx.stop_propagation();
                menu(event, window, cx);
            })
        })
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

/// What the main area says while no tab is open, with a button for each thing that can be opened in the workspace.
pub(crate) fn no_tab(view: &TabsView<'_>, theme: &Theme, run: &OnShell) -> Div {
    let (line, under) = match view.open {
        None => ("No workspace is selected".to_owned(), None),
        Some(open) => {
            let under = match view.without_a_tab.is_empty() {
                true => "It has no session yet.",
                false => "Its sessions run on.",
            };
            (format!("No tab is open in {}", open.name), Some(under))
        }
    };
    let shell = view.can_start_a_shell.then_some((
        "start a shell",
        Icon::Session,
        "Plain shell",
        TabCommand::StartShell,
    ));
    let changes = view.has_changes().then_some((
        "open Changes",
        Icon::File,
        "Changes",
        TabCommand::GoTo(Tab::Changes),
    ));
    let buttons = shell.into_iter().chain(changes);
    let buttons = buttons.map(|(id, icon, says, command)| {
        let run = Rc::clone(run);
        let (select, text) = (theme.select, theme.text);
        div()
            .id(id)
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
            .debug_selector(|| id.to_owned())
            .on_click(once(move |window, cx| {
                run(ShellCommand::Tabs(command.clone()), window, cx);
            }))
            .child(icon.in_colour(theme.text_2))
            .child(says)
    });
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
        .child(div().mt(px(16.)).flex().gap(px(8.)).children(buttons))
}
