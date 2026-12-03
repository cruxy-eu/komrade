//! komrade HQ: the desktop app that shows what my sessions changed.
//!
//! `docs/specs/domains/hq.md` describes the app. Each feature of it is a crate of its own that holds its state
//! and its view: `komrade_hq_inbox` and `komrade_hq_change`. What they share is in `komrade_hq_shell`, and their
//! look in `komrade_hq_theme`.
//! This crate is their composition root: it holds the features side by side and routes what one says happened to
//! the others, opens the window that draws their views, hands the state the keys and the clicks, and runs the
//! tasks that follow review on the daemon's control plane.
//!
//! | Module | Holds |
//! |---|---|
//! | [`hq`] | The app as one state: the shell and every feature, and the one place that routes their events. |
//! | [`follow`] | The tasks that follow the live stream of review and send its operations. |
//! | `window`, `parts` | The window, its title bar and its hints, on macOS. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it opens a window, and reaches the daemon's Unix socket on a Tokio runtime
//! of its own thread. [`hq`] is sans-IO.

pub mod follow;
pub mod hq;

#[cfg(target_os = "macos")]
mod parts;
#[cfg(target_os = "macos")]
mod window;

#[cfg(all(target_os = "macos", feature = "screenshot"))]
pub use app::draw;
#[cfg(target_os = "macos")]
pub use app::{Source, run};

#[cfg(target_os = "macos")]
mod app {
    use gpui::{
        App, AppContext, Bounds, WindowBounds, WindowHandle, WindowOptions, point, px, size,
    };
    use gpui_component::{Root, TitleBar};

    use komrade_hq_theme::{icons, theme};

    use crate::follow::{self, FollowConfiguration, FollowError};
    use crate::window::{Feed, HqWindow};

    /// Where the window gets its inbox from.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Source {
        /// The review of the daemon that this configuration reaches.
        Daemon(FollowConfiguration),
        /// The inbox that the state holds itself, with no daemon.
        Fixtures,
    }

    /// The size the window opens at: the one of the mockup.
    const WIDTH: f32 = 1440.;
    const HEIGHT: f32 = 860.;

    /// The smallest the window gets.
    const SMALLEST_WIDTH: f32 = 720.;
    const SMALLEST_HEIGHT: f32 = 400.;

    /// How long a window that is drawn into an image waits for its inbox first.
    #[cfg(feature = "screenshot")]
    const SETTLES_IN: std::time::Duration = std::time::Duration::from_secs(2);

    /// Opens the window over `source`, and returns when the app quits.
    ///
    /// # Errors
    ///
    /// [`FollowError::Unavailable`] when the tasks that reach the daemon cannot start. No window opens then.
    pub fn run(source: Source) -> exn::Result<(), FollowError> {
        start(source, (WIDTH, HEIGHT), |_, cx| cx.activate(true))
    }

    /// Opens the window over `source`, at `size` when there is one, lays its diff out in `style` when there is one
    /// and presses `keys` once its inbox had time to arrive, draws the window into the image file `into`, and
    /// quits. A window is never larger than its display, so a style is how a narrow one shows two columns.
    ///
    /// # Errors
    ///
    /// [`FollowError::Unavailable`] when the tasks that reach the daemon cannot start. No window opens then.
    #[cfg(feature = "screenshot")]
    pub fn draw(
        source: Source,
        size: Option<(f32, f32)>,
        style: Option<komrade_hq_change::DiffStyle>,
        keys: Vec<gpui::Keystroke>,
        into: std::path::PathBuf,
    ) -> exn::Result<(), FollowError> {
        start(
            source,
            size.unwrap_or((WIDTH, HEIGHT)),
            move |window, cx| draw_and_quit(window, style, keys, into, cx),
        )
    }

    /// Runs the app with one window of `size` over `source`, and does `then` with that window once it is open.
    fn start(
        source: Source,
        size: (f32, f32),
        then: impl FnOnce(WindowHandle<Root>, &mut App) + 'static,
    ) -> exn::Result<(), FollowError> {
        let feed = match source {
            Source::Fixtures => Feed::Fixtures,
            Source::Daemon(configuration) => {
                let socket = configuration.socket.clone();
                let (effects, inputs) = follow::start(configuration)?;
                Feed::Review {
                    socket,
                    effects,
                    inputs,
                }
            }
        };
        gpui_platform::application()
            .with_assets(icons::Assets)
            .run(move |cx: &mut App| {
                gpui_component::init(cx);
                theme::init(cx);
                cx.on_window_closed(|cx, _| cx.quit()).detach();
                match open(feed, size, cx) {
                    Some(window) => then(window, cx),
                    None => cx.quit(),
                }
            });
        Ok(())
    }

    fn open(feed: Feed, (width, height): (f32, f32), cx: &mut App) -> Option<WindowHandle<Root>> {
        let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
        let mut options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(SMALLEST_WIDTH), px(SMALLEST_HEIGHT))),
            ..TitleBar::window_options()
        };
        if let Some(titlebar) = &mut options.titlebar {
            titlebar.title = Some("komrade HQ".into());
            titlebar.traffic_light_position = Some(point(px(14.), px(12.)));
        }
        let opened = cx.open_window(options, |window, cx| {
            let view = cx.new(|cx| HqWindow::new(feed, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        });
        opened
            .inspect_err(|error| {
                tracing::error!("the window of komrade HQ did not open: {error:#}")
            })
            .ok()
    }

    /// After [`SETTLES_IN`], lays the diff of `window` out in `style` when there is one, presses `keys` in it, draws
    /// it into the image file `into`, whether a display shows it or not, and quits.
    #[cfg(feature = "screenshot")]
    fn draw_and_quit(
        window: WindowHandle<Root>,
        style: Option<komrade_hq_change::DiffStyle>,
        keys: Vec<gpui::Keystroke>,
        into: std::path::PathBuf,
        cx: &mut App,
    ) {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(SETTLES_IN).await;
            if let Some(style) = style {
                let laid_out = window.update(cx, |root, window, cx| {
                    if let Ok(hq) = root.view().clone().downcast::<HqWindow>() {
                        let lay_out =
                            crate::hq::Command::Change(komrade_hq_change::ChangeCommand::LayOut {
                                style,
                            });
                        hq.update(cx, |hq, cx| hq.command(lay_out, window, cx));
                    }
                });
                if let Err(error) = laid_out {
                    tracing::error!("the window is gone: {error:#}");
                }
            }
            // Through the handle of any window, which leaves the root free for the drawing to read.
            let window = gpui::AnyWindowHandle::from(window);
            // One update for each key: what a key sets off is done when its update ends, and the frame after it
            // says where the next key goes.
            for key in keys {
                let pressed = cx.update_window(window, |_, window, cx| {
                    window.draw(cx).clear(cx);
                    window.dispatch_keystroke(key, cx);
                });
                if let Err(error) = pressed {
                    tracing::error!("the window is gone: {error:#}");
                }
            }
            let drawn = cx.update_window(window, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.render_to_image()
            });
            match drawn {
                Ok(Ok(image)) => match image.save(&into) {
                    Ok(()) => tracing::info!("the window is drawn into {}", into.display()),
                    Err(error) => tracing::error!("the image was not written: {error}"),
                },
                Ok(Err(error)) => tracing::error!("the window was not drawn: {error:#}"),
                Err(error) => tracing::error!("the window is gone: {error:#}"),
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    }
}
