//! The window: it holds the state and the view of every feature, hands the state what happens, and draws what it
//! shows.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use chrono::{FixedOffset, Local, Offset, Utc};
use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{
    App, ClipboardItem, Context, Entity, FocusHandle, Focusable, IntoElement, KeyDownEvent,
    OperatingSystem, Pixels, Render, Subscription, Task, Window, div, font, prelude::*, px,
    relative,
};
use gpui_component::input::{InputEvent, InputState};
use komrade_hq_change::FileTree;
use komrade_hq_change::ui::ChangePane;
use komrade_hq_inbox::ui::{Around, InboxPane};
use komrade_hq_shell::{Focus, ShellCommand, ShownToast, ToastCommand, ToastTone};
use komrade_hq_theme::Theme;
use komrade_hq_theme::toast::{self, Card, CardInput, OnCardInput, Tone};
use komrade_review_client::Timestamp;

use crate::follow::{Arrived, Effects};
use crate::hq::{Command, Effect, Hq, Input, fixtures};
use crate::parts;
use crate::settings::Settings;

/// What the view of a feature runs its commands `C` through.
type Run<C> = Rc<dyn Fn(C, &mut Window, &mut App)>;

/// What brings the window its inbox.
pub(crate) enum Feed {
    /// The tasks that follow review on the daemon that listens on `socket`.
    Review {
        socket: PathBuf,
        effects: Effects,
        inputs: UnboundedReceiver<Arrived>,
    },
    /// The inbox that the state holds itself, with no daemon.
    Fixtures,
    /// The same, with the change of its first row as large as a pull request gets.
    LargeFixtures,
    /// The inbox that the state holds itself, on a machine with no factory.
    FixturesWithoutFactory,
    /// The inbox that the state holds itself, with this as what comes of adopting a worktree.
    FixturesAdopting(fixtures::Adopting),
}

/// Where the window keeps its settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptIn {
    /// In this file, `hq.toml`: read when the window opens, and written when a setting changes.
    File(PathBuf),
    /// Nowhere: the window starts on the defaults, and forgets what changes, as a window that is drawn into an
    /// image does.
    Nowhere,
}

impl KeptIn {
    /// The settings that are kept: the defaults when there are none, or when they cannot be read.
    fn read(&self) -> Settings {
        let KeptIn::File(file) = self else {
            return Settings::default();
        };
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Settings::default();
            }
            Err(error) => {
                tracing::warn!(file = %file.display(), "the settings cannot be read: {error}");
                return Settings::default();
            }
        };
        Settings::read(&text).unwrap_or_else(|error| {
            tracing::warn!(file = %file.display(), "the settings are left as they start: {error:?}");
            Settings::default()
        })
    }

    /// Keeps `settings`, in the place of the ones that were kept.
    fn keep(&self, settings: Settings) {
        let KeptIn::File(file) = self else {
            return;
        };
        let text = match settings.write() {
            Ok(text) => text,
            Err(error) => {
                tracing::warn!("the settings cannot be written: {error:?}");
                return;
            }
        };
        let written = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(file, text));
        if let Err(error) = written {
            tracing::warn!(file = %file.display(), "the settings are not kept: {error}");
        }
    }
}

const MINUTE: Duration = Duration::from_mins(1);

/// The one window of the app.
pub struct HqWindow {
    hq: Hq,
    /// Where its settings are kept.
    kept: KeptIn,
    /// The socket of the daemon whose review the window follows, or none over fixtures.
    socket: Option<PathBuf>,
    /// Where the effects of the state go. A window over fixtures has nobody to ask.
    effects: Option<Effects>,
    /// What comes of adopting a worktree while there is nobody to ask.
    adopting: fixtures::Adopting,
    inbox: InboxPane,
    change: ChangePane,
    focus: FocusHandle,
    /// How many columns of its font the code has room for, as the state was last told.
    columns: Option<u32>,
    /// How wide one column of the font of the code is, at the zoom I chose.
    column: Pixels,
    _subscriptions: Vec<Subscription>,
    _inputs: Option<Task<()>>,
    /// What draws the window again each minute, so that the ages in the list go on.
    _minutes: Task<()>,
    /// What tells the state that time passed, and the moment it waits for.
    wakes: Option<(Timestamp, Task<()>)>,
}

