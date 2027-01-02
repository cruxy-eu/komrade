//! komrade HQ: the desktop app that shows what my sessions changed.
//!
//! `docs/specs/domains/hq.md` describes the app. Each feature of it is a crate of its own that holds its state
//! and its view: `komrade_hq_inbox`, `komrade_hq_change`, `komrade_hq_terminal`, `komrade_hq_start` and
//! `komrade_hq_mail`. What they share is in `komrade_hq_shell`, and their look in `komrade_hq_theme`.
//! This crate is their composition root: it holds the features side by side and routes what one says happened to
//! the others, opens the window that draws their views, hands the state the keys and the clicks, and runs the
//! tasks that follow review on the daemon's control plane.
//!
//! | Module | Holds |
//! |---|---|
//! | [`hq`] | The app as one state: the shell and every feature, and the one place that routes their events. |
//! | [`factories`] | The switch of factories: which factory the list is about. |
//! | [`follow`] | The tasks that follow the live streams of the daemon and send its operations. |
//! | `attached` | One of those tasks for each terminal that the window is attached to. |
//! | `starting` | What those tasks ask of the daemon for the dialog that starts work. |
//! | [`only_window`] | The lock and the socket by which a start finds the window that is open, and brings it to the front. |
//! | [`second_start`] | What a start comes to when a window is open for the same daemon already. |
//! | [`settings`] | The settings of the app, as it keeps them in `hq.toml`. |
//! | [`fronts`] | What I left in front in each workspace, as the app keeps it. |
//! | [`recent`] | The workspaces that I opened last, as the app keeps them. |
//! | [`typed`] | The names of a key on a keyboard that has the characters elsewhere. |
//! | `window`, `parts` | The window, its title bar, its tabs, the command palette and the list of every key, on macOS. |
//! | `native_key` | What macOS knows of a pressed key and gpui does not say. |
//! | `menu_bar` | The menus of the app in the menu bar of macOS. |
//! | `draw` | The window drawn into an image with nothing on the screen, on macOS, behind the feature `screenshot`. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it opens a window, and reaches the daemon's Unix socket on a Tokio runtime
//! of its own thread. [`factories`], [`fronts`], [`hq`], [`recent`], [`second_start`], [`settings`],
//! [`typed`] and `unread` are sans-IO.

mod attached;
#[cfg(all(target_os = "macos", feature = "screenshot"))]
mod draw;
pub mod factories;
pub mod follow;
pub mod fronts;
pub mod hq;
pub mod only_window;
pub mod recent;
pub mod second_start;
pub mod settings;
mod starting;
pub mod typed;
pub mod undoing;
mod unread;

#[cfg(target_os = "macos")]
mod menu_bar;
#[cfg(target_os = "macos")]
mod native_key;
#[cfg(target_os = "macos")]
mod native_motion;
#[cfg(target_os = "macos")]
mod parts;
#[cfg(target_os = "macos")]
mod sides;
#[cfg(target_os = "macos")]
mod window;

#[cfg(target_os = "macos")]
pub use app::{Source, run};
#[cfg(all(target_os = "macos", feature = "screenshot"))]
pub use draw::{Before, Drag, DrawError, RingDrawn, draw};
#[cfg(target_os = "macos")]
pub use window::KeptIn;

#[cfg(target_os = "macos")]
mod app {
    use futures::StreamExt;
    use futures::channel::mpsc;
    use gpui::{
        App, AppContext, Bounds, WindowBounds, WindowHandle, WindowOptions, point, px, size,
    };
    use gpui_component::{Root, TitleBar};

    use komrade_hq_theme::{icons, theme};

    use crate::follow::{self, FollowConfiguration, FollowError};
    use komrade_hq_change::fixtures::{RestoringScene, SendingScene};

    use crate::hq::fixtures::{Adopting, Creating, Ending, QuestionsScene, TerminalScene};
    use crate::menu_bar;
    use crate::native_motion;
    use crate::only_window::OnlyWindow;
    use crate::parts::top::LIGHTS;
    use crate::window::{Feed, HqWindow, KeptIn};

