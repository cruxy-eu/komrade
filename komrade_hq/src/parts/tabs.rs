//! The row of tabs over a pane of the main area, and what stands under it while no tab is open.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{
    AnyElement, Div, FontWeight, MouseButton, MouseDownEvent, SharedString, Stateful, canvas, div,
    prelude::*, px,
};
use gpui_component::tooltip::Tooltip;
use komrade_hq_inbox::AgentView;
use komrade_hq_shell::{
    Area, Loading, MenuAt, NewSession, PaneView, ShellCommand, TABS_HEIGHT, Tab, TabCommand,
    TabView, TabsView,
};
use komrade_hq_theme::bits::{HEAD_HEIGHT, icon_button, once};
use komrade_hq_theme::{Icon, Theme};
use komrade_kernel::SessionId;

use super::agent::{agent_icon, says};
use super::drag::Hand;
use super::factories::OnShell;

const WIDEST_TAB: f32 = 220.;

/// Between two things in the row.
const GAP: f32 = 3.;

/// The state places the panes under a row of this height.
const _: () = assert!(HEAD_HEIGHT == TABS_HEIGHT as f32);

/// How many characters a short name has at most: that of an agent, of a shell and of Changes.
const SHORT_NAME: usize = 8;

/// How much of the room that is missing a tab with a longer name gives, next to one with a short name: all of it, down
/// to the width at which a few characters are left.
const LONG_NAMES_GIVE: f32 = 1e9;
const NARROWEST_LONG_TAB: f32 = 90.;

/// The keys go to the first nine tabs of the pane I am in by their place.
const TABS_WITH_A_KEY: usize = 9;

/// What stands in the row next to the tabs.
#[derive(Default)]
pub(crate) struct Beside {
    /// At its left: how the list comes back, while that is hidden.
    pub before: Option<AnyElement>,
    /// After the tabs, in the room that they leave: what is about to leave.
    pub leaves: Option<Div>,
    /// At its right: how the files come back, while those are hidden.
    pub after: Option<AnyElement>,
    /// The menu of the "+" after the tabs, while it is open.
    pub new_tab: Option<AnyElement>,
    /// The menu of the session in front, while it is open.
    pub session_menu: Option<AnyElement>,
}

/// The agent of each session, and what it asks of me. A session with neither is not here.
pub(crate) type Agents = BTreeMap<SessionId, AgentView>;

/// Next to what is about to leave the tabs give way before it does, until this much of them is left.
const TABS_GIVE: f32 = 1e9;
const TABS_KEEP: f32 = 60.;

/// The tabs of one pane.
#[derive(Clone, Copy)]
pub(crate) struct RowOfTabs<'a> {
    pub view: &'a TabsView<'a>,
    pub pane: &'a PaneView<'a>,
    pub agents: &'a Agents,
    pub keys_in: Area,
}

