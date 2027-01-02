//! Dragging in the main area: a tab, and the line between two panes.
//!
//! The mouse goes anywhere while I hold it down, so its moves are heard from the whole window. What they do is up to the
//! state, which hears where the mouse is and where the tabs are drawn.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    Bounds, BoxShadow, CursorStyle, DispatchPhase, Div, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Stateful, black, canvas, div, point, prelude::*, px,
};
use komrade_hq_shell::{
    Direction, DragCommand, DraggedTab, LandsAt, LineView, PanePlace, Pointer, RowId, ShellCommand,
    Tab, TabPlace,
};
use komrade_hq_theme::{Icon, Theme};

#[cfg(test)]
use komrade_hq_shell::TabsView;

use super::agent::agent_icon;
use super::factories::OnShell;
use super::tabs::{Agents, agent_of};

/// How far the mouse goes before a press on a tab is no click any more.
const DRAGS_FROM: f64 = 6.;

/// How far beside a line the mouse still has it. The cells of a terminal begin right there, and most of each stays theirs.
const BESIDE_A_LINE: f32 = 2.;

/// What the mouse holds in the main area, and where the tabs were drawn last.
#[derive(Default)]
pub(crate) struct Hand {
    held: RefCell<Option<Held>>,
    /// Whether the last press became a drag. Letting go of it over the same tab is no click.
    dragged: Cell<bool>,
    tabs: RefCell<Vec<(Tab, Bounds<Pixels>)>>,
    /// The workspace that those are of.
    row: RefCell<Option<RowId>>,
}

struct Held {
    what: Grip,
    from: Point<Pixels>,
    drags: bool,
}

#[derive(Clone)]
enum Grip {
    /// A tab of the workspace at `row`: another one may have the same.
    Tab {
        row: RowId,
        tab: Tab,
    },
    Line(LineView),
}

impl Hand {
    pub(super) fn grab_the_tab(&self, tab: Tab, from: Point<Pixels>) {
        if let Some(row) = self.row.borrow().clone() {
            self.grab(Grip::Tab { row, tab }, from);
        }
    }

    fn grab(&self, what: Grip, from: Point<Pixels>) {
        let drags = false;
        self.dragged.set(drags);
        *self.held.borrow_mut() = Some(Held { what, from, drags });
    }

    /// Lets go of what is held, and says whether that was being dragged.
    pub(crate) fn let_go(&self) -> bool {
        self.held.take().is_some_and(|held| held.drags)
    }

    pub(super) fn has_dragged(&self) -> bool {
        self.dragged.get()
    }

    fn holds(&self, line: &LineView) -> bool {
        let held = self.held.borrow();
        held.as_ref()
            .is_some_and(|held| matches!(&held.what, Grip::Line(it) if it.id == line.id))
    }

    /// The window is drawn anew, with the tabs of the workspace at `row`, and each tab says where.
    pub(crate) fn draws_the_tabs_of(&self, row: Option<&RowId>) {
        self.tabs.borrow_mut().clear();
        *self.row.borrow_mut() = row.cloned();
    }

    pub(super) fn tab_is_at(&self, tab: Tab, bounds: Bounds<Pixels>) {
        self.tabs.borrow_mut().push((tab, bounds));
    }

    /// Where the tab called `name` was drawn last.
    #[cfg(test)]
    pub(crate) fn bounds_of(&self, name: &str, view: &TabsView<'_>) -> Bounds<Pixels> {
        let mut shown = view.panes.iter().flat_map(|pane| &pane.tabs);
        let tab = shown.find(|it| it.name == name).expect("there is one").tab;
        let tabs = self.tabs.borrow();
        let mut drawn = tabs.iter();
        drawn.find(|(it, _)| it == tab).expect("it is drawn").1
    }

    /// What a move to `to` does with what is held, in a main area that begins at `left`.
    fn moves(&self, to: Point<Pixels>, left: Pixels) -> Option<DragCommand> {
        let mut held = self.held.borrow_mut();
        let held = held.as_mut()?;
        let is_a_tab = matches!(held.what, Grip::Tab { .. });
        if is_a_tab && !held.drags && (to - held.from).magnitude() < DRAGS_FROM {
            return None;
        }
        held.drags = true;
        self.dragged.set(true);
        // A part of a point is none, and no window is as wide as `i32::MAX` points.
        let at = Pointer {
            x: f32::from(to.x - left).floor() as i32,
            y: f32::from(to.y).floor() as i32,
        };
        Some(match &held.what {
            Grip::Line(line) => DragCommand::Line { line: line.id, at },
            Grip::Tab { row, tab } => {
                let tabs = self.tabs.borrow();
                let tabs = tabs.iter().map(|(tab, bounds)| TabPlace {
                    tab: tab.clone(),
                    left: f32::from(bounds.left() - left) as u32,
                    width: f32::from(bounds.size.width) as u32,
                });
                DragCommand::Tab {
                    row: row.clone(),
                    tab: tab.clone(),
                    at,
                    tabs: tabs.collect(),
                }
            }
        })
    }
}

