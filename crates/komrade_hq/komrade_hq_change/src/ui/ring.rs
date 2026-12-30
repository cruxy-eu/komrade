//! The ring of the stamps, as it is drawn over the window and hears the mouse there.
//!
//! From the press that opens it on it takes every move, press and scroll, also before it is drawn.

use std::f32::consts::FRAC_PI_8;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, App, Bounds, Div, Hsla, IsZero, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, ScrollEvent, SharedString, Svg,
    Window, anchored, canvas, deferred, div, ease_in_out, point, prelude::*, px,
};
use komrade_hq_theme::Theme;
use komrade_hq_theme::icons::Icon;

use super::Run;
use super::diff::Mouse;
use super::stamps::{asks, colour_of};
use crate::ring::{
    BAND, Button, CIRCLE, Choice, DRAWN_AFTER, InRow, Opens, ROW_BELOW, ROW_HEIGHT, Ring,
    RingInput, WORD_FROM, WORD_HEIGHT, Way, WindowPoint,
};
use crate::stamps::Asks;
use crate::state::{ChangeCommand, RingOn};
use crate::words;

/// How long it takes to open.
const OPENS_IN: Duration = Duration::from_millis(100);

const ICON: f32 = 15.;
const LETTER: f32 = 10.;
const WORD_CORNERS: f32 = 7.;
const ROW_CORNERS: f32 = 8.;
/// The room at each end of a word.
const WORD_ROOM: f32 = 8.;
/// The width of an edge.
const EDGE: f32 = 1.;
/// How thick the lit bit of the circle is.
const LIT: f32 = 3.;
/// How much of its colour is behind the chosen one.
const BEHIND: f32 = 0.22;
/// How much is seen of what cannot be done yet.
const FAINT: f32 = 0.45;
/// How many straight lines an eighth of a circle is drawn with.
const LINES: u8 = 12;

/// What a press of the right button on the code or on a row of the list does, `on` saying what is at a position in the window: the ring opens, and is
/// drawn when the button is down for long enough. In a window that is behind another one it does nothing.
pub(super) fn opens(
    mouse: &Rc<Mouse>,
    theme: &Theme,
    run: &Run,
    on: impl Fn(Point<Pixels>) -> RingOn + 'static,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let mouse = Rc::clone(mouse);
    let run = Rc::clone(run);
    let theme = theme.clone();
    move |event, window, cx| {
        cx.stop_propagation();
        // The system says of the left button alone that it brings the window to the front. The window counts as active only
        // once such a press is dealt with.
        if event.first_mouse || !window.is_window_active() {
            return;
        }
        let key = mouse.next_ring();
        let size = window.viewport_size();
        let opens = Opens {
            key,
            pressed: spot(event.position),
            window: spot(point(size.width, size.height)),
            longest_word: longest_word(&theme, window),
        };
        let on = on(event.position);
        run(ChangeCommand::OpenRing { on, opens }, window, cx);
        let run = Rc::clone(&run);
        let drawn = window.spawn(cx, async move |cx| {
            cx.background_executor().timer(DRAWN_AFTER).await;
            // The window may be gone.
            let _ = cx.update(|window, cx| {
                run(ChangeCommand::Ring(RingInput::Drawn { key }), window, cx);
            });
        });
        drawn.detach();
    }
}

/// What letting go of the right button over the code or the list does. The ring hears it itself once a frame has it, and this is for a
/// button that is up before that.
pub(super) fn let_go(run: &Run) -> impl Fn(&MouseUpEvent, &mut Window, &mut App) + 'static {
    let run = Rc::clone(run);
    move |event, window, cx| {
        let at = spot(event.position);
        run(ChangeCommand::Ring(RingInput::Released { at }), window, cx);
    }
}

fn spot(at: Point<Pixels>) -> WindowPoint {
    WindowPoint::new(
        f32::from(at.x).round() as i32,
        f32::from(at.y).round() as i32,
    )
}

/// How wide the widest word of a way is, with the room around it.
fn longest_word(theme: &Theme, window: &Window) -> i32 {
    let mut style = window.text_style();
    style.font_family = theme.sans.clone();
    let width = |way: Way| {
        let (_, word) = words::kind(Some(way.stamp()));
        let run = style.to_run(word.len());
        let line = window
            .text_system()
            .shape_line(word.into(), theme.small_size, &[run], None);
        f32::from(line.width)
    };
    let widest = Way::ALL.into_iter().map(width).fold(0., f32::max);
    (widest + 2. * (WORD_ROOM + EDGE)).ceil() as i32
}