impl HqWindow {
    pub(crate) fn new(
        feed: Feed,
        kept: KeptIn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let inbox = InboxPane::new(window, cx);
        let [search, menu] = inbox.fields();
        let subscriptions = vec![
            cx.subscribe_in(search, window, Self::field_changed),
            cx.subscribe_in(menu, window, Self::field_changed),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.arrive(Input::WindowActivated, Utc::now(), window, cx);
                }
            }),
            cx.observe_window_bounds(window, Self::measure),
        ];
        let mut this = Self {
            hq: Hq::with_settings(kept.read()),
            kept,
            socket: None,
            effects: None,
            adopting: match feed {
                Feed::FixturesAdopting(adopting) => adopting,
                _ => fixtures::Adopting::default(),
            },
            inbox,
            change: ChangePane::new(),
            focus: cx.focus_handle(),
            columns: None,
            column: px(0.),
            _subscriptions: subscriptions,
            _inputs: None,
            _minutes: cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(MINUTE).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            }),
            wakes: None,
        };
        match feed {
            Feed::Fixtures
            | Feed::LargeFixtures
            | Feed::FixturesWithoutFactory
            | Feed::FixturesAdopting(_) => {
                let now = Utc::now();
                let inbox = match feed {
                    Feed::FixturesWithoutFactory => fixtures::snapshot_without_factory_at(now),
                    _ => fixtures::snapshot_at(now),
                };
                this.arrive(Input::Review(inbox), now, window, cx);
                let sessions = Input::Sessions(fixtures::sessions_at(now));
                this.arrive(sessions, now, window, cx);
                let changes = match feed {
                    Feed::LargeFixtures => fixtures::large_changes(),
                    _ => fixtures::changes(),
                };
                for said in changes {
                    this.arrive(said, Utc::now(), window, cx);
                }
            }
            Feed::Review {
                socket,
                effects,
                mut inputs,
            } => {
                this.socket = Some(socket);
                this.effects = Some(effects);
                this._inputs = Some(cx.spawn_in(window, async move |this, cx| {
                    while let Some((input, at)) = inputs.next().await {
                        let taken = this.update_in(cx, |this, window, cx| {
                            this.arrive(input, at, window, cx);
                        });
                        if taken.is_err() {
                            return;
                        }
                    }
                }));
                this.arrive(Input::WindowOpened, Utc::now(), window, cx);
            }
        }
        this.measure(window, cx);
        window.focus(&this.focus, cx);
        this
    }

    /// Tells the state how many columns of its font the code has room for, when that is another number than it
    /// was last told.
    fn measure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = Theme::of(cx);
        let text = cx.text_system();
        let mono = text.resolve_font(&font(theme.mono.clone()));
        let change = self.hq.settings().change;
        let Ok(column) = text.em_advance(mono, theme.code_size * change.zoom.factor()) else {
            return;
        };
        self.column = column;
        let tree = match change.file_tree {
            FileTree::Shown => komrade_hq_change::ui::FILES_WIDTH,
            FileTree::Hidden => 0.,
        };
        let beside = px(komrade_hq_inbox::ui::WIDTH + tree);
        let room = (window.viewport_size().width - beside).max(px(0.));
        // A part of a column shows no character, and a window is nowhere near `u32::MAX` columns wide.
        let columns = (room / column).floor() as u32;
        if self.columns != Some(columns) {
            self.columns = Some(columns);
            self.arrive(Input::CodeResized { columns }, Utc::now(), window, cx);
        }
    }

    /// Takes in an input that comes from outside the features: what the daemon said, what happened to the window, or
    /// what I did with a toast. The tiles in sight stay where they are, and the keys go where the state has them when
    /// it moved them.
    fn arrive(&mut self, input: Input, at: Timestamp, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.hq.focus();
        let in_sight = self.inbox.in_sight(self.hq.view().inbox);
        let effects = self.hq.handle(input, at);
        self.inbox.keep_in_sight(&in_sight, self.hq.view().inbox);
        self.run_effects(effects, at, cx);
        // A click may have put the keys in a field that the state hears of next, so they are left alone otherwise.
        if self.hq.focus() != focus {
            self.inbox.show(self.hq.view().inbox, window, cx);
            self.place_the_keys(window, cx);
        }
        self.wake_in_time(window, cx);
    }

    /// Waits for the moment at which the state has to be told that time passed.
    fn wake_in_time(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.hq.wakes_at();
        if self.wakes.as_ref().map(|(waits_for, _)| *waits_for) == at {
            return;
        }
        self.wakes = at.map(|at| {
            let wait = (at - Utc::now()).to_std().unwrap_or_default();
            let task = cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(wait).await;
                // A window that is gone needs no input. The clock may be a little behind the timer.
                let _ = this.update_in(cx, |this, window, cx| {
                    this.arrive(Input::TimePassed, Utc::now().max(at), window, cx);
                });
            });
            (at, task)
        });
    }

    /// Does what the state asks.
    fn run_effects(&mut self, effects: Vec<Effect>, at: Timestamp, cx: &mut Context<Self>) {
        for effect in effects {
            match effect {
                Effect::Keep(settings) => self.kept.keep(settings),
                Effect::Copy { text } => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                Effect::ShowSelected => self.inbox.show_the_selected(self.hq.view().inbox),
                Effect::AdoptWorktree { row, .. } if self.effects.is_none() => {
                    if let Some(outcome) = self.adopting.outcome() {
                        let effects = self.hq.handle(Input::Adoption { row, outcome }, at);
                        self.run_effects(effects, at, cx);
                    }
                }
                effect => {
                    if let Some(run) = &self.effects {
                        run.run(effect);
                    }
                }
            }
        }
        cx.notify();
    }

    /// Runs a command, and puts the keys, the search field, the list and the files where the state has them.
    pub(crate) fn command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = Utc::now();
        let before = self.inbox.before_a_command(self.hq.view().inbox);
        let effects = self.hq.handle(Input::Command(command), now);
        self.inbox.scroll_after(&before, self.hq.view().inbox);
        self.run_effects(effects, now, cx);
        // The code is as wide as the window is, less the file tree when that is shown, in its font at its zoom.
        self.measure(window, cx);
        let view = self.hq.view();
        self.inbox.show(view.inbox, window, cx);
        self.change.show(view.change);
        self.place_the_keys(window, cx);
        self.wake_in_time(window, cx);
    }

    /// Puts the keys where the state has them.
    fn place_the_keys(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.hq.view();
        let has_the_keys = self.inbox.has_the_keys(window, cx);
        match view.focus {
            Focus::Text | Focus::Menu if has_the_keys != Some(view.focus) => {
                self.inbox.take_the_keys(view.focus, window, cx);
            }
            Focus::Commands if has_the_keys.is_some() || !self.focus.is_focused(window) => {
                window.focus(&self.focus, cx);
            }
            Focus::Text | Focus::Menu | Focus::Commands => {}
        }
    }

    /// Does what the mouse did with a toast. The keys stay where they are.
    fn on_toast(&mut self, id: u64, input: CardInput, window: &mut Window, cx: &mut Context<Self>) {
        let toasts = self.hq.view().toasts.iter();
        let Some(id) = toasts.map(|shown| shown.id).find(|it| it.as_u64() == id) else {
            return;
        };
        let command = match input {
            CardInput::MouseOn => ToastCommand::Hold,
            CardInput::MouseOff => ToastCommand::Release,
            CardInput::Dismiss => ToastCommand::Dismiss,
            CardInput::Press => ToastCommand::Copy,
        };
        let command = Command::Shell(ShellCommand::Toast { id, command });
        self.arrive(Input::Command(command), Utc::now(), window, cx);
    }

    /// Runs the command of `key`, when it has one now. Returns whether it had one.
    fn key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(command) = self.hq.command_for(key) else {
            return false;
        };
        self.command(command, window, cx);
        true
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.unparse(OperatingSystem::Mac);
        if self.key(&key, window, cx) {
            cx.stop_propagation();
        }
    }

    fn field_changed(
        &mut self,
        field: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.hq.view();
        let command = self
            .inbox
            .command_of(field, event, view.inbox, view.focus, cx);
        if let Some(command) = command {
            self.command(Command::Inbox(command), window, cx);
        }
    }

    /// What a click or a key of the view of a feature does: it runs a command of that feature in this window.
    fn run<C: 'static>(as_command: fn(C) -> Command, cx: &mut Context<Self>) -> Run<C> {
        let this = cx.weak_entity();
        Rc::new(move |command, window, cx| {
            // A window that is gone runs no command.
            let _ = this.update(cx, |this, cx| {
                this.command(as_command(command), window, cx);
            });
        })
    }
}