/// Hears what the mouse does while `hand` holds something, wherever it is, in a main area that begins at `left`.
pub(crate) fn follow_the_mouse(
    hand: &Rc<Hand>,
    left: f32,
    run: &OnShell,
) -> impl IntoElement + use<> {
    let (hand, run) = (Rc::clone(hand), Rc::clone(run));
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let cursor = hand
                .held
                .borrow()
                .as_ref()
                .and_then(|held| match &held.what {
                    Grip::Line(line) => Some(cursor_of(line)),
                    Grip::Tab { .. } => None,
                });
            if let Some(cursor) = cursor {
                window.set_window_cursor_style(cursor);
            }
            let (moved, runs) = (Rc::clone(&hand), Rc::clone(&run));
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                // The button came up where the window did not hear of it.
                if event.pressed_button != Some(MouseButton::Left) {
                    if moved.let_go() {
                        runs(ShellCommand::Drag(DragCommand::LetGo), window, cx);
                    }
                    return;
                }
                if let Some(command) = moved.moves(event.position, px(left)) {
                    // Nothing under the mouse hears of a move that is not about it.
                    cx.stop_propagation();
                    runs(ShellCommand::Drag(command), window, cx);
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                // With ⌃ down the left button comes up as the right one.
                let is_it = matches!(event.button, MouseButton::Left | MouseButton::Right);
                if phase == DispatchPhase::Capture && is_it && hand.let_go() {
                    run(ShellCommand::Drag(DragCommand::Drop), window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

fn cursor_of(line: &LineView) -> CursorStyle {
    match line.direction {
        Direction::Across => CursorStyle::ResizeLeftRight,
        Direction::Down => CursorStyle::ResizeUpDown,
    }
}

fn at(place: PanePlace) -> Div {
    div()
        .absolute()
        .left(px(place.left as f32))
        .top(px(place.top as f32))
        .w(px(place.width as f32))
        .h(px(place.height as f32))
}

/// The line between two panes, which takes the mouse a little beside it too.
pub(crate) fn line(
    line: &LineView,
    hand: &Rc<Hand>,
    theme: &Theme,
    run: &OnShell,
) -> Stateful<Div> {
    let is_held = hand.holds(line);
    let (hand, run, line) = (Rc::clone(hand), Rc::clone(run), *line);
    let accent = theme.accent;
    let drawn = div()
        .size_full()
        .bg(if is_held { accent } else { theme.line })
        .group_hover("line", move |it| it.bg(accent));
    let place = line.place;
    let (beside, above) = match line.direction {
        Direction::Across => (BESIDE_A_LINE, 0.),
        Direction::Down => (0., BESIDE_A_LINE),
    };
    div()
        .id(("line", line.id.as_u64()))
        .group("line")
        .absolute()
        .left(px(place.left as f32 - beside))
        .top(px(place.top as f32 - above))
        .w(px(place.width as f32 + beside * 2.))
        .h(px(place.height as f32 + above * 2.))
        .px(px(beside))
        .py(px(above))
        .debug_selector(|| "line".to_owned())
        // The panes under it do not hear of the press, and at the top the window does not move.
        .occlude()
        .cursor(cursor_of(&line))
        .on_mouse_down(MouseButton::Left, move |press, window, cx| {
            // The keys stay where they are.
            window.prevent_default();
            if press.click_count == 2 {
                run(ShellCommand::Drag(DragCommand::Halve(line.id)), window, cx);
            } else {
                hand.grab(Grip::Line(line), press.position);
            }
        })
        .child(drawn)
}

/// The tab that I drag, next to the mouse, and where it lands.
pub(crate) fn dragged(tab: &DraggedTab<'_>, agents: &Agents, theme: &Theme) -> Div {
    let lands = tab.lands_at.map(|lands| match lands {
        LandsAt::Line(place) => at(place).rounded(px(1.)).bg(theme.accent),
        LandsAt::Room(place) => at(place).p(px(6.)).child(
            div()
                .size_full()
                .rounded(px(9.))
                .bg(theme.accent_soft)
                .border(px(1.5))
                .border_color(theme.accent),
        ),
    });
    let next_to_the_mouse = point(px(tab.at.x as f32 + 10.), px(tab.at.y as f32 + 8.));
    // The icon of an agent is a little smaller, in a box of its own, as it is in the list.
    let icon = match tab.tab {
        Tab::Session(_) => {
            agent_icon(agent_of(tab.tab, agents), theme.select, theme).into_any_element()
        }
        Tab::Changes => Icon::File
            .in_colour(theme.text)
            .size(px(16.))
            .into_any_element(),
    };
    // Its border is around it, and takes nothing of its height. A blur is half as wide here as CSS writes it.
    let border = BoxShadow::new(px(0.), px(0.), theme.line_2).spread_radius(px(1.));
    let shadow = BoxShadow::new(px(0.), px(10.), black().opacity(0.55)).blur_radius(px(13.));
    let ghost = div()
        .absolute()
        .left(next_to_the_mouse.x)
        .top(next_to_the_mouse.y)
        .h(px(30.))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .rounded(px(7.))
        .bg(theme.select)
        .shadow(vec![shadow, border])
        .whitespace_nowrap()
        .child(icon)
        .child(tab.name.to_owned());
    div().absolute().size_0().children(lands).child(ghost)
}
