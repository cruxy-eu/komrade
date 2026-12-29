//! The window drawn into an image, with nothing on the screen: how the window is compared with the mockup.
//!
//! No window is opened. The app runs on the platform that gpui has for its tests, whose windows are values in
//! memory: nothing is shown, nothing takes the keys, and the Dock holds no icon. Two parts are the real ones, so
//! that the image is what a window would show: the text is shaped by the system, and each frame is rendered through
//! Metal, into a texture and never onto a display.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use exn::{Exn, ResultExt};
use gpui::{
    AnyWindowHandle, AppContext, HeadlessAppContext, InputEvent, Keystroke, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, point, px, size,
};
use gpui_component::Root;
use komrade_hq_theme::{icons, theme};

use crate::Source;
use crate::app::{HEIGHT, WIDTH, feed};
use crate::hq::Command;
use crate::window::{Feed, HqWindow, KeptIn};

/// How long a window that follows a daemon waits for what the daemon says before it is drawn: for its inbox, and
/// for the change of the row that the keys selected.
const SETTLES_IN: Duration = Duration::from_secs(2);

/// Longer than a tile is selected before its terminal is attached to.
const ATTACHES_IN: Duration = Duration::from_secs(1);

/// How long the questions stand there before a key is pressed at them. Those that answer rest for a while after a question
/// came, and the ones of the fixtures came just now.
const ANSWERS_IN: Duration = Duration::from_secs(1);

/// Longer than the button is down before the ring is drawn, and than that takes to open.
const RING_OPENS_IN: Duration = Duration::from_millis(300);

/// Why the window was not drawn into an image.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DrawError {
    /// The tasks that reach the daemon did not start.
    #[error("the app cannot reach out to a daemon on this system")]
    Unreachable,
    /// The system gave no renderer, or the window did not open or take what was asked of it.
    #[error("the window was not drawn")]
    NotDrawn,
    #[error("the image was not written to {}", .into.display())]
    NotWritten { into: PathBuf },
}

/// From where to where the mouse goes with its button down, in points from the top left of the window.
pub type Drag = ((f32, f32), (f32, f32));

/// The ring of the stamps, opened with the right button at the start of its [`Drag`] and with the mouse at the end of that.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RingDrawn {
    /// The button is still down.
    Held(Drag),
    /// A short press left it open.
    LeftOpen(Drag),
}

/// What is done with the window before it is drawn, in this order.
#[derive(Debug, Default)]
pub struct Before {
    /// Run as a click would.
    pub commands: Vec<Command>,
    pub keys: Vec<Keystroke>,
    /// Run after the keys, as a scroll or a drag over the code would.
    pub then: Vec<Command>,
    /// Pressed after that.
    pub then_keys: Vec<Keystroke>,
    /// The window is drawn halfway it.
    pub drag: Option<Drag>,
    /// The window is drawn with it.
    pub ring: Option<RingDrawn>,
}