impl Focusable for HqWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The zone of this machine now, in which the window writes a moment.
fn zone() -> FixedOffset {
    Local::now().offset().fix()
}

/// A toast as it is drawn.
fn card(shown: &ShownToast) -> Card {
    let toast = &shown.toast;
    Card {
        id: shown.id.as_u64(),
        tone: match toast.tone {
            ToastTone::Failed => Tone::Failed,
            ToastTone::Warning => Tone::Warning,
        },
        title: toast.title.clone().into(),
        reason: toast.reason.clone().into(),
        button: toast.button.as_ref().map(|button| button.label.into()),
    }
}

impl Render for HqWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let run_in_the_inbox = Self::run(Command::Inbox, cx);
        let run_in_the_change = Self::run(Command::Change, cx);
        let this = cx.weak_entity();
        let refresh: parts::Refresh = Rc::new(move |window, cx| {
            // A window that is gone refreshes nothing.
            let _ = this.update(cx, |this, cx| {
                this.command(Command::Shell(ShellCommand::Refresh), window, cx);
            });
        });
        let this = cx.weak_entity();
        let on_toast: OnCardInput = Rc::new(move |id, input, window, cx| {
            // A window that is gone has no toasts.
            let _ = this.update(cx, |this, cx| this.on_toast(id, input, window, cx));
        });
        let refreshing = self.hq.refreshing(Utc::now());
        let view = self.hq.view();
        let around = Around {
            connection: view.connection,
            as_of: view.as_of,
            sessions: view.sessions_connection,
            sessions_as_of: view.sessions_as_of,
            socket: self.socket.as_deref(),
            focus: view.focus,
            now: Utc::now(),
            zone: zone(),
            window: window.viewport_size(),
        };
        div()
            .id("hq")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(theme.sans.clone())
            .text_size(theme.text_size)
            .line_height(relative(1.45))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(parts::titlebar(
                &view.inbox.crumbs,
                view.connection,
                self.socket.as_deref(),
                refreshing,
                refresh,
                &theme,
            ))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.inbox.list(
                        view.inbox,
                        around,
                        komrade_hq_change::ui::display_options(
                            self.hq.settings().change,
                            &theme,
                            &run_in_the_change,
                        ),
                        &theme,
                        &run_in_the_inbox,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(komrade_hq_inbox::ui::strip(
                                view.inbox.strip.as_ref(),
                                &theme,
                                &run_in_the_inbox,
                            ))
                            .child(self.change.change(
                                view.change,
                                view.change_connection,
                                self.column,
                                &theme,
                                &run_in_the_change,
                            ))
                            .child(parts::hints(&view.hints, &theme)),
                    ),
            )
            .child(toast::toasts(
                view.toasts.iter().map(card).collect(),
                parts::HINTS_HEIGHT,
                &theme,
                &on_toast,
            ))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        AppContext, Entity, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point,
        size,
    };
    use gpui_component::Root;
    use komrade_hq_inbox::{AdoptionOutcome, Filter, InboxCommand, InboxMessage, LineView};
    use komrade_hq_shell::{RowId, WARNING_SHOWN_FOR};
    use komrade_hq_theme::theme;

    use super::*;

    /// A window over the fixtures, in memory.
    fn window(cx: &mut TestAppContext) -> (Entity<HqWindow>, VisualTestContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            theme::init(cx);
        });
        let mut opened = None;
        let root = cx.add_window(|window, cx| {
            let view = cx.new(|cx| HqWindow::new(Feed::Fixtures, KeptIn::Nowhere, window, cx));
            opened = Some(view.clone());
            Root::new(view, window, cx)
        });
        let cx = VisualTestContext::from_window(root.into(), cx);
        cx.run_until_parked();
        (opened.expect("the window opened"), cx)
    }

    #[gpui::test]
    fn a_menu_that_a_message_closes_gives_the_keys_back_to_the_window(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        cx.simulate_keystrokes("u");
        cx.update(|window, cx| {
            let hq = hq.read(cx);
            assert_eq!(hq.hq.focus(), Focus::Menu);
            assert_eq!(hq.inbox.has_the_keys(window, cx), Some(Focus::Menu));
        });

        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let now = Utc::now();
                let without_the_line = Input::Review(fixtures::snapshot_without_factory_at(now));
                hq.arrive(without_the_line, now, window, cx);
                assert_eq!(hq.hq.focus(), Focus::Commands);
                assert!(hq.focus.is_focused(window));
            });
        });
        cx.run_until_parked();

        let list = |hq: &HqWindow| hq.hq.view().inbox.clone();
        let before = cx.update(|_, cx| list(hq.read(cx)));
        cx.simulate_keystrokes("j");
        let after = cx.update(|_, cx| list(hq.read(cx)));
        assert_ne!(before, after, "a key is a command again");
    }

    #[gpui::test]
    fn a_warning_goes_by_itself_and_the_keys_stay_in_the_search(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let now = Utc::now();
                let chosen = ["u", "enter"].map(|key| {
                    let command = hq.hq.command_for(key).expect("the key runs a command");
                    hq.hq.handle(Input::Command(command), now)
                });
                let [_, asked] = chosen;
                let [Effect::AdoptWorktree { row, .. }] = asked.as_slice() else {
                    panic!("the worktree is adopted, and nothing else: {asked:?}");
                };
                let row = row.clone();
                hq.command(Command::Inbox(InboxCommand::OpenSearch), window, cx);
                let warning = "its sessions do not say so yet".to_owned();
                let outcome = AdoptionOutcome::AdoptedWithWarning { warning };
                hq.arrive(Input::Adoption { row, outcome }, now, window, cx);
                assert_eq!(hq.hq.view().toasts.len(), 1);
                assert_eq!(hq.inbox.has_the_keys(window, cx), Some(Focus::Text));
            });
        });

        let wait = WARNING_SHOWN_FOR.to_std().expect("a duration");
        cx.executor().advance_clock(wait);
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(hq.read(cx).hq.view().toasts, []));
    }

    /// The inbox of the fixtures with a tile on top, in the group that is listed first, that it did not have.
    fn with_a_new_tile(now: Timestamp) -> Input {
        let InboxMessage::Snapshot(mut snapshot) = fixtures::snapshot_at(now) else {
            panic!("the fixtures are a snapshot");
        };
        let groups = &mut snapshot.state.groups;
        let first = groups
            .iter_mut()
            .max_by_key(|group| group.rows.iter().filter_map(|row| row.changed_at).max());
        let rows = &mut first.expect("the fixtures have a group").rows;
        let mut new = rows[0].clone();
        new.id = "worktree:/work/new".to_owned();
        new.children.clear();
        new.folders.clear();
        new.changed_at = Some(now);
        rows.insert(0, new);
        Input::Review(InboxMessage::Snapshot(snapshot))
    }

    #[gpui::test]
    fn a_new_tile_is_seen_at_the_top_and_moves_nothing_when_the_list_is_scrolled(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1200.), px(500.)));
        let all = InboxCommand::Show {
            filter: Filter::All,
        };
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| hq.command(Command::Inbox(all), window, cx));
        });
        cx.run_until_parked();
        let in_sight = |hq: &HqWindow| hq.inbox.in_sight(hq.hq.view().inbox).tiles().to_vec();
        let new_tile = |hq: &Entity<HqWindow>, cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                hq.update(cx, |hq, cx| {
                    let now = Utc::now();
                    let before = in_sight(hq);
                    hq.arrive(with_a_new_tile(now), now, window, cx);
                    (before, in_sight(hq))
                })
            })
        };

        let (at_the_top, after) = new_tile(&hq, &mut cx);
        assert_eq!(after[0].0.as_str(), "worktree:/work/new");

        let now = Utc::now();
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                hq.arrive(Input::Review(fixtures::snapshot_at(now)), now, window, cx);
            });
        });
        cx.simulate_event(ScrollEvent {
            position: point(px(100.), px(300.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-250.))),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        let (before, after) = new_tile(&hq, &mut cx);
        assert_ne!(before[0].0, at_the_top[0].0, "it is scrolled");
        assert_eq!(before[0].0, after[0].0);
        assert!((before[0].1 - after[0].1).abs() < 0.01);
    }

    #[gpui::test]
    fn a_key_that_goes_past_the_first_line_scrolls_back_to_it(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1200.), px(500.)));
        cx.run_until_parked();
        let first_in_sight = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let hq = hq.read(cx);
                hq.inbox.in_sight(hq.hq.view().inbox).tiles()[0].clone()
            })
        };
        let at_the_top = first_in_sight(&mut cx);
        // The first tile is selected, and its heading is the first line.
        cx.simulate_keystrokes("k");
        cx.simulate_event(ScrollEvent {
            position: point(px(100.), px(300.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-250.))),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        assert_ne!(first_in_sight(&mut cx), at_the_top, "it is scrolled");

        cx.simulate_keystrokes("k");
        cx.run_until_parked();
        assert_eq!(first_in_sight(&mut cx), at_the_top);
    }

    #[gpui::test]
    fn folding_a_heading_leaves_the_list_where_it_is_scrolled(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1200.), px(500.)));
        cx.run_until_parked();
        cx.simulate_event(ScrollEvent {
            position: point(px(100.), px(300.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-250.))),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();

        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let in_sight =
                    |hq: &HqWindow| hq.inbox.in_sight(hq.hq.view().inbox).tiles().to_vec();
                let before = in_sight(hq);
                let is_selected = |id: &RowId| {
                    let mut tiles = hq.hq.view().inbox.groups.iter().flat_map(|it| it.tiles());
                    tiles.any(|tile| tile.selected && tile.id == *id)
                };
                assert!(!before.iter().any(|(id, _)| is_selected(id)));

                // A heading over a tile in sight that is not the first is in sight too.
                let below: Vec<_> = before[1..].iter().map(|(id, _)| id).collect();
                let lines = hq.hq.view().inbox.groups.iter().map(|it| &it.lines);
                let heading =
                    lines
                        .flat_map(|lines| lines.windows(2))
                        .find_map(|pair| match pair {
                            [LineView::Heading(heading), LineView::Tile(tile)] => {
                                below.contains(&&tile.id).then(|| heading.id.clone())
                            }
                            _ => None,
                        });
                let heading = heading.expect("a heading is in sight");
                let toggle = InboxCommand::ToggleHeading { heading };
                hq.command(Command::Inbox(toggle.clone()), window, cx);
                assert_eq!(in_sight(hq)[0], before[0]);
                hq.command(Command::Inbox(toggle), window, cx);
                assert_eq!(in_sight(hq), before);

                hq.command(Command::Inbox(InboxCommand::NextRow), window, cx);
                assert_ne!(in_sight(hq), before, "a tile that I select is in sight");
            });
        });
    }
}