/// `ring` over the whole window: nothing under it hears the mouse, and it is seen once it is drawn.
pub(super) fn over_the_window(ring: Ring, theme: &Theme, run: &Run) -> AnyElement {
    let Opens { key, window, .. } = ring.opened();
    let seen = ring.is_drawn().then(|| {
        let opening = gpui::Animation::new(OPENS_IN).with_easing(ease_in_out);
        drawn(&ring, theme).with_animation(("ring", key), opening, |it, passed| it.opacity(passed))
    });
    let over = div()
        .occlude()
        .w(px(window.x as f32))
        .h(px(window.y as f32))
        .child(hears_the_mouse(ring, run))
        .children(seen);
    let over = anchored()
        .position(point(px(0.), px(0.)))
        .snap_to_window()
        .child(over);
    deferred(over).with_priority(1).into_any_element()
}

/// Takes what the mouse does anywhere, also outside the window, before anything else hears it.
fn hears_the_mouse(ring: Ring, run: &Run) -> impl IntoElement + use<> {
    let run = Rc::clone(run);
    let tells = move |input: RingInput, window: &mut Window, cx: &mut App| {
        run(ChangeCommand::Ring(input), window, cx);
    };
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let told = tells.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if !phase.capture() {
                    return;
                }
                window.prevent_default();
                cx.stop_propagation();
                // The ring closes when the window leaves the front, so no press on it brings that there.
                let at = spot(event.position);
                told(RingInput::Clicked { at }, window, cx);
            });
            let told = tells.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if !phase.capture() {
                    return;
                }
                let to = spot(event.position);
                // Which one is down is not asked: one with Control is another one for the system.
                let button = match event.pressed_button {
                    Some(_) => Button::Down,
                    None => Button::Up,
                };
                let was_let_go = ring.is_held() && button == Button::Up;
                if was_let_go || ring.changes_at(to) {
                    told(RingInput::Moved { to, button }, window, cx);
                }
            });
            let told = tells.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                let is_its = matches!(event.button, MouseButton::Left | MouseButton::Right);
                if phase.capture() && ring.is_held() && is_its {
                    let at = spot(event.position);
                    told(RingInput::Released { at }, window, cx);
                }
            });
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                // Fingers that only rest on a trackpad scroll by nothing.
                let by = event.delta.pixel_delta(window.line_height());
                if phase.capture() && !(by.x.is_zero() && by.y.is_zero()) {
                    cx.stop_propagation();
                    tells(RingInput::Close, window, cx);
                }
            });
        },
    )
    .absolute()
    .size_full()
}

/// All that is seen of `ring`.
fn drawn(ring: &Ring, theme: &Theme) -> Div {
    let middle = at(ring.middle());
    let way = match ring.chosen() {
        Some(Choice::Way(way)) => Some(way),
        Some(Choice::InRow(_)) | None => None,
    };
    let pointed_at = match ring.chosen() {
        Some(Choice::InRow(it)) => Some(it),
        Some(Choice::Way(_)) | None => None,
    };
    div()
        .absolute()
        .inset_0()
        .font_family(theme.sans.clone())
        .children(band(middle, theme))
        .children(way.map(|way| {
            let behind = of_a_way(way, theme).opacity(BEHIND);
            eighth(middle, way, (BAND.0 + EDGE, BAND.1 - EDGE), behind)
        }))
        .children(Way::ALL.map(|it| on_the_band(it, way == Some(it), middle, theme)))
        .children(
            ring.has_the_circle()
                .then(|| circle(at(ring.pressed()), way, theme)),
        )
        .child(row(pointed_at, middle, theme))
        .children(way.map(|way| word_of_a_way(way, middle, theme)))
        .children(pointed_at.map(|it| word_in_the_row(it, middle, theme)))
}

fn at(spot: WindowPoint) -> Point<Pixels> {
    point(px(spot.x as f32), px(spot.y as f32))
}

