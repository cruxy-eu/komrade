//! komrade HQ: the desktop app that shows what my sessions changed.
//!
//! `docs/specs/domains/hq.md` describes the app. What it decides is in `komrade_hq_state`, and this crate is the
//! shell around that state: it draws what the state shows with `gpui` and `gpui-component`, hands it the keys and
//! the clicks, and runs the tasks that follow review on the daemon's control plane.
//!
//! | Module | Holds |
//! |---|---|
//! | [`follow`] | The tasks that follow the live stream of review and send its operations. |
//! | [`words`] | What the window says in words. |
//! | `theme` | Every colour of the mockup as a named token, on macOS. |
//! | `window`, `parts`, `icons` | The window, on macOS. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it opens a window, and reaches the daemon's Unix socket on a Tokio runtime
//! of its own thread. [`words`] is sans-IO.

pub mod follow;
pub mod words;

#[cfg(target_os = "macos")]
mod icons;
#[cfg(target_os = "macos")]
mod parts;
#[cfg(target_os = "macos")]
pub mod theme;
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

    use crate::follow::{self, FollowConfiguration, FollowError};
    use crate::window::{Feed, HqWindow};
    use crate::{icons, theme};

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
        start(source, |_, cx| cx.activate(true))
    }

    /// Opens the window over `source`, draws it into the image file `into` once its inbox had time to arrive,
    /// and quits.
    ///
    /// # Errors
    ///
    /// [`FollowError::Unavailable`] when the tasks that reach the daemon cannot start. No window opens then.
    #[cfg(feature = "screenshot")]
    pub fn draw(source: Source, into: std::path::PathBuf) -> exn::Result<(), FollowError> {
        start(source, move |window, cx| draw_and_quit(window, into, cx))
    }

    /// Runs the app with one window over `source`, and does `then` with that window once it is open.
    fn start(
        source: Source,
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
                match open(feed, cx) {
                    Some(window) => then(window, cx),
                    None => cx.quit(),
                }
            });
        Ok(())
    }

    fn open(feed: Feed, cx: &mut App) -> Option<WindowHandle<Root>> {
        let bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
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

    /// Draws `window` into the image file `into` after [`SETTLES_IN`], whether a display shows it or not, and quits.
    #[cfg(feature = "screenshot")]
    fn draw_and_quit(window: WindowHandle<Root>, into: std::path::PathBuf, cx: &mut App) {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(SETTLES_IN).await;
            // Through the handle of any window, which leaves the root free for the drawing to read.
            let drawn = cx.update_window(window.into(), |_, window, cx| {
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