    /// Where the window gets its inbox from.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Source {
        /// The review of the daemon that this configuration reaches.
        Daemon(FollowConfiguration),
        /// The inbox that the state holds itself, with no daemon.
        Fixtures,
        /// The same, with the change of its first row as large as a pull request gets: how the window is held to
        /// one.
        LargeFixtures,
        /// The inbox that the state holds itself, on a machine with no project.
        FixturesWithoutProject,
        /// The inbox that the state holds itself, with this as what comes of adopting a worktree.
        FixturesAdopting(Adopting),
        /// The inbox that the state holds itself, with this as what comes of ending a workspace.
        FixturesEnding(Ending),
        /// The inbox that the state holds itself, with this as what comes of creating a workspace.
        FixturesCreating(Creating),
        /// The inbox that the state holds itself, with this as what each session shows.
        FixturesTerminal(TerminalScene),
        /// The inbox that the state holds itself, with three sessions in the workspace that is selected first.
        FixturesOfThreeSessions,
        /// The inbox that the state holds itself, with this as what agents ask me.
        FixturesQuestions(QuestionsScene),
        /// The inbox that the state holds itself, where this comes of sending what I wrote on the code.
        FixturesSending(SendingScene),
        /// The inbox that the state holds itself, where this comes of putting back what I took off.
        FixturesRestoring(RestoringScene),
    }

    /// The size the window opens at: the one of the mockup.
    pub(crate) const WIDTH: f32 = 1440.;
    pub(crate) const HEIGHT: f32 = 860.;

    /// The smallest the window gets.
    const SMALLEST_WIDTH: f32 = 720.;
    const SMALLEST_HEIGHT: f32 = 400.;

    /// Opens the window over `source`, with what it keeps in `kept`, and returns when the app quits. As the
    /// `only` window it comes to the front whenever another start asks for it.
    ///
    /// # Errors
    ///
    /// [`FollowError::Unavailable`] when the tasks that reach the daemon cannot start. No window opens then.
    pub fn run(
        source: Source,
        kept: KeptIn,
        only: Option<OnlyWindow>,
    ) -> exn::Result<(), FollowError> {
        let feed = feed(source)?;
        gpui_platform::application()
            .with_assets(icons::Assets)
            .run(move |cx: &mut App| {
                gpui_component::init(cx);
                theme::init(cx);
                cx.set_reduce_motion(native_motion::is_reduced());
                menu_bar::install(cx);
                cx.on_window_closed(|cx, _| cx.quit()).detach();
                match open(feed, kept, cx) {
                    Some(window) => {
                        cx.activate(true);
                        if let Some(only) = only {
                            come_to_the_front(window, only, cx);
                        }
                    }
                    None => cx.quit(),
                }
            });
        Ok(())
    }

    /// Brings `window` to the front for each other start that asks the `only` one for it.
    fn come_to_the_front(window: WindowHandle<Root>, only: OnlyWindow, cx: &mut App) {
        let (asks, mut asked) = mpsc::unbounded();
        let hears = only.hear(move |one| {
            // The app is quitting when nobody is there to take it, and then there is no answer.
            let _ = asks.unbounded_send(one);
        });
        if let Err(error) = hears {
            tracing::warn!("another komrade HQ can open next to this one: {error}");
            return;
        }
        cx.spawn(async move |cx| {
            while let Some(one) = asked.next().await {
                let shown = window.update(cx, |_, window, cx| {
                    cx.activate(true);
                    window.activate_window();
                });
                if shown.is_ok() {
                    one.is_shown();
                }
            }
        })
        .detach();
    }

    /// What brings a window over `source` its inbox. For a daemon, it starts the tasks that reach it.
    pub(crate) fn feed(source: Source) -> exn::Result<Feed, FollowError> {
        match source {
            Source::Fixtures => Ok(Feed::Fixtures),
            Source::LargeFixtures => Ok(Feed::LargeFixtures),
            Source::FixturesWithoutProject => Ok(Feed::FixturesWithoutProject),
            Source::FixturesAdopting(adopting) => Ok(Feed::FixturesAdopting(adopting)),
            Source::FixturesEnding(ending) => Ok(Feed::FixturesEnding(ending)),
            Source::FixturesCreating(creating) => Ok(Feed::FixturesCreating(creating)),
            Source::FixturesTerminal(scene) => Ok(Feed::FixturesTerminal(scene)),
            Source::FixturesOfThreeSessions => Ok(Feed::FixturesOfThreeSessions),
            Source::FixturesQuestions(scene) => Ok(Feed::FixturesQuestions(scene)),
            Source::FixturesSending(scene) => Ok(Feed::FixturesSending(scene)),
            Source::FixturesRestoring(scene) => Ok(Feed::FixturesRestoring(scene)),
            Source::Daemon(configuration) => {
                let socket = configuration.socket.clone();
                let (effects, inputs) = follow::start(configuration)?;
                Ok(Feed::Review {
                    socket,
                    effects,
                    inputs,
                })
            }
        }
    }

    fn open(feed: Feed, kept: KeptIn, cx: &mut App) -> Option<WindowHandle<Root>> {
        let bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
        let mut options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(SMALLEST_WIDTH), px(SMALLEST_HEIGHT))),
            ..TitleBar::window_options()
        };
        if let Some(titlebar) = &mut options.titlebar {
            titlebar.title = Some("komrade HQ".into());
            let (left, top) = LIGHTS;
            titlebar.traffic_light_position = Some(point(px(left), px(top)));
        }
        let opened = cx.open_window(options, |window, cx| {
            let view = cx.new(|cx| {
                // The setting of the system changes in another app, so I come back to the window after it.
                cx.observe_window_activation(window, |_, _, cx| {
                    cx.set_reduce_motion(native_motion::is_reduced());
                })
                .detach();
                HqWindow::new(feed, kept, window, cx)
            });
            cx.new(|cx| Root::new(view, window, cx))
        });
        opened
            .inspect_err(|error| {
                tracing::error!("the window of komrade HQ did not open: {error:#}")
            })
            .ok()
    }
}