/// The `row` of tabs. The pane that I am in is underlined while the keys are in the main area.
pub(crate) fn tabs(
    row: RowOfTabs<'_>,
    beside: Beside,
    hand: &Rc<Hand>,
    theme: &Theme,
    run: &OnShell,
) -> Div {
    let RowOfTabs {
        view,
        pane,
        agents,
        keys_in,
    } = row;
    let has_the_keys = pane.is_mine && keys_in == Area::Main;
    let underline = match has_the_keys {
        true => theme.accent,
        false => theme.line,
    };
    let tabs = pane.tabs.iter().enumerate();
    let dragged = view.dragged.map(|it| it.tab);
    let id = pane.id;
    let tabs = tabs.map(|(at, shown)| {
        let is_dragged = dragged == Some(shown.tab);
        let agent = agent_of(shown.tab, agents);
        let place = Place {
            at: at + 1,
            is_in_my_pane: pane.is_mine,
            is_dragged,
        };
        tab(place, *shown, agent, hand, theme, run)
    });
    let tabs: Vec<_> = match beside.leaves {
        None => tabs.map(IntoElement::into_any_element).collect(),
        // Tabs for which there is no room are cut then, and what is about to leave stays in the window with its "Undo".
        Some(_) => {
            let row = div().min_w(px(TABS_KEEP)).flex_shrink(TABS_GIVE);
            let row = row.overflow_hidden().flex().items_center();
            vec![row.gap(px(GAP)).children(tabs).into_any_element()]
        }
    };
    let rest = beside.leaves.unwrap_or_else(|| div().flex_1());
    div()
        .relative()
        .h(px(HEAD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(GAP))
        .pl(px(if beside.before.is_some() { 0. } else { 10. }))
        .pr(px(10.))
        .border_b_1()
        .border_color(underline)
        // The line is twice as thick while the keys are here, and the tabs stay where they are.
        .when(has_the_keys, |row| {
            let second = div().absolute().left_0().right_0().bottom_0().h(px(1.));
            row.child(second.bg(underline))
        })
        .children(beside.before)
        .children(tabs)
        .children(view.is_of_a_workspace().then(|| {
            let run = Rc::clone(run);
            let button = icon_button("new-tab", Icon::Plus, "New tab  ⌘T", theme)
                .on_click(move |_, window, cx| run(ShellCommand::OpenNewTabIn(id), window, cx));
            holding(button, beside.new_tab).debug_selector(|| "new tab".to_owned())
        }))
        .child(rest.h_full().when(!pane.is_mine, |rest| {
            let run = Rc::clone(run);
            rest.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                run(ShellCommand::Tabs(TabCommand::EnterPane(id)), window, cx);
            })
        }))
        .children(session_in_front(pane).map(|(session, name)| {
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

/// `button`, with the menu that drops from it.
fn holding(button: Stateful<Div>, menu: Option<AnyElement>) -> Div {
    div().relative().flex_none().child(button).children(menu)
}

fn session_in_front<'a>(pane: &PaneView<'a>) -> Option<(&'a SessionId, &'a str)> {
    let mut tabs = pane.tabs.iter();
    let front = tabs.find(|it| it.in_front)?;
    match front.tab {
        Tab::Session(session) => Some((session, front.name)),
        Tab::Changes => None,
    }
}

/// The agent of the session that `tab` shows, when it has one.
pub(super) fn agent_of(tab: &Tab, agents: &Agents) -> Option<AgentView> {
    match tab {
        Tab::Session(session) => agents.get(session).copied(),
        Tab::Changes => None,
    }
}

/// Where a tab is.
struct Place {
    /// Its place in its row, counted from one.
    at: usize,
    is_in_my_pane: bool,
    is_dragged: bool,
}

/// The tab at `place`, with the button that closes it while it is in front or the mouse is on it.
fn tab(
    place: Place,
    shown: TabView<'_>,
    agent: Option<AgentView>,
    hand: &Rc<Hand>,
    theme: &Theme,
    run: &OnShell,
) -> Stateful<Div> {
    let TabView {
        tab,
        name,
        in_front,
    } = shown;
    let Place {
        at: place,
        is_in_my_pane,
        is_dragged,
    } = place;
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
    let (colour, hovered, behind) = match (in_front, is_in_my_pane) {
        (true, true) => (theme.text, theme.text, Some(theme.select)),
        (true, false) => (theme.text_2, theme.text, Some(theme.raised)),
        (false, _) => (theme.muted, theme.text, None),
    };
    let icon = match tab {
        Tab::Session(_) => agent_icon(agent, behind.unwrap_or(theme.panel), theme),
        Tab::Changes => div()
            .size(px(18.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(Icon::File.in_colour(colour).size(px(14.))),
    };
    let key = (is_in_my_pane && place <= TABS_WITH_A_KEY).then(|| format!("⌘{place}"));
    let hint: Vec<String> = agent.map(says).into_iter().chain(key).collect();
    let group = SharedString::from(format!("tab {place}"));
    let cross = div()
        .id("close")
        .flex_none()
        .cursor_pointer()
        .map(|cross| match in_front {
            true => cross.mr(px(-4.)),
            // It lies over the end of the name while the mouse is there: the name has the room, and no tab moves.
            false => cross
                .absolute()
                .right(px(7.))
                .rounded(px(4.))
                .bg(theme.bg)
                .invisible()
                .group_hover(group.clone(), |cross| cross.visible()),
        })
        .tooltip(|window, cx| Tooltip::new("Close the tab  ⌘W").build(window, cx))
        // The tab is not dragged by it.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            close(window, cx);
        })
        .child(Icon::Cross.in_colour(theme.muted).size(px(13.)));
    let (grabbed, drawn, clicked) = (Rc::clone(hand), Rc::clone(hand), Rc::clone(hand));
    let (grabs, is) = (tab.clone(), tab.clone());
    let place_of_it = canvas(
        move |bounds, _, _| drawn.tab_is_at(is, bounds),
        |_, (), _, _| {},
    );
    let mut shown = div().id(("tab", place));
    // In a narrow pane the long names give all the room that is missing, and a short one is cut only when they have no
    // more to give.
    let is_short = name.chars().count() <= SHORT_NAME;
    shown.style().flex_shrink = Some(if is_short { 1. } else { LONG_NAMES_GIVE });
    shown
        .group(group)
        // A press on it does not move the window.
        .occlude()
        .relative()
        .h(px(30.))
        .min_w(px(if is_short { 0. } else { NARROWEST_LONG_TAB }))
        .max_w(px(WIDEST_TAB))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(11.))
        .rounded(px(7.))
        .text_color(colour)
        .hover(move |it| it.text_color(hovered))
        .when_some(behind, |it, behind| it.bg(behind))
        .when(!hint.is_empty(), |it| {
            let hint = hint.join("  ");
            it.tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
        })
        .when(is_dragged, |it| it.opacity(0.35))
        .on_mouse_down(MouseButton::Left, move |press, window, _| {
            if !window.default_prevented() {
                grabbed.grab_the_tab(grabs.clone(), press.position);
            }
        })
        .on_click(move |_, window, cx| {
            if !clicked.has_dragged() {
                go(window, cx);
            }
        })
        .when_some(menu, |it, menu| {
            it.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                // The keys stay where they are until the state moves them.
                window.prevent_default();
                cx.stop_propagation();
                menu(event, window, cx);
            })
        })
        .child(place_of_it.absolute().inset_0())
        .child(icon)
        .child(div().min_w_0().truncate().child(name.to_owned()))
        .child(cross)
}