/// Draws the window over `source` into the image file `into`, at `size` when there is one, after what comes `before`.
/// Nothing shows on the screen. The window starts on the settings as they start, and keeps none.
///
/// # Errors
///
/// A [`DrawError`] when the tasks that reach the daemon cannot start, when the window cannot be drawn, and when the
/// image cannot be written.
pub fn draw(
    source: Source,
    size_in_points: Option<(f32, f32)>,
    before: Before,
    into: PathBuf,
) -> exn::Result<(), DrawError> {
    let Before {
        commands,
        keys,
        then,
        then_keys,
        drag,
        ring,
    } = before;
    let feed = feed(source).or_raise(|| DrawError::Unreachable)?;
    let follows_a_daemon = matches!(feed, Feed::Review { .. });
    // The platform is asked for its text system alone: it opens no window and starts no application.
    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(
        text_system,
        Arc::new(icons::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        theme::init(cx);
    });

    let (width, height) = size_in_points.unwrap_or((WIDTH, HEIGHT));
    let mut opened = None;
    let window = cx
        .open_window(size(px(width), px(height)), |window, cx| {
            let view = cx.new(|cx| HqWindow::new(feed, KeptIn::Nowhere, window, cx));
            opened = Some(view.clone());
            cx.new(|cx| Root::new(view, window, cx))
        })
        .map_err(not_drawn)?;
    let window = AnyWindowHandle::from(window);
    let hq = opened.ok_or_else(|| Exn::from(DrawError::NotDrawn))?;

    if follows_a_daemon {
        // What the daemon says arrives from another thread, and this one takes it in when it looks.
        std::thread::sleep(SETTLES_IN);
    }
    cx.run_until_parked();
    // The first frame says how much room there is, and what is shown may follow from it.
    cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .map_err(not_drawn)?;
    cx.run_until_parked();
    attach(&mut cx, follows_a_daemon);

    for command in commands {
        cx.update_window(window, |_, window, cx| {
            hq.update(cx, |hq, cx| hq.command(command, window, cx));
        })
        .map_err(not_drawn)?;
    }
    // One update for each key: what a key sets off is done when its update ends, and the frame after it says
    // where the next key goes.
    let pressed_a_key = !keys.is_empty();
    let press = |cx: &mut HeadlessAppContext, keys: Vec<Keystroke>| {
        for key in keys {
            if cx.update(|cx| hq.read(cx).is_at_the_questions()) {
                std::thread::sleep(ANSWERS_IN);
            }
            cx.update_window(window, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.dispatch_keystroke(key, cx);
            })
            .map_err(not_drawn)?;
            cx.run_until_parked();
        }
        Ok::<(), Exn<DrawError>>(())
    };
    press(&mut cx, keys)?;
    if follows_a_daemon && pressed_a_key {
        // A key may have brought the selection to another row, and what the daemon says of the change of that row
        // arrives from another thread, as its inbox did.
        std::thread::sleep(SETTLES_IN);
        cx.run_until_parked();
    }
    attach(&mut cx, follows_a_daemon);
    for command in then {
        cx.update_window(window, |_, window, cx| {
            hq.update(cx, |hq, cx| hq.command(command, window, cx));
        })
        .map_err(not_drawn)?;
    }
    press(&mut cx, then_keys)?;
    if let Some(((x, y), (to_x, to_y))) = drag {
        let (from, to) = (point(px(x), px(y)), point(px(to_x), px(to_y)));
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position: from,
            click_count: 1,
            ..MouseDownEvent::default()
        };
        let moves = MouseMoveEvent {
            position: to,
            pressed_button: Some(MouseButton::Left),
            ..MouseMoveEvent::default()
        };
        send(
            &mut cx,
            window,
            [down.to_platform_input(), moves.to_platform_input()],
        )?;
    }
    if let Some(ring) = ring {
        let (RingDrawn::Held(((x, y), to)) | RingDrawn::LeftOpen(((x, y), to))) = ring;
        let (button, from) = (MouseButton::Right, point(px(x), px(y)));
        let down = MouseDownEvent {
            button,
            position: from,
            click_count: 1,
            ..MouseDownEvent::default()
        };
        let up = MouseUpEvent {
            button,
            position: from,
            click_count: 1,
            ..MouseUpEvent::default()
        };
        let (up, pressed_button) = match ring {
            RingDrawn::Held(_) => (None, Some(button)),
            RingDrawn::LeftOpen(_) => (Some(up.to_platform_input()), None),
        };
        let moves = MouseMoveEvent {
            position: point(px(to.0), px(to.1)),
            pressed_button,
            ..MouseMoveEvent::default()
        };
        // It opens in a window that has the keys alone.
        cx.update_window(window, |_, window, _| window.activate_window())
            .map_err(not_drawn)?;
        cx.run_until_parked();
        let events = std::iter::once(down.to_platform_input());
        let events = events.chain(up).chain([moves.to_platform_input()]);
        send(&mut cx, window, events)?;
        // It opens a moment after the button went down, and then is there a moment later.
        for _ in 0..2 {
            cx.advance_clock(RING_OPENS_IN);
            cx.run_until_parked();
            cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
                .map_err(not_drawn)?;
        }
    }
    cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .map_err(not_drawn)?;
    let image = cx.capture_screenshot(window).map_err(not_drawn)?;
    image
        .save(&into)
        .or_raise(|| DrawError::NotWritten { into: into.clone() })?;
    tracing::info!("the window is drawn into {}", into.display());
    Ok(())
}

/// Has `window` hear each of `events`, over what it shows by then.
fn send(
    cx: &mut HeadlessAppContext,
    window: AnyWindowHandle,
    events: impl IntoIterator<Item = PlatformInput>,
) -> exn::Result<(), DrawError> {
    for event in events {
        cx.update_window(window, |_, window, cx| {
            window.draw(cx).clear(cx);
            window.dispatch_event(event, cx);
        })
        .map_err(not_drawn)?;
        cx.run_until_parked();
    }
    Ok(())
}

/// Lets the time pass after which the window attaches to the terminal in front, and has that drawn.
fn attach(cx: &mut HeadlessAppContext, follows_a_daemon: bool) {
    cx.advance_clock(ATTACHES_IN);
    cx.run_until_parked();
    if follows_a_daemon {
        std::thread::sleep(SETTLES_IN);
        cx.run_until_parked();
    }
}

/// What gpui says went wrong is no error that can be carried along, so it is logged where it happened.
fn not_drawn(error: impl std::fmt::Display) -> Exn<DrawError> {
    tracing::error!("the window was not drawn: {error:#}");
    Exn::from(DrawError::NotDrawn)
}