/// A box around `middle` that reaches `x` to either side of it, and `y` up and down.
fn around(middle: Point<Pixels>, x: f32, y: f32) -> Div {
    div()
        .absolute()
        .left(middle.x - px(x))
        .top(middle.y - px(y))
        .w(px(2. * x))
        .h(px(2. * y))
}

/// A thin circle that reaches `radius` from `middle`.
fn thin_circle(middle: Point<Pixels>, radius: f32, colour: Hsla) -> Div {
    let circle = around(middle, radius, radius).rounded_full();
    circle.border(px(EDGE)).border_color(colour)
}

fn band(middle: Point<Pixels>, theme: &Theme) -> [Div; 3] {
    let (inner, outer) = BAND;
    [
        around(middle, outer, outer)
            .debug_selector(|| "ring".to_owned())
            .rounded_full()
            .border(px(outer - inner))
            .border_color(theme.on_top),
        thin_circle(middle, outer, theme.line_2),
        thin_circle(middle, inner + EDGE, theme.line_2),
    ]
}

/// The eighth of a band around `middle` that is on `way`, from its inner edge to its outer one, in `colour`.
fn eighth(
    middle: Point<Pixels>,
    way: Way,
    (inner, outer): (f32, f32),
    colour: Hsla,
) -> impl IntoElement + use<> {
    let (across, down) = way.direction();
    let towards = down.atan2(across);
    let on_an_edge = move |bounds: Bounds<Pixels>, radius: f32, step: u8| {
        let part = f32::from(step) / f32::from(LINES);
        let angle = towards + FRAC_PI_8 * (2. * part - 1.);
        let from_the_middle = point(px(radius * angle.cos()), px(radius * angle.sin()));
        bounds.origin + middle + from_the_middle
    };
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let mut path = PathBuilder::fill();
            path.move_to(on_an_edge(bounds, outer, 0));
            for step in 1..=LINES {
                path.line_to(on_an_edge(bounds, outer, step));
            }
            for step in (0..=LINES).rev() {
                path.line_to(on_an_edge(bounds, inner, step));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, colour);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The icon and the letter of `way`, in its colour when it is chosen.
fn on_the_band(way: Way, is_chosen: bool, middle: Point<Pixels>, theme: &Theme) -> Div {
    let (letter, _) = words::kind(Some(way.stamp()));
    let (across, down) = way.direction();
    let far = f32::midpoint(BAND.0, BAND.1);
    let there = middle + point(px(across * far), px(down * far));
    let half = (BAND.1 - BAND.0) / 2.;
    let (icon, small) = match is_chosen {
        true => (of_a_way(way, theme), of_a_way(way, theme)),
        false => (theme.text_2, theme.muted),
    };
    around(there, half, half)
        .debug_selector(move || format!("way:{letter}"))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(sized(icon_of(way), icon))
        .child(key(letter, small))
}

fn sized(icon: Icon, colour: Hsla) -> Svg {
    icon.in_colour(colour).size(px(ICON))
}

fn key(letter: &'static str, colour: Hsla) -> Div {
    div()
        .text_size(px(LETTER))
        .line_height(px(LETTER + 2.))
        .text_color(colour)
        .child(letter)
}

/// The circle where I pressed, with a bit of it lit on the side of `way`.
fn circle(pressed: Point<Pixels>, way: Option<Way>, theme: &Theme) -> Div {
    let lit = way.map(|way| {
        let colour = of_a_way(way, theme);
        eighth(pressed, way, (CIRCLE - LIT, CIRCLE), colour)
    });
    let circle = thin_circle(pressed, CIRCLE, theme.faint);
    div()
        .absolute()
        .inset_0()
        .child(circle.debug_selector(|| "ring-circle".to_owned()))
        .children(lit)
}

/// The row of four under the ring, with the one that I point at in its colour.
fn row(pointed_at: Option<InRow>, middle: Point<Pixels>, theme: &Theme) -> Div {
    let in_the_middle = middle + point(px(0.), px(ROW_BELOW));
    let each = InRow::ALL.map(|it| {
        let (letter, _) = words::in_the_row(it);
        let (icon, small) = match (pointed_at == Some(it), it) {
            (true, it) => (of_the_row(it, theme), of_the_row(it, theme)),
            // It is not built.
            (false, InRow::Voice) => (theme.text_2.opacity(FAINT), theme.muted.opacity(FAINT)),
            (false, InRow::ProveIt | InRow::TakeOff | InRow::MyWords) => {
                (theme.text_2, theme.muted)
            }
        };
        div()
            .debug_selector(move || format!("in-the-row:{letter}"))
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .child(sized(icon_in_the_row(it), icon))
            .child(key(letter, small))
    });
    around(in_the_middle, BAND.1, ROW_HEIGHT / 2.)
        .flex()
        .rounded(px(ROW_CORNERS))
        .border(px(EDGE))
        .border_color(theme.line_2)
        .bg(theme.on_top)
        .shadow_lg()
        .children(each)
}

/// The word of `way`, beside the ring: its near end is the same way from the middle.
fn word_of_a_way(way: Way, middle: Point<Pixels>, theme: &Theme) -> Div {
    let (_, said) = words::kind(Some(way.stamp()));
    let (across, down) = way.direction();
    let near = middle + point(px(across * WORD_FROM), px(down * WORD_FROM));
    // A word above or under the ring is next to it with its lower or its upper edge, and any other with an end.
    let (x, up) = match way {
        Way::Up => (Ends::Around, WORD_HEIGHT),
        Way::Down => (Ends::Around, 0.),
        Way::UpRight | Way::Right | Way::DownRight => (Ends::After, WORD_HEIGHT / 2.),
        Way::DownLeft | Way::Left | Way::UpLeft => (Ends::Before, WORD_HEIGHT / 2.),
    };
    placed(near - point(px(0.), px(up)), x).child(word(said, of_a_way(way, theme), theme))
}

/// The word of `it`, between the ring and the row, over what I point at.
fn word_in_the_row(it: InRow, middle: Point<Pixels>, theme: &Theme) -> Div {
    let (_, said) = words::in_the_row(it);
    let before = InRow::ALL.into_iter().take_while(|other| *other != it);
    let each = 2. * BAND.1 / InRow::ALL.len() as f32;
    let across = each * (before.count() as f32 + 0.5) - BAND.1;
    let colour = of_the_row(it, theme);
    placed(middle + point(px(across), px(WORD_FROM)), Ends::Around).child(word(said, colour, theme))
}

/// Where a word is from a place.
#[derive(Clone, Copy)]
enum Ends {
    Before,
    Around,
    After,
}

/// What holds a word at `at`, which is the upper edge of it.
fn placed(at: Point<Pixels>, ends: Ends) -> Div {
    let zero = div().absolute().top(at.y).left(at.x).w_0().flex();
    match ends {
        Ends::Before => zero.justify_end(),
        Ends::Around => zero.justify_center(),
        Ends::After => zero.justify_start(),
    }
}

fn word(said: &'static str, colour: Hsla, theme: &Theme) -> Div {
    div()
        .debug_selector(|| "ring-word".to_owned())
        .flex_none()
        .h(px(WORD_HEIGHT))
        .px(px(WORD_ROOM))
        .flex()
        .items_center()
        .whitespace_nowrap()
        .rounded(px(WORD_CORNERS))
        .border(px(EDGE))
        .border_color(theme.line_2)
        .bg(theme.on_top)
        .text_size(theme.small_size)
        .text_color(colour)
        .child(SharedString::new_static(said))
}

fn of_a_way(way: Way, theme: &Theme) -> Hsla {
    colour_of(asks(Some(way.stamp())), theme)
}

fn of_the_row(it: InRow, theme: &Theme) -> Hsla {
    match it {
        InRow::ProveIt => colour_of(Asks::Answer, theme),
        InRow::MyWords => colour_of(Asks::MyWords, theme),
        InRow::TakeOff => theme.text,
        InRow::Voice => theme.muted,
    }
}

fn icon_of(way: Way) -> Icon {
    match way {
        Way::Up => Icon::Question,
        Way::UpRight => Icon::Test,
        Way::Right => Icon::Keep,
        Way::DownRight => Icon::Rename,
        Way::Down => Icon::Bad,
        Way::DownLeft => Icon::Overdone,
        Way::Left => Icon::Delete,
        Way::UpLeft => Icon::Move,
    }
}

fn icon_in_the_row(it: InRow) -> Icon {
    match it {
        InRow::ProveIt => Icon::ProveIt,
        InRow::TakeOff => Icon::TakeOff,
        InRow::MyWords => Icon::MyWords,
        InRow::Voice => Icon::Voice,
    }
}