/// What the main area says while no tab is open, with a button for each thing that can be opened in the workspace.
pub(crate) fn no_tab(view: &TabsView<'_>, theme: &Theme, run: &OnShell) -> Div {
    let (line, under) = match view.open {
        Some(_) if view.loading == Loading::Quietly => return div().flex_1(),
        Some(_) if view.loading == Loading::Aloud => ("Loading the tabs…".to_owned(), None),
        None => ("No workspace is selected".to_owned(), None),
        Some(open) => {
            let under = match view.without_a_tab.is_empty() {
                true => "It has no session yet.",
                false => "A click on a session at the left opens it.",
            };
            (format!("No tab is open in {}", open.name), Some(under))
        }
    };
    let sessions = [
        (
            "start Claude",
            Icon::Claude,
            "Claude",
            TabCommand::Start(NewSession::Claude),
        ),
        (
            "start a shell",
            Icon::Session,
            "Plain shell",
            TabCommand::Start(NewSession::Shell),
        ),
    ];
    let sessions = sessions.into_iter().filter(|_| view.can_start_a_session);
    let changes = view.has_changes().then_some((
        "open Changes",
        Icon::File,
        "Changes",
        TabCommand::GoTo(Tab::Changes),
    ));
    let buttons = sessions.chain(changes);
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
