//! The window: it holds the state and the view of every feature, hands the state what happens, and draws what it
//! shows.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use chrono::{Local, Offset, TimeDelta, Utc};
use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{
    App, ClipboardItem, Context, Div, Entity, FocusHandle, Focusable, IntoElement, KeyDownEvent,
    Keystroke, MouseDownEvent, OperatingSystem, Pixels, Render, SharedString, Subscription, Task,
    Window, div, font, prelude::*, px, relative, size,
};
use gpui_component::input::{InputEvent, InputState, TextareaState};
use komrade_hq_change::FileTree;
use komrade_hq_change::fixtures::{Desk, RestoringScene, SendingScene};
use komrade_hq_change::ui::{ChangePane, Shown, Streams, Within};
use komrade_hq_inbox::fixtures::InboxOfAStream;
use komrade_hq_inbox::ui::{Around, InboxPane};
use komrade_hq_inbox::{InboxCommand, QuestionCommand};
use komrade_hq_journal::ui::JournalPane;
use komrade_hq_mail::ui::MailPane;
use komrade_hq_questions::ui::QuestionsPane;
use komrade_hq_questions::{Filter, ItemId, Look, QuestionsCommand, QuestionsInput};
use komrade_hq_shell::{
    Area, Clock, DragCommand, Focus, Page, PaneView, Panel, Refusal, Room, Screen, ShellCommand,
    ShownToast, Tab, TabCommand, ToastButton, ToastCommand, ToastTone, Zone,
};
use komrade_hq_start::StartCommand;
use komrade_hq_start::ui::StartPane;
use komrade_hq_terminal::TerminalInput;
use komrade_hq_terminal::ui::TerminalPane;
use komrade_hq_theme::Theme;
use komrade_hq_theme::toast::{self, Card, CardInput, Corner, OnCardInput, Tone};
use komrade_review_client::Timestamp;

use crate::follow::{Arrived, Effects};
use crate::fronts::LeftInFront;
use crate::hq::{Command, Effect, Hq, Input, Pressed, fixtures, repeats_when_held};
use crate::menu_bar;
use crate::native_key;
use crate::parts::{self, Beside, PalettePane, RowOfTabs};
use crate::recent::RecentlyOpened;
use crate::settings::Settings;
use crate::sides::Sides;
use crate::typed::{Held, TypedKey};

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
    /// The inbox that the state holds itself, on a machine with no project.
    FixturesWithoutProject,
    /// The inbox that the state holds itself, with this as what comes of adopting a worktree.
    FixturesAdopting(fixtures::Adopting),
    /// The inbox that the state holds itself, with this as what comes of ending a workspace.
    FixturesEnding(fixtures::Ending),
    /// The inbox that the state holds itself, with this as what comes of creating a workspace.
    FixturesCreating(fixtures::Creating),
    /// The inbox that the state holds itself, with this as what each session shows.
    FixturesTerminal(fixtures::TerminalScene),
    /// The inbox that the state holds itself, with three sessions in the workspace that is selected first.
    FixturesOfThreeSessions,
    /// The inbox that the state holds itself, with this as what agents ask me.
    FixturesQuestions(fixtures::QuestionsScene),
    /// The inbox that the state holds itself, where this comes of sending what I wrote on the code.
    FixturesSending(SendingScene),
    /// The inbox that the state holds itself, where this comes of putting back what I took off.
    FixturesRestoring(RestoringScene),
}

/// Where the window keeps its settings, the workspaces that I opened last and what I left in front in each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptIn {
    /// In these files: read when the window opens, and written when what they hold changes.
    Files {
        /// `hq.toml`, of the config directory.
        settings: PathBuf,
        /// The workspaces that I opened last, in the data directory.
        recently_opened: PathBuf,
        /// What I left in front in each workspace, in the data directory.
        in_front: PathBuf,
    },
    /// Nowhere: the window starts on the defaults, and forgets what changes, as a window that is drawn into an
    /// image does.
    Nowhere,
}

impl KeptIn {
    /// The settings that are kept: the defaults when there are none, or when they cannot be read.
    fn settings(&self) -> Settings {
        let KeptIn::Files { settings, .. } = self else {
            return Settings::default();
        };
        let read = |text: String| Settings::read(&text).map_err(|error| format!("{error:?}"));
        read_from(settings, read)
    }

    /// The workspaces that I opened last: none when none are kept, or when they cannot be read.
    fn recently_opened(&self) -> RecentlyOpened {
        let KeptIn::Files {
            recently_opened, ..
        } = self
        else {
            return RecentlyOpened::default();
        };
        let read = |text: String| RecentlyOpened::read(&text).map_err(|error| error.to_string());
        read_from(recently_opened, read)
    }

    /// What I left in front in each workspace: nothing when nothing is kept, or when it cannot be read.
    fn in_front(&self) -> LeftInFront {
        let KeptIn::Files { in_front, .. } = self else {
            return LeftInFront::default();
        };
        let read = |text: String| LeftInFront::read(&text).map_err(|error| error.to_string());
        read_from(in_front, read)
    }

    /// Keeps `left` with what is kept, also by another window since this one opened.
    fn keep_in_front(&self, left: LeftInFront) {
        if let KeptIn::Files { in_front, .. } = self {
            let left = self.in_front().with(left);
            let text = left.write().map_err(|error| error.to_string());
            write_to(in_front, text, put_in_its_place);
        }
    }

    /// Keeps `settings`, in the place of the ones that were kept.
    fn keep(&self, settings: Settings) {
        if let KeptIn::Files { settings: file, .. } = self {
            let text = settings.write().map_err(|error| format!("{error:?}"));
            write_to(file, text, |file, text| std::fs::write(file, text));
        }
    }

    /// Keeps `recently`, in the place of the ones that were kept.
    fn keep_recently_opened(&self, recently: &RecentlyOpened) {
        if let KeptIn::Files {
            recently_opened, ..
        } = self
        {
            let text = recently.write().map_err(|error| error.to_string());
            write_to(recently_opened, text, |file, text| {
                std::fs::write(file, text)
            });
        }
    }
}

/// What `read` makes of the text of `file`, and what the app starts with when there is no such file or it cannot be read.
fn read_from<T: Default>(file: &Path, read: impl FnOnce(String) -> Result<T, String>) -> T {
    let read = match std::fs::read_to_string(file) {
        Ok(text) => read(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return T::default(),
        Err(error) => Err(error.to_string()),
    };
    read.unwrap_or_else(|reason| {
        tracing::warn!(file = %file.display(), "what is kept there is left out: {reason}");
        T::default()
    })
}

/// Puts `text` in `file` in one step, so that another window never reads a half of it.
fn put_in_its_place(file: &Path, text: String) -> std::io::Result<()> {
    let next = file.with_extension(format!("{}.new", std::process::id()));
    let put = std::fs::write(&next, text).and_then(|()| std::fs::rename(&next, file));
    if put.is_err() {
        // The disk may be full: what is half written goes.
        let _ = std::fs::remove_file(&next);
    }
    put
}

/// Puts `text` in `file` with `write`, and makes its directory when that is not there.
fn write_to(
    file: &Path,
    text: Result<String, String>,
    write: impl FnOnce(&Path, String) -> std::io::Result<()>,
) {
    let written = text.and_then(|text| {
        file.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| write(file, text))
            .map_err(|error| error.to_string())
    });
    if let Err(reason) = written {
        tracing::warn!(file = %file.display(), "nothing is kept there: {reason}");
    }
}

/// The part of the height of the window that is free above the dialog that starts work.
const DIALOG_BELOW_THE_TOP: f32 = 0.09;

/// What stays free under it at least.
const DIALOG_ABOVE_THE_BOTTOM: Pixels = px(20.);

/// How far the clock is behind a timer at least when it was set back.
const SET_BACK: TimeDelta = TimeDelta::seconds(1);

const MINUTE: Duration = Duration::from_mins(1);

/// The one window of the app.
pub struct HqWindow {
    hq: Hq,
    /// Where its settings, the workspaces that I opened last and what I left in front in each are kept.
    kept: KeptIn,
    /// The socket of the daemon whose review the window follows, or none over fixtures.
    socket: Option<PathBuf>,
    /// Where the effects of the state go. A window over fixtures has nobody to ask.
    effects: Option<Effects>,
    /// What is answered while there is nobody to ask.
    made_up: fixtures::MadeUp,
    inbox: InboxPane,
    mail: MailPane,
    journal: JournalPane,
    questions: QuestionsPane,
    change: ChangePane,
    terminal: TerminalPane,
    palette: PalettePane,
    start: StartPane,
    focus: FocusHandle,
    /// Whether the key whose press the window handles comes again because I hold it down.
    is_held: fn() -> bool,
    /// Where the key that I pressed last went down.
    pressed_in: Focus,
    /// How many columns of its font the code has room for, as the state was last told.
    columns: Option<u32>,
    /// How large the main area is, as the state was last told.
    room: Option<Room>,
    /// How wide one column of the font of the code is, at the zoom I chose.
    column: Pixels,
    /// How wide the pane of Changes is.
    code_width: Pixels,
    /// Whether the mouse is pressed on the top of the window.
    pressed: parts::top::Pressed,
    /// What the mouse holds in the main area.
    hand: Rc<parts::Hand>,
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
        komrade_hq_terminal::ui::init(cx);
        let focus = cx.focus_handle();
        // What I do over fixtures is made up too: it is kept nowhere.
        let kept = match feed {
            Feed::Review { .. } => kept,
            _ => KeptIn::Nowhere,
        };
        let inbox = InboxPane::new(window, cx);
        let mail = MailPane::new(window, cx);
        let journal = JournalPane::new(window, cx);
        let questions = QuestionsPane::new(window, cx);
        let change = ChangePane::new(window, cx);
        let palette = PalettePane::new(window, cx);
        let start = StartPane::new(window, cx);
        let this = cx.weak_entity();
        let holds_back = move |keystroke: &Keystroke, window: &mut Window, cx: &mut App| {
            // A window that is gone holds nothing back.
            this.update(cx, |this, cx| this.holds_back(keystroke, window, cx))
                .unwrap_or(false)
        };
        let mut subscriptions = vec![
            cx.subscribe_in(inbox.field(), window, Self::search_changed),
            cx.subscribe_in(mail.field(), window, Self::mail_search_changed),
            cx.subscribe_in(mail.reply_field(), window, Self::mail_reply_changed),
            cx.subscribe_in(journal.field(), window, Self::words_of_the_journal_changed),
            cx.subscribe_in(questions.field(), window, Self::own_words_changed),
            cx.subscribe_in(change.field(), window, Self::words_on_the_code_changed),
            cx.subscribe_in(palette.field(), window, Self::palette_changed),
            cx.observe_window_activation(window, |this, window, cx| {
                let input = match window.is_window_active() {
                    true => Input::WindowActivated,
                    false => Input::WindowLeft,
                };
                this.arrive(input, Utc::now(), window, cx);
            }),
            cx.observe_window_bounds(window, Self::measure),
            // A press on what takes no keys gives them to the window, and a session that has them keeps them.
            cx.on_focus(&focus, window, |this, window, cx| {
                if this.hq.focus() == Focus::Session {
                    this.place_the_keys(window, cx);
                }
            }),
            cx.intercept_keystrokes(move |event, window, cx| {
                if holds_back(&event.keystroke, window, cx) {
                    cx.stop_propagation();
                }
            }),
        ];
        // The app quits with its window there, or because that closed.
        subscriptions.push(cx.on_app_quit(|this, _| {
            this.closes();
            std::future::ready(())
        }));
        subscriptions.push(cx.on_release(|this, _| this.closes()));
        for field in start.fields() {
            subscriptions.push(cx.subscribe_in(field, window, Self::start_changed));
        }
        let mut this = Self {
            hq: Hq::with_settings(kept.settings())
                .coloured(komrade_hq_terminal::ui::palette(Theme::of(cx)))
                .after(kept.recently_opened())
                .with_in_front(kept.in_front()),
            kept,
            socket: None,
            effects: None,
            made_up: match feed {
                Feed::FixturesAdopting(adopting) => fixtures::MadeUp {
                    adopting,
                    ..Default::default()
                },
                Feed::FixturesEnding(ending) => fixtures::MadeUp {
                    ending,
                    ..Default::default()
                },
                Feed::FixturesCreating(creating) => fixtures::MadeUp {
                    creating,
                    ..Default::default()
                },
                Feed::FixturesTerminal(terminal) => fixtures::MadeUp {
                    terminal,
                    ..Default::default()
                },
                Feed::FixturesQuestions(questions) => fixtures::MadeUp {
                    questions,
                    ..Default::default()
                },
                Feed::FixturesSending(sending) => fixtures::MadeUp {
                    desk: Desk::that_sends(sending),
                    ..Default::default()
                },
                Feed::FixturesRestoring(restoring) => fixtures::MadeUp {
                    desk: Desk::that_restores(restoring),
                    ..Default::default()
                },
                Feed::FixturesWithoutProject => fixtures::MadeUp {
                    projects: fixtures::Projects::None,
                    ..Default::default()
                },
                _ => fixtures::MadeUp::default(),
            },
            inbox,
            mail,
            journal,
            questions,
            change,
            terminal: TerminalPane::new(native_key::typed_now, window, cx),
            palette,
            start,
            focus,
            is_held: native_key::is_held,
            pressed_in: Focus::Commands,
            columns: None,
            room: None,
            pressed: Default::default(),
            hand: Default::default(),
            column: px(0.),
            code_width: px(0.),
            _subscriptions: subscriptions,
            _inputs: None,
            _minutes: cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(MINUTE).await;
                    let looks = this.update_in(cx, |this, window, cx| {
                        cx.notify();
                        this.wake_when_due(window, cx);
                    });
                    if looks.is_err() {
                        return;
                    }
                }
            }),
            wakes: None,
        };
        match feed {
            Feed::Fixtures
            | Feed::LargeFixtures
            | Feed::FixturesWithoutProject
            | Feed::FixturesAdopting(_)
            | Feed::FixturesEnding(_)
            | Feed::FixturesCreating(_)
            | Feed::FixturesTerminal(_)
            | Feed::FixturesQuestions(_)
            | Feed::FixturesSending(_)
            | Feed::FixturesRestoring(_)
            | Feed::FixturesOfThreeSessions => {
                let now = Utc::now();
                // Nobody keeps how the tabs are laid out: the window does so itself.
                let layouts = Input::LayoutsRefused(Refusal::NotServed);
                this.arrive(layouts, now, window, cx);
                let inbox = match feed {
                    Feed::FixturesWithoutProject => fixtures::snapshot_without_project_at(now),
                    Feed::FixturesOfThreeSessions => fixtures::snapshot_of_three_sessions_at(now),
                    _ => fixtures::snapshot_at(now),
                };
                this.made_up.inbox = InboxOfAStream::of(&inbox);
                this.arrive(Input::Review(inbox), now, window, cx);
                let scene = match feed {
                    Feed::FixturesQuestions(scene) => scene,
                    _ => fixtures::QuestionsScene::default(),
                };
                let said = [
                    Input::Sessions(fixtures::sessions_at(now)),
                    Input::Mail(fixtures::mail_at(now)),
                ];
                for said in said.into_iter().chain(scene.at(now)) {
                    this.arrive(said, now, window, cx);
                }
                if !matches!(feed, Feed::FixturesWithoutProject) {
                    this.arrive(Input::Fleet(fixtures::fleet()), now, window, cx);
                }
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
                    while let Some(Arrived { input, at, batch }) = inputs.next().await {
                        let taken = this.update_in(cx, |this, window, cx| {
                            this.arrive(input, at, window, cx);
                        });
                        if taken.is_err() {
                            return;
                        }
                        if let Some(batch) = batch {
                            // The next batch of that terminal may come.
                            drop(batch);
                            // Several sessions can write without a pause: a key that I pressed goes first.
                            after_what_waits().await;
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

    /// Whether the questions are in front, which of them are listed, and the one that I am at.
    fn at_the_questions(&self) -> (Screen, Look, Filter, Option<ItemId>) {
        let view = self.hq.view();
        let questions = view.questions;
        let selected = questions.selected.clone();
        (view.front, questions.look, questions.filter, selected)
    }

    /// Scrolls to the question that I am at, when it is another one than `before` or I come in.
    fn keep_the_question_in_sight(&self, before: &(Screen, Look, Filter, Option<ItemId>)) {
        let now = self.at_the_questions();
        if matches!(now.0, Screen::Questions | Screen::Briefing) && now != *before {
            let view = self.hq.view().questions;
            self.questions.show_the_selected(view, Utc::now(), zone());
        }
    }

    /// Keeps what is in front, which it does not wait for any more.
    fn closes(&mut self) {
        if let Some(left) = self.hq.closes() {
            self.kept.keep_in_front(left);
        }
    }

    /// Tells the state how large the main area is and how many columns of its font the code has room for in its pane,
    /// when that is something else than it was last told.
    fn measure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = Theme::of(cx);
        let text = cx.text_system();
        let mono = text.resolve_font(&font(theme.mono.clone()));
        let change = self.hq.settings().change;
        let Ok(column) = text.em_advance(mono, theme.code_size * change.zoom.factor()) else {
            return;
        };
        self.column = column;
        let window_size = window.viewport_size();
        let width = self.sides(window).between(f32::from(window_size.width));
        // No pane is as large as `u32::MAX` points, and a part of a point is none.
        let room = Room {
            width: width as u32,
            height: f32::from(window_size.height) as u32,
        };
        if self.room != Some(room) {
            self.room = Some(room);
            self.arrive(Input::Resized(room), Utc::now(), window, cx);
        }
        let tabs = self.hq.view().tabs;
        let mut panes = tabs.panes.iter();
        let of_the_code = panes.find(|pane| pane.front().is_some_and(|it| *it.tab == Tab::Changes));
        let width = of_the_code.map_or(width, |pane| pane.place.width as f32);
        self.code_width = px(width);
        // A part of a column shows no character, and a window is nowhere near `u32::MAX` columns wide.
        let columns = (px(width) / column).floor() as u32;
        if self.columns != Some(columns) {
            self.columns = Some(columns);
            self.arrive(Input::CodeResized { columns }, Utc::now(), window, cx);
        }
    }

    /// How wide the list and the files are drawn in the window as it is.
    fn sides(&self, window: &Window) -> Sides {
        let view = self.hq.view();
        let list = match view.list {
            Panel::Shown => komrade_hq_inbox::ui::WIDTH,
            Panel::Hidden => 0.,
        };
        let files = match view.files {
            FileTree::Shown => komrade_hq_change::ui::FILES_WIDTH,
            FileTree::Hidden => 0.,
        };
        Sides::of(f32::from(window.viewport_size().width), list, files)
    }

    /// Takes in an input that comes from outside the features: what the daemon said, what happened to the window, or
    /// what I did with a toast. The tiles in sight stay where they are, and the keys go where the state has them when
    /// it moved them.
    fn arrive(&mut self, input: Input, at: Timestamp, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.hq.focus();
        let in_sight = self.inbox.in_sight(self.hq.view().inbox);
        let row = self.hq.view().palette.map(parts::selected_row);
        let is_in_sight = self.hq.is_in_sight(&input);
        // Of what a terminal says no pane gets another size, and it says much.
        let may_move_panes = !matches!(input, Input::Terminal(_));
        let question = self.at_the_questions();
        let effects = self.hq.handle(input, at);
        self.keep_the_question_in_sight(&question);
        self.inbox.keep_in_sight(&in_sight, self.hq.view().inbox);
        // The lines above the one I am at came or went.
        if let Some(palette) = self.hq.view().palette
            && row != Some(parts::selected_row(palette))
        {
            self.palette.show_the_selected(palette);
        }
        self.run_effects(effects, at, cx);
        if is_in_sight {
            cx.notify();
        }
        // A click may have put the keys in a field that the state hears of next, so they are left alone otherwise.
        if self.hq.focus() != focus || self.hq.view().start.is_some() {
            self.show(window, cx);
        } else if !self.questions.has_the_keys(window) {
            // The one field stands under whichever question I am at, and the wheel or an answer that comes back changes that.
            self.questions.show(self.hq.view().questions, window, cx);
        }
        if may_move_panes {
            self.measure(window, cx);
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
                // A window that is gone needs no input.
                let _ = this.update_in(cx, |this, window, cx| {
                    let now = Utc::now();
                    // The clock may be a little behind the timer, and what is due happens also when it was set back.
                    this.arrive(Input::TimePassed, now.max(at), window, cx);
                    if at - now >= SET_BACK {
                        // An answer that is held counts from the clock as it is.
                        this.arrive(Input::TimePassed, now, window, cx);
                    }
                });
            });
            (at, task)
        });
    }

    /// Tells the state that time passed when that is due by the clock. A timer stands still while the machine sleeps, so the
    /// one that waits for that moment may have long to go.
    fn wake_when_due(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Utc::now();
        if self.hq.wakes_at().is_some_and(|at| at <= now) {
            self.arrive(Input::TimePassed, now, window, cx);
        }
    }

    /// Does what the state asks.
    fn run_effects(&mut self, effects: Vec<Effect>, at: Timestamp, cx: &mut Context<Self>) {
        for effect in effects {
            match effect {
                Effect::Keep(settings) => self.kept.keep(settings),
                Effect::KeepRecentlyOpened(recently) => self.kept.keep_recently_opened(&recently),
                Effect::KeepInFront(left) => self.kept.keep_in_front(left),
                Effect::Copy { text } => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                Effect::OpenPage { page } => cx.open_url(page.as_str()),
                Effect::Paste => {
                    let text = cx.read_from_clipboard().and_then(|it| it.text());
                    if let Some(text) = text {
                        self.take_in(Input::Terminal(TerminalInput::Paste { text }), at, cx);
                    }
                }
                Effect::ScrollQuestion(toward) => self.inbox.scroll_the_question(toward),
                Effect::ScrollBriefing(by) => self.questions.scroll(by),
                Effect::ScrollCode(toward) => self.questions.scroll_the_code(toward),
                Effect::ShowSelected => self.inbox.show_the_selected(self.hq.view().inbox),
                effect => match &self.effects {
                    Some(run) => run.run(effect),
                    None => {
                        for answer in self.made_up.answers(effect, at) {
                            self.take_in(answer, at, cx);
                        }
                    }
                },
            }
        }
    }

    /// Hands the state what came of one of its effects.
    fn take_in(&mut self, answer: Input, at: Timestamp, cx: &mut Context<Self>) {
        let is_in_sight = self.hq.is_in_sight(&answer);
        let effects = self.hq.handle(answer, at);
        self.run_effects(effects, at, cx);
        if is_in_sight {
            cx.notify();
        }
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
        let open = |hq: &Hq| hq.view().mail.open.as_ref().map(|it| it.id.clone());
        let was_open = open(&self.hq);
        let question = self.at_the_questions();
        let effects = self.hq.handle(Input::Command(command), now);
        self.inbox.scroll_after(&before, self.hq.view().inbox);
        self.keep_the_question_in_sight(&question);
        if open(&self.hq) != was_open {
            self.mail.show_the_selected(self.hq.view().mail);
        }
        self.run_effects(effects, now, cx);
        cx.notify();
        // The code is as wide as the window is, less the list and the file tree when they are shown, in its font at
        // its zoom.
        self.measure(window, cx);
        self.change.show(self.hq.view().change);
        self.show(window, cx);
        self.wake_in_time(window, cx);
    }

    /// Puts in the fields what the state has in them, and the keys where it has them.
    fn show(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.hq.view();
        self.inbox.show(view.inbox, window, cx);
        self.mail.show(view.mail, window, cx);
        self.journal.show(view.journal, window, cx);
        self.questions.show(view.questions, window, cx);
        let review = view.finishing.as_ref();
        self.change
            .show_words(view.change, view.stamps, review, window, cx);
        if let Some(palette) = view.palette {
            self.palette.show(palette, window, cx);
        }
        if let Some(start) = view.start {
            self.start.show(start, window, cx);
        }
        self.place_the_keys(window, cx);
    }

    /// Puts the keys where the state has them.
    fn place_the_keys(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.hq.view();
        let field = view
            .start
            .and_then(|start| self.start.field_with_the_keys(start));
        if let Some(field) = field {
            if !field.focus_handle(cx).is_focused(window) {
                field.update(cx, |field, cx| field.focus(window, cx));
            }
            return;
        }
        match view.focus {
            Focus::Text if !self.inbox.has_the_keys(window, cx) => {
                self.inbox.take_the_keys(window, cx);
            }
            Focus::TextInPlace if matches!(view.front, Screen::Questions | Screen::Briefing) => {
                if !self.questions.has_the_keys(window) {
                    self.questions.take_the_keys(window, cx);
                }
            }
            Focus::TextInPlace if view.front == Screen::Workspace => {
                if !self.change.has_the_keys(window) {
                    self.change.take_the_keys(window, cx);
                }
            }
            Focus::TextInPlace if view.front == Screen::Journal => {
                if !self.journal.has_the_keys(window, cx) {
                    self.journal.take_the_keys(window, cx);
                }
            }
            Focus::TextInPlace if !self.mail.has_the_keys(view.mail, window, cx) => {
                self.mail.take_the_keys(view.mail, window, cx);
            }
            Focus::Menu if view.palette.is_some() => {
                if !self.palette.has_the_keys(window, cx) {
                    self.palette.take_the_keys(window, cx);
                }
            }
            Focus::Session if !self.terminal.has_the_keys(window) => {
                self.terminal.take_the_keys(window, cx);
            }
            Focus::Menu | Focus::Commands | Focus::Tab if !self.focus.is_focused(window) => {
                window.focus(&self.focus, cx);
            }
            Focus::Text
            | Focus::TextInPlace
            | Focus::Menu
            | Focus::Commands
            | Focus::Tab
            | Focus::Session => {}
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
            CardInput::Press => ToastCommand::Press,
        };
        let command = Command::Shell(ShellCommand::Toast { id, command });
        self.arrive(Input::Command(command), Utc::now(), window, cx);
    }

    /// Whether `keystroke` goes no further. A held ↵ or esc never does: what I chose is done once, and not to what comes
    /// after, and one press closes one thing. A field takes both before [`key_down`](Self::key_down) hears of them.
    /// Neither does a key while something is open over the window that has to stay there: ⇥ would take the keys to what
    /// is behind it, and a key that is pressed while they are elsewhere brings them back, and does nothing there.
    fn holds_back(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if keystroke.key == "escape" && self.hand.let_go() {
            let let_go = Command::Shell(ShellCommand::Drag(DragCommand::LetGo));
            self.command(let_go, window, cx);
            // While I hold it on, the session does not hear of it.
            self.pressed_in = Focus::Commands;
            return true;
        }
        if !(self.is_held)() {
            self.pressed_in = self.hq.focus();
        }
        // A session has every key as I press it.
        if self.hq.focus() == Focus::Session {
            return false;
        }
        if matches!(keystroke.key.as_str(), "enter" | "escape") && (self.is_held)() {
            return true;
        }
        let name = keystroke.unparse(OperatingSystem::Mac);
        if self.hq.focus() != Focus::Menu {
            // ⇥ would take the keys elsewhere before the window hears of it.
            let Some(command @ Command::Questions(QuestionsCommand::OtherAnswer)) =
                self.hq.command_for(&name)
            else {
                return false;
            };
            if !(self.is_held)() {
                self.command(command, window, cx);
            }
            return true;
        }
        let view = self.hq.view();
        let has_the_keys = match (view.palette, view.start) {
            (Some(_), _) => self.palette.has_the_keys(window, cx),
            (None, Some(start)) => match self.start.field_with_the_keys(start) {
                Some(field) => field.focus_handle(cx).is_focused(window),
                None => self.focus.is_focused(window),
            },
            (None, None) => self.focus.is_focused(window),
        };
        if !has_the_keys {
            self.place_the_keys(window, cx);
        }
        if !has_the_keys {
            return true;
        }
        // The keys of the dialog work in each of its fields, which have some of them for themselves.
        if let Some(
            command @ (Command::Start(_) | Command::Inbox(InboxCommand::InTheQuestion(_))),
        ) = self.hq.command_for(&name)
        {
            if !(self.is_held)() || repeats_when_held(&command) {
                self.command(command, window, cx);
            }
            return true;
        }
        keystroke.key == "tab"
    }

    /// Whether what the terminal makes of a key is not for its session: I still hold the key that brought the keys there.
    fn is_left_over(&mut self, input: &TerminalInput) -> bool {
        if !matches!(input, TerminalInput::Key(_) | TerminalInput::Typed { .. }) {
            return false;
        }
        let is_held = (self.is_held)();
        if !is_held {
            // An input method has a key before the window hears of it.
            self.pressed_in = Focus::Session;
        }
        is_held && self.pressed_in != Focus::Session
    }

    /// Does what `key` does now. A key that nobody wants goes on to whoever is around the window.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // It types a character in the terminal, which the system makes the text of.
        if self.terminal.has_the_keys(window) && !event.keystroke.modifiers.platform {
            return;
        }
        let now = Utc::now();
        let mut pressed = Pressed::Nothing;
        let name = event.keystroke.unparse(OperatingSystem::Mac);
        for name in std::iter::once(name).chain(other_names(&event.keystroke)) {
            pressed = if event.is_held {
                self.hq.held(&name, now)
            } else {
                self.hq.key(&name, now)
            };
            if matches!(pressed, Pressed::Runs(_) | Pressed::Waits) {
                break;
            }
        }
        match pressed {
            Pressed::Runs(command) => self.command(command, window, cx),
            Pressed::Waits | Pressed::Done => {}
            Pressed::Nothing => return,
        }
        cx.stop_propagation();
    }

    /// The search field of the list changed, or the keys came to it or left it.
    fn search_changed(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.hq.view();
        // Something is open over it, so I did not go there.
        if view.focus == Focus::Menu {
            return;
        }
        let command = self.inbox.command_of(event, view.inbox, view.focus, cx);
        if let Some(command) = command {
            self.command(Command::Inbox(command), window, cx);
        }
    }

    /// The search field of the mail changed, or the keys came to it or left it.
    fn mail_search_changed(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.hq.view();
        if view.focus == Focus::Menu {
            return;
        }
        let command = self
            .mail
            .command_of(event, view.mail, view.focus, window, cx);
        if let Some(command) = command {
            self.command(Command::Mail(command), window, cx);
        }
    }

    /// The field of the words of the journal changed, or the keys came to it or left it.
    fn words_of_the_journal_changed(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.hq.view();
        if view.focus == Focus::Menu {
            return;
        }
        let command = self
            .journal
            .command_of(event, view.journal, view.focus, window, cx);
        if let Some(command) = command {
            self.command(Command::Journal(command), window, cx);
        }
    }

    /// The field of the replies of the mail changed, or the keys left it.
    fn mail_reply_changed(
        &mut self,
        _: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.hq.view();
        if view.focus == Focus::Menu {
            return;
        }
        let command = self.mail.command_of_the_reply(event, view.mail, window, cx);
        if let Some(command) = command {
            self.command(Command::Mail(command), window, cx);
        }
    }

    /// Whether the screen of the questions or the Briefing is in front.
    #[cfg(feature = "screenshot")]
    pub(crate) fn is_at_the_questions(&self) -> bool {
        matches!(self.hq.view().front, Screen::Questions | Screen::Briefing)
    }

    /// The field of the question that I am at changed, or the keys came or left.
    fn own_words_changed(
        &mut self,
        _: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.hq.view();
        if view.focus == Focus::Menu {
            return;
        }
        let command = self.questions.command_of(event, view.questions, window, cx);
        if let Some(command) = command {
            self.command(Command::Questions(command), window, cx);
        }
    }

    /// The field for my words on the code changed, or the keys left it.
    fn words_on_the_code_changed(
        &mut self,
        _: &Entity<TextareaState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.hq.view();
        if view.focus == Focus::Menu {
            return;
        }
        let review = view.finishing.as_ref();
        let command = self
            .change
            .command_of(event, view.change, view.stamps, review, window, cx);
        if let Some(command) = command {
            self.command(Command::Change(command), window, cx);
        }
    }

    /// The search field of the palette changed.
    fn palette_changed(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.hq.view().palette;
        let command = shown.and_then(|shown| self.palette.command_of(event, shown, cx));
        if let Some(command) = command {
            self.command(Command::Palette(command), window, cx);
        }
    }

    /// A field of the dialog that starts work changed, or the keys came to it.
    fn start_changed(
        &mut self,
        field: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.hq.view().start;
        let command =
            shown.and_then(|shown| self.start.command_of(field.entity_id(), event, shown, cx));
        if let Some(command) = command {
            self.command(Command::Start(command), window, cx);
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

/// Lets everything go first that waits for the main thread now.
async fn after_what_waits() {
    let mut waited = false;
    std::future::poll_fn(|cx| match std::mem::replace(&mut waited, true) {
        true => std::task::Poll::Ready(()),
        false => {
            cx.waker().wake_by_ref();
            std::task::Poll::Pending
        }
    })
    .await;
}

/// What else a command may call the key of `keystroke`, on whichever keyboard I pressed it.
fn other_names(keystroke: &Keystroke) -> Vec<String> {
    let modifiers = keystroke.modifiers;
    let held = if modifiers.control || modifiers.function {
        Held::Control
    } else if !modifiers.platform {
        Held::NoCommand
    } else if modifiers.shift || modifiers.alt {
        Held::CommandAndMore
    } else {
        Held::Command
    };
    // gpui says what a key types, but not while ⌘ is held.
    let typed = match &keystroke.key_char {
        Some(character) => Some(TypedKey {
            character: Some(character.clone()),
            digit: None,
        }),
        None if modifiers.platform => native_key::pressed_now(),
        None => None,
    };
    typed.unwrap_or_default().names(held)
}

/// The zone of this machine, in which the window writes a moment.
fn zone() -> Zone {
    Zone::new(|moment| moment.with_timezone(&Local).offset().fix())
}

/// Lies over what is drawn in its parent and has `pressed` done for a press on any of that, which then gets the press too.
/// A listener on the parent hears of none on what occludes, such as a sheet over the code. What is over the window, a menu
/// or a toast, lies over this as well.
fn takes_a_press(pressed: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static) -> Div {
    div().absolute().inset_0().capture_any_mouse_down(pressed)
}

/// How high a dialog is at most, so that all of it is in the window.
fn dialog_at_most(window: &Window) -> Pixels {
    window.viewport_size().height * (1. - DIALOG_BELOW_THE_TOP) - DIALOG_ABOVE_THE_BOTTOM
}

/// A toast as it is drawn.
fn card(shown: &ShownToast) -> Card {
    let toast = &shown.toast;
    Card {
        id: shown.id.as_u64(),
        tone: match toast.tone {
            ToastTone::Failed => Tone::Failed,
            ToastTone::Warning => Tone::Warning,
            ToastTone::Done => Tone::Done,
        },
        title: toast.title.clone().into(),
        reason: toast.reason.clone().into(),
        over_the_button: match &toast.button {
            Some(ToastButton::Copies(button)) => {
                button.over_it().map(|line| line.to_owned().into())
            }
            Some(ToastButton::Shows { .. }) | None => None,
        },
        button: toast.button.as_ref().map(|button| button.label().into()),
    }
}

impl Render for HqWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let run_in_the_inbox = Self::run(Command::Inbox, cx);
        let run_in_the_change = Self::run(Command::Change, cx);
        let run_in_the_mail = Self::run(Command::Mail, cx);
        let run_in_the_journal = Self::run(Command::Journal, cx);
        let run_in_the_questions = Self::run(Command::Questions, cx);
        let this = cx.weak_entity();
        let turned_in_the_briefing: komrade_hq_questions::ui::OnTurn =
            Rc::new(move |turn, window, cx| {
                let turned = Input::Questions(QuestionsInput::Turned(turn));
                // A window that is gone has no wheel.
                let _ = this.update(cx, |this, cx| this.arrive(turned, Utc::now(), window, cx));
            });
        let run_in_the_palette = Self::run(Command::Palette, cx);
        let run_in_the_shell = Self::run(Command::Shell, cx);
        let run_in_the_switch = Self::run(Command::Factories, cx);
        let run_in_the_dialog = Self::run(Command::Start, cx);
        let this = cx.weak_entity();
        let on_toast: OnCardInput = Rc::new(move |id, input, window, cx| {
            // A window that is gone has no toasts.
            let _ = this.update(cx, |this, cx| this.on_toast(id, input, window, cx));
        });
        let this = cx.weak_entity();
        let run_in_the_terminal: komrade_hq_terminal::ui::Run =
            Rc::new(move |input, window, cx| {
                // A window that is gone has no terminal.
                let _ = this.update(cx, |this, cx| {
                    if !this.is_left_over(&input) {
                        this.arrive(Input::Terminal(input), Utc::now(), window, cx);
                    }
                });
            });
        let sides = self.sides(window);
        let view = self.hq.view();
        let row = view.tabs.open.map(|open| &open.row);
        self.hand.draws_the_tabs_of(row);
        let clock = Clock {
            now: Utc::now(),
            zone: zone(),
        };
        let around = Around {
            connection: view.connection,
            as_of: view.as_of,
            sessions: view.sessions_connection,
            sessions_as_of: view.sessions_as_of,
            socket: self.socket.as_deref(),
            focus: view.focus,
            keys: view.keys_in,
            clock,
        };
        let is_without = view.list == Panel::Hidden;
        // The menu of the "+" drops from there, and the palette is over the window.
        let (menu, palette) = match view.palette {
            Some(menu) if menu.page == Page::NEW_TAB => (Some(menu), None),
            palette => (None, palette),
        };
        let pressed_in = |command: TabCommand| {
            let run = Rc::clone(&run_in_the_shell);
            move |press: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                // The second press of a double click goes nowhere that the first one did not mean.
                if press.click_count <= 1 {
                    run(ShellCommand::Tabs(command.clone()), window, cx);
                }
            }
        };
        let no_tab = || parts::no_tab(&view.tabs, &theme, &run_in_the_shell).into_any_element();
        let within = Within {
            clock,
            width: self.code_width,
            column: self.column,
        };
        let run = &run_in_the_change;
        self.change
            .make_room(view.change, within, &theme, run, (&mut *window, &mut *cx));
        let mut shown_in = |pane: &PaneView<'_>| match pane.front().map(|it| it.tab) {
            Some(Tab::Changes) => {
                let shown = Shown {
                    view: view.change,
                    stamps: view.stamps,
                    head: view.change_head.as_ref(),
                    streams: &Streams::new(view.streams.clone()),
                    clock,
                    overview: view.overview.as_ref(),
                    overview_layout: view.overview_layout,
                    finishing: view.finishing.as_ref(),
                    width: self.code_width,
                };
                let run = &run_in_the_change;
                self.change
                    .change(shown, self.column, &theme, run)
                    .into_any_element()
            }
            Some(Tab::Session(session)) => {
                let run = &run_in_the_terminal;
                let terminal = self.terminal.terminal(session, view.terminals, &theme, run);
                terminal.map_or_else(no_tab, IntoElement::into_any_element)
            }
            None => no_tab(),
        };
        let first = view.tabs.panes.first().map(|pane| pane.id);
        let at_the_top = view.tabs.panes.iter().filter(|pane| pane.place.top == 0);
        let last = at_the_top.max_by_key(|pane| pane.place.left);
        let last = last.map(|pane| pane.id);
        let is_alone = view.tabs.panes.len() == 1;
        // It is in the bar at the top of the window, in the pane that has the most room there.
        let widest = view.tabs.panes.iter().filter(|pane| pane.place.top == 0);
        let widest = widest.max_by_key(|pane| (pane.place.width, Reverse(pane.place.left)));
        let widest = widest.map(|pane| pane.id);
        let leaves = || {
            let (leaves, run) = (view.questions.leaves.as_ref()?, &run_in_the_questions);
            Some(komrade_hq_questions::ui::leaves(
                leaves, clock.now, clock.zone, &theme, run,
            ))
        };
        let mut pane = |pane: &PaneView<'_>| {
            let (is_first, is_last) = (first == Some(pane.id), last == Some(pane.id));
            let beside = Beside {
                before: (is_first && is_without)
                    .then(|| parts::top::without_the_list(&theme, &run_in_the_shell)),
                leaves: leaves().filter(|_| widest == Some(pane.id)),
                after: (is_last && view.files == FileTree::Hidden).then(|| {
                    let run = &run_in_the_change;
                    komrade_hq_change::ui::files_button(view.files, &theme, run).into_any_element()
                }),
                new_tab: menu
                    .filter(|_| pane.is_mine)
                    .map(|it| self.palette.menu(it, window, &theme, &run_in_the_palette)),
                session_menu: view
                    .session_menu
                    .as_ref()
                    .filter(|_| pane.is_mine)
                    .map(|it| parts::session_menu(it, window, &theme, &run_in_the_shell)),
            };
            let keys_in = view.keys_in;
            let tabs = {
                let (hand, run) = (&self.hand, &run_in_the_shell);
                let row = RowOfTabs {
                    view: &view.tabs,
                    pane,
                    agents: &view.inbox.agents,
                    keys_in,
                };
                parts::tabs(row, beside, hand, &theme, run)
            };
            let notice = (is_first && is_without)
                .then(|| komrade_hq_inbox::ui::notice(around, &theme))
                .flatten();
            let place = pane.place;
            div()
                .id(("pane", pane.id.as_u64()))
                .absolute()
                .map(|it| match is_alone {
                    true => it.inset_0(),
                    false => it
                        .left(px(place.left as f32))
                        .top(px(place.top as f32))
                        .w(px(place.width as f32))
                        .h(px(place.height as f32)),
                })
                .flex()
                .flex_col()
                .child(tabs)
                .children(notice)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .relative()
                        .child(shown_in(pane))
                        // A press in the field for my words leaves the keys there, and one next to it takes them out.
                        .when(!(pane.is_mine && view.focus == Focus::TextInPlace), |it| {
                            it.child(takes_a_press(pressed_in(TabCommand::EnterPane(pane.id))))
                        }),
                )
        };
        // A place covers the tabs.
        let before = || is_without.then(|| parts::top::without_the_list(&theme, &run_in_the_shell));
        let place = match view.front {
            Screen::Workspace => None,
            Screen::WalkieTalkie => {
                let around = komrade_hq_mail::ui::Around {
                    connection: view.mail_connection,
                    as_of: view.mail_as_of,
                    focus: view.focus,
                    clock,
                };
                let run = &run_in_the_mail;
                let place = self
                    .mail
                    .place(before(), leaves(), view.mail, around, &theme, run);
                Some(place.into_any_element())
            }
            Screen::Journal => {
                let around = komrade_hq_journal::ui::Around {
                    connection: view.journal_connection,
                    as_of: view.journal_as_of,
                    clock,
                };
                let run = &run_in_the_journal;
                let place =
                    self.journal
                        .place(before(), leaves(), view.journal, around, &theme, run);
                Some(place.into_any_element())
            }
            Screen::Questions | Screen::Briefing => {
                let back_to = match view.behind {
                    Screen::Workspace => view.tabs.open.map(|it| it.name.clone()),
                    Screen::WalkieTalkie => Some("Walkie Talkie".to_owned()),
                    Screen::Questions => Some("Hotline".to_owned()),
                    Screen::Journal => Some("Journal".to_owned()),
                    Screen::Briefing => None,
                };
                let around = komrade_hq_questions::ui::Around {
                    clock,
                    width: f32::from(window.viewport_size().width),
                    height: f32::from(window.viewport_size().height),
                    movement: match cx.reduce_motion() {
                        true => komrade_hq_questions::ui::Movement::Reduced,
                        false => komrade_hq_questions::ui::Movement::Shown,
                    },
                    back_to: back_to.unwrap_or_else(|| "Workspaces".to_owned()).into(),
                };
                let run = Rc::clone(&run_in_the_shell);
                let leave = Rc::new(move |window: &mut Window, cx: &mut App| {
                    run(ShellCommand::LeavePlace, window, cx);
                });
                let run = &run_in_the_questions;
                let (pane, view, front) = (&self.questions, view.questions, view.front);
                let place = if front == Screen::Briefing {
                    let turned = Rc::clone(&turned_in_the_briefing);
                    pane.briefing(view, &around, &theme, run, turned, leave)
                        .into_any_element()
                } else {
                    pane.screen(view, &around, &theme, run, leave)
                        .into_any_element()
                };
                Some(place)
            }
        };
        let place = place.map(|place| {
            let (run, front) = (Rc::clone(&run_in_the_shell), view.front);
            let is_elsewhere = view.keys_in == Area::List;
            let take_the_keys = move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                run(ShellCommand::Show(front), window, cx);
            };
            div()
                .relative()
                .size_full()
                .child(place)
                .when(is_elsewhere, |it| it.child(takes_a_press(take_the_keys)))
        });
        let tabs = place.is_none().then_some(&view.tabs);
        let panes = tabs.into_iter().flat_map(|it| &it.panes);
        let panes: Vec<_> = panes.map(&mut pane).collect();
        let lines = tabs.into_iter().flat_map(|it| &it.lines);
        let lines = lines.map(|line| parts::line(line, &self.hand, &theme, &run_in_the_shell));
        let asking = self.hq.asking(clock.now).map(SharedString::from);
        let told = || {
            self.hq
                .told(clock.now)
                .map(str::to_owned)
                .map(SharedString::from)
        };
        let says = asking.or_else(told);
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
            .map(|it| {
                let items = menu_bar::of_the_shell().into_iter();
                let offered = items.filter(|(_, command)| self.hq.offers_in_a_menu(command));
                offered.fold(it, |it, (item, command)| {
                    let run = Rc::clone(&run_in_the_shell);
                    it.on_boxed_action(&*item, move |_, window, cx| {
                        run(command.clone(), window, cx);
                    })
                })
            })
            .child(parts::follow_the_mouse(
                &self.hand,
                sides.list,
                &run_in_the_shell,
            ))
            .child(parts::top::handle(&self.pressed))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .children(
                        (view.list == Panel::Shown && view.front.has_the_list()).then(|| {
                            let switch = view.switch.as_ref().map(|it| {
                                parts::switch(it, &theme, &run_in_the_shell).into_any_element()
                            });
                            let top = parts::top::of_the_list(switch, &theme, &run_in_the_shell);
                            let list = self.inbox.list(
                                top,
                                view.inbox,
                                around,
                                sides.list,
                                &theme,
                                &run_in_the_inbox,
                            );
                            let has_the_keys = matches!(
                                view.focus,
                                Focus::Session | Focus::Tab | Focus::TextInPlace
                            );
                            div()
                                .flex()
                                .flex_none()
                                .h_full()
                                .when(has_the_keys, |it| {
                                    it.capture_any_mouse_down(pressed_in(TabCommand::GoToTheList))
                                })
                                .child(list)
                        }),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .children(panes)
                            .children(lines)
                            .children(place),
                    )
                    .children((tabs.is_some() && view.files == FileTree::Shown).then(|| {
                        let run = &run_in_the_change;
                        self.change
                            .files(view.side, view.stamps, sides.files, &theme, run)
                    })),
            )
            .children(
                view.switch
                    .as_ref()
                    .filter(|_| view.factories == Panel::Shown)
                    .map(|switch| {
                        let run = Rc::clone(&run_in_the_shell);
                        let close = Rc::new(move |window: &mut Window, cx: &mut App| {
                            run(ShellCommand::ToggleFactories, window, cx);
                        });
                        parts::factories(switch, &theme, &run_in_the_switch, close as _)
                    }),
            )
            .children(
                view.tabs
                    .dragged
                    .as_ref()
                    .map(|tab| parts::dragged(tab, &view.inbox.agents, &theme))
                    .map(|tab| tab.top_0().left(px(sides.list))),
            )
            .children(palette.map(|palette| {
                self.palette
                    .draw(palette, window, &theme, &run_in_the_palette)
            }))
            .children(view.start.map(|start| {
                let width = parts::fitting(komrade_hq_start::ui::WIDTH, window);
                let dialog = self
                    .start
                    .dialog(start, clock, width, &theme, &run_in_the_dialog);
                let close = Rc::new(move |window: &mut Window, cx: &mut App| {
                    run_in_the_dialog(StartCommand::Close, window, cx);
                });
                // In a low window it is scrolled.
                let dialog = div()
                    .id("dialog")
                    .max_h(dialog_at_most(window))
                    .overflow_y_scroll()
                    .track_scroll(self.start.scrolled())
                    .child(dialog)
                    .into_any_element();
                parts::over(dialog, DIALOG_BELOW_THE_TOP, window, &theme, close as _)
            }))
            .children(view.question.as_ref().map(|question| {
                let width = parts::fitting(komrade_hq_inbox::ui::QUESTION_WIDTH, window);
                let within = size(width, dialog_at_most(window));
                let panel = self
                    .inbox
                    .question(question, within, &theme, &run_in_the_inbox)
                    .into_any_element();
                let run = Rc::clone(&run_in_the_inbox);
                let close = Rc::new(move |window: &mut Window, cx: &mut App| {
                    let close = InboxCommand::InTheQuestion(QuestionCommand::Close);
                    run(close, window, cx);
                });
                parts::over(panel, DIALOG_BELOW_THE_TOP, window, &theme, close as _)
            }))
            .children(view.keys.map(|keys| {
                let close = Rc::new(move |window: &mut Window, cx: &mut App| {
                    run_in_the_shell(ShellCommand::ToggleKeys, window, cx);
                });
                parts::keys(&keys, window, &theme, &(close as _))
            }))
            .children(says.map(|says| parts::message(says, &theme)))
            .child(toast::toasts(
                view.toasts.iter().map(card).collect(),
                // What a question or the dialog that starts work ends with is where the toasts are in a low window.
                match (view.question, view.start) {
                    (None, None) => Corner::Bottom,
                    _ => Corner::Top,
                },
                &theme,
                &on_toast,
            ))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::Arc;

    use gpui::{
        AppContext, Bounds, Entity, MouseButton, ScrollDelta, ScrollEvent, TestAppContext,
        VisualTestContext, point, size,
    };
    use gpui_component::Root;
    use komrade_hq_change::TreeRow;
    use komrade_hq_inbox::{
        AdoptionOutcome, Answer, InboxCommand, InboxMessage, LineView, TileSession,
    };
    use komrade_hq_shell::{Refusal, RowId, WARNING_SHOWN_FOR};
    use komrade_hq_start::{Outcome, StartView};
    use komrade_hq_theme::bits::HEAD_HEIGHT;
    use komrade_hq_theme::theme;
    use tokio::sync::Semaphore;

    use super::*;
    use crate::follow::Batch;

    /// A window over the fixtures, in memory.
    fn window(cx: &mut TestAppContext) -> (Entity<HqWindow>, VisualTestContext) {
        window_over(Feed::Fixtures, KeptIn::Nowhere, cx)
    }

    /// A window over `feed`, with `kept` as where it is told to keep things.
    fn window_over(
        feed: Feed,
        kept: KeptIn,
        cx: &mut TestAppContext,
    ) -> (Entity<HqWindow>, VisualTestContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            theme::init(cx);
        });
        let mut opened = None;
        let root = cx.add_window(|window, cx| {
            let view = cx.new(|cx| HqWindow::new(feed, kept, window, cx));
            opened = Some(view.clone());
            Root::new(view, window, cx)
        });
        let cx = VisualTestContext::from_window(root.into(), cx);
        cx.run_until_parked();
        (opened.expect("the window opened"), cx)
    }

    #[gpui::test]
    fn a_turn_of_the_wheel_brings_the_next_question_into_the_briefing(cx: &mut TestAppContext) {
        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(1440.), px(860.)));
        cx.simulate_keystrokes("g b");
        cx.run_until_parked();
        let at = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| hq.read(cx).hq.view().questions.place_of_the_selected())
        };
        assert_eq!(at(&mut cx), Some(0));
        let mut turn = |lines: f32| {
            cx.simulate_event(ScrollEvent {
                position: point(px(700.), px(400.)),
                delta: ScrollDelta::Lines(point(0., lines)),
                ..ScrollEvent::default()
            });
            cx.run_until_parked();
            at(&mut cx)
        };
        assert_eq!(turn(-3.), Some(1), "what is below comes");
        assert_eq!(turn(-3.), Some(1), "it is of the same gesture");
    }

    #[gpui::test]
    fn what_i_type_in_the_field_answers_the_question_and_undo_brings_it_back(
        cx: &mut TestAppContext,
    ) {
        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(1440.), px(860.)));
        cx.simulate_keystrokes("g b m");
        cx.run_until_parked();
        cx.simulate_input("1 of them, j");
        cx.run_until_parked();
        let written = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let questions = hq.read(cx).hq.view().questions;
                let here = questions.writing.as_ref().and_then(|it| it.here());
                let words = here.map(|it| it.words.as_str().to_owned());
                (questions.place_of_the_selected(), words)
            })
        };
        let mine = (Some(0), Some("1 of them, j".to_owned()));
        assert_eq!(written(&mut cx), mine);
        // The questions came just now, and what answers rests that long.
        std::thread::sleep(komrade_hq_questions::ANSWERS_REST_FOR.to_std().unwrap());
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(written(&mut cx), (Some(1), Some(String::new())));
        cx.simulate_keystrokes("cmd-z");
        cx.run_until_parked();
        assert_eq!(written(&mut cx), mine);
        let in_the_field = cx.update(|_, cx| hq.read(cx).questions.field().read(cx).value());
        assert_eq!(in_the_field.as_ref(), "1 of them, j");
    }

    #[gpui::test]
    fn a_question_for_later_is_back_a_minute_after_the_machine_woke_when_its_hour_is_over(
        cx: &mut TestAppContext,
    ) {
        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        cx.simulate_keystrokes("g b");
        cx.run_until_parked();
        let later =
            |cx: &mut VisualTestContext| cx.update(|_, cx| hq.read(cx).hq.view().questions.later);
        cx.update(|_, cx| {
            hq.update(cx, |hq, _| {
                let an_hour_ago =
                    Utc::now() - komrade_hq_questions::LATER_IS - TimeDelta::seconds(1);
                let command = komrade_hq_questions::QuestionsCommand::Later;
                let command = Input::Command(Command::Questions(command));
                hq.hq.handle(command, an_hour_ago);
                // The timer stood still with the machine.
                let at = hq.hq.wakes_at().expect("it comes back");
                assert!(at <= Utc::now());
                hq.wakes = Some((at, Task::ready(())));
            });
        });
        assert_eq!(later(&mut cx), 1);
        cx.executor().advance_clock(MINUTE);
        cx.run_until_parked();
        assert_eq!(later(&mut cx), 0);
    }

    #[gpui::test]
    fn a_sketch_in_a_choice_is_code_and_a_link_in_it_opens_and_answers_nothing(
        cx: &mut TestAppContext,
    ) {
        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        cx.simulate_keystrokes("g b");
        cx.run_until_parked();
        let questions = cx.update(|_, cx| hq.read(cx).hq.view().questions.rows.len());
        for _ in 0..questions {
            if cx.debug_bounds("leads-to:0:2-1-code").is_some() {
                break;
            }
            cx.simulate_keystrokes("j");
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        }
        let of = |cx: &mut VisualTestContext, name| cx.debug_bounds(name).expect("it is drawn");
        let long = of(&mut cx, "leads-to:0:1-1-lines");
        let short = of(&mut cx, "leads-to:0:2-1-lines");
        let room = of(&mut cx, "leads-to:0:1-1-code");
        assert!(long.size.width > room.size.width, "no line is broken");
        assert_eq!(long.size.height, short.size.height * 2.);

        let link = of(&mut cx, "leads-to:0:2-0");
        let at = point(link.left() + px(5.), link.center().y);
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
        let opened = cx.opened_url();
        assert_eq!(opened.as_deref(), Some("https://example.com/ports"));
        cx.update(|_, cx| {
            let leaves = &hq.read(cx).hq.view().questions.leaves;
            assert!(leaves.is_none(), "it answered");
        });
    }

    #[gpui::test]
    fn a_sketch_next_to_the_list_begins_at_its_left_whatever_the_one_before_was_scrolled_to(
        cx: &mut TestAppContext,
    ) {
        begins_at_the_left("g h enter", cx);
    }

    #[gpui::test]
    fn a_sketch_in_the_briefing_begins_at_its_left_whatever_the_one_before_was_scrolled_to(
        cx: &mut TestAppContext,
    ) {
        begins_at_the_left("g b", cx);
    }

    /// The briefing with a question about `plan` alone.
    fn briefed_on(plan: String, cx: &mut TestAppContext) -> VisualTestContext {
        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        let named = ItemId::Question(komrade_hq_questions::fixtures::id_of("plan"));
        let open = komrade_hq_questions::fixtures::open_at(Utc::now());
        let mut question = open.into_iter().find(|it| it.question.id == named).unwrap();
        question.question.asked = komrade_hq_questions::Asked::Plan {
            title: komrade_hq_questions::QuestionText::new("Read it"),
            plan: komrade_hq_questions::QuestionText::new(plan),
        };
        cx.update(|_, cx| {
            hq.update(cx, |hq, cx| {
                let open = QuestionsInput::Open(vec![question]);
                hq.hq.handle(Input::Questions(open), Utc::now());
                cx.notify();
            });
        });
        cx.simulate_keystrokes("g b");
        cx.run_until_parked();
        cx
    }

    #[gpui::test]
    fn a_plan_is_drawn_as_markdown_and_the_words_of_its_steps_begin_under_each_other(
        cx: &mut TestAppContext,
    ) {
        let steps = (1..=10).map(|it| format!("{it}. Read **it**\n")).collect();
        let mut cx = briefed_on(steps, cx);
        let names = [
            "steps-0-words",
            "steps-1-words",
            "steps-8-words",
            "steps-9-words",
        ];
        let left = names.map(|it| cx.debug_bounds(it).expect("a step of the plan").left());
        assert_eq!(left, [left[0]; 4]);
    }

    #[gpui::test]
    fn what_is_below_a_step_of_a_plan_begins_under_the_words_of_the_step(cx: &mut TestAppContext) {
        let steps = "1. Split the file:\n   - keep the rest\n     1. and its tests\n\n        ```\n        cargo test\n        ```\n   - [ ] move it\n     > as it is\n2. Done\n\n100. Later\n     - and this";
        let mut cx = briefed_on(steps.to_owned(), cx);
        let below = [
            ("steps-0-words", "steps-1"),
            ("steps-1-words", "steps-2"),
            ("steps-2-words", "steps-3"),
            ("steps-0-words", "steps-4"),
            ("steps-4-words", "steps-5"),
            ("steps-7-words", "steps-8"),
        ];
        let mut left = |it| cx.debug_bounds(it).expect("a block of the plan").left();
        let left = below.map(|(step, block)| (block, left(step), left(block)));
        let elsewhere: Vec<_> = left
            .iter()
            .filter(|(_, step, block)| step != block)
            .collect();
        assert!(elsewhere.is_empty(), "{elsewhere:?}");
    }

    #[gpui::test]
    fn the_texts_of_a_question_share_what_is_drawn_of_them_as_markdown(cx: &mut TestAppContext) {
        let mut shows = |background: String| {
            let scene = fixtures::QuestionsScene::EachKind;
            let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
            let open = komrade_hq_questions::fixtures::open_at(Utc::now());
            let choice = |it: &komrade_hq_questions::OpenQuestion| match &it.question.asked {
                komrade_hq_questions::Asked::Choice { parts } => !parts[0].choices.is_empty(),
                komrade_hq_questions::Asked::Plan { .. }
                | komrade_hq_questions::Asked::Alarm { .. }
                | komrade_hq_questions::Asked::Permission { .. }
                | komrade_hq_questions::Asked::SomethingElse => false,
            };
            let mut question = open.into_iter().find(choice).unwrap();
            let komrade_hq_questions::Asked::Choice { parts } = &mut question.question.asked else {
                unreachable!("it was found by that");
            };
            parts.truncate(1);
            parts[0].text = komrade_hq_questions::QuestionText::new("- Which one?");
            parts[0].more = Some(komrade_hq_questions::QuestionText::new(background));
            parts[0].choices[0].answer = komrade_hq_questions::QuestionText::new("- This one");
            cx.update(|_, cx| {
                hq.update(cx, |hq, cx| {
                    let open = QuestionsInput::Open(vec![question]);
                    hq.hq.handle(Input::Questions(open), Utc::now());
                    cx.notify();
                });
            });
            cx.simulate_keystrokes("g b");
            cx.run_until_parked();
            let lines = ["asks:0-0-words", "answer:0:1-0-words"];
            lines.map(|it| cx.debug_bounds(it).is_some())
        };
        // Empty cells take of the limit and have no height, so the answer stays in sight.
        let columns = |count: usize| format!("|{}\n|{}", " |".repeat(count), "-|".repeat(count));
        assert_eq!(shows(columns(20)), [true, true]);
        assert_eq!(shows(columns(600)), [true, false]);
    }

    /// Scrolls the sketch of one question sideways and goes to the next one, which has its own at the same place.
    fn begins_at_the_left(keys: &str, cx: &mut TestAppContext) {
        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        let open = komrade_hq_questions::fixtures::open_at(Utc::now());
        let named = |name| ItemId::Question(komrade_hq_questions::fixtures::id_of(name));
        let one = open
            .into_iter()
            .find(|it| it.question.id == named("metrics"));
        let one = one.expect("one with a sketch");
        let mut other = one.clone();
        other.question.id = named("other");
        cx.update(|_, cx| {
            hq.update(cx, |hq, cx| {
                let both = QuestionsInput::Open(vec![one, other]);
                hq.hq.handle(Input::Questions(both), Utc::now());
                cx.notify();
            });
        });
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        let at = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| hq.read(cx).hq.view().questions.place_of_the_selected())
        };
        let code = |cx: &mut VisualTestContext| cx.debug_bounds("leads-to:0:1-1-code").unwrap();
        let left = |cx: &mut VisualTestContext| {
            let lines = cx.debug_bounds("leads-to:0:1-1-lines").unwrap();
            lines.left() - code(cx).left()
        };
        let (first, begins) = (at(&mut cx), left(&mut cx));
        let position = code(&mut cx).center();
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(-60.), px(0.))),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        assert!(left(&mut cx) < begins, "it is scrolled");

        cx.simulate_keystrokes("j");
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_ne!(at(&mut cx), first);
        assert_eq!(left(&mut cx), begins);
    }

    #[gpui::test]
    fn the_code_of_a_question_opens_with_space_and_its_numbers_stay_when_it_scrolls(
        cx: &mut TestAppContext,
    ) {
        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        cx.simulate_keystrokes("g b");
        cx.run_until_parked();
        let questions = cx.update(|_, cx| hq.read(cx).hq.view().questions.rows.len());
        for _ in 0..questions {
            if cx.debug_bounds("the-code").is_some() {
                break;
            }
            cx.simulate_keystrokes("j");
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        }
        let of = |cx: &mut VisualTestContext, name| {
            cx.run_until_parked();
            cx.debug_bounds(name).expect("it is drawn")
        };
        let (line, numbers) = (of(&mut cx, "code-line"), of(&mut cx, "code-numbers"));
        of(&mut cx, "the-code-was-cleaned");
        cx.simulate_keystrokes("right right");
        let scrolled = of(&mut cx, "code-line");
        assert!(scrolled.left() < line.left(), "it is wider than its room");
        assert_eq!(of(&mut cx, "code-numbers"), numbers);
        cx.simulate_keystrokes("left left left");
        assert_eq!(of(&mut cx, "code-line"), line);

        cx.simulate_keystrokes("space");
        let all = of(&mut cx, "code-numbers").size.height;
        assert!(all > numbers.size.height);
        let first = of(&mut cx, "the-rest-of-the-code");
        cx.simulate_click(first.center(), gpui::Modifiers::default());
        assert_eq!(of(&mut cx, "code-numbers").size, numbers.size);
    }

    #[gpui::test]
    fn a_question_in_decided_is_deleted_once_i_said_that_i_mean_it(cx: &mut TestAppContext) {
        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        cx.simulate_keystrokes("g h a enter");
        cx.run_until_parked();
        let rows = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| hq.read(cx).hq.view().questions.rows.len())
        };
        let before = rows(&mut cx);
        let presses = |keys: &str, cx: &mut VisualTestContext| {
            std::thread::sleep(komrade_hq_questions::ANSWERS_REST_FOR.to_std().unwrap());
            cx.simulate_keystrokes(keys);
        };
        presses("backspace backspace", &mut cx);
        presses("enter", &mut cx);
        cx.run_until_parked();
        assert_eq!(rows(&mut cx), before);
        presses("backspace tab", &mut cx);
        presses("enter", &mut cx);
        cx.run_until_parked();
        assert_eq!(rows(&mut cx), before - 1);
    }

    /// Turns the wheel over the question to the next one.
    fn turns_to_the_next(cx: &mut VisualTestContext) {
        cx.simulate_event(ScrollEvent {
            position: point(px(700.), px(400.)),
            delta: ScrollDelta::Lines(point(0., -3.)),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
    }

    /// Which question I am at in the Briefing, and what stands in the field.
    fn at_and_in_the_field(
        hq: &Entity<HqWindow>,
        cx: &mut VisualTestContext,
    ) -> (Option<usize>, String) {
        cx.run_until_parked();
        cx.update(|_, cx| {
            let window = hq.read(cx);
            let words = window.questions.field().read(cx).value();
            let at = window.hq.view().questions.place_of_the_selected();
            (at, words.to_string())
        })
    }

    #[gpui::test]
    fn a_draft_stays_with_its_question_when_the_wheel_brings_the_next_one(cx: &mut TestAppContext) {
        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(1440.), px(860.)));
        cx.simulate_keystrokes("g b m");
        cx.run_until_parked();
        cx.simulate_input("not yet");
        cx.simulate_keystrokes("escape");
        let draft = (Some(0), "not yet".to_owned());
        assert_eq!(at_and_in_the_field(&hq, &mut cx), draft);

        turns_to_the_next(&mut cx);
        let next = (Some(1), String::new());
        assert_eq!(at_and_in_the_field(&hq, &mut cx), next);
        cx.simulate_keystrokes("k");
        assert_eq!(at_and_in_the_field(&hq, &mut cx), draft);
    }

    #[gpui::test]
    fn words_that_were_not_sent_are_back_in_the_field_of_their_question(cx: &mut TestAppContext) {
        use komrade_hq_questions::AnswerOutcome;

        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(1440.), px(860.)));
        cx.simulate_keystrokes("g b m");
        cx.run_until_parked();
        cx.simulate_input("not yet");
        std::thread::sleep(komrade_hq_questions::ANSWERS_REST_FOR.to_std().unwrap());
        cx.simulate_keystrokes("enter k");
        let sent = (Some(0), String::new());
        assert_eq!(at_and_in_the_field(&hq, &mut cx), sent);

        let left = Utc::now() + komrade_hq_questions::LEAVES_AFTER;
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let effects = hq.hq.handle(Input::TimePassed, left).into_iter();
                let mut asked = effects.filter_map(|effect| match effect {
                    Effect::Answer { question, .. } => Some(question),
                    _ => None,
                });
                let came = QuestionsInput::Came {
                    question: asked.next().expect("it leaves"),
                    outcome: AnswerOutcome::NotAsked {
                        reason: "no daemon answers".to_owned(),
                    },
                };
                hq.arrive(Input::Questions(came), left, window, cx);
            });
        });
        let back = (Some(0), "not yet".to_owned());
        assert_eq!(at_and_in_the_field(&hq, &mut cx), back);
    }

    /// Says something where the clocks of this machine change alone.
    #[test]
    fn a_moment_is_written_with_the_offset_that_this_machine_had_then() {
        for moment in ["2026-01-15T12:00:00Z", "2026-07-15T12:00:00Z"] {
            let moment: chrono::DateTime<Utc> = moment.parse().unwrap();
            let here = moment.with_timezone(&Local).naive_local();
            assert_eq!(zone().at(moment).naive_local(), here);
        }
    }

    /// Where what is about to leave has little room, and where it has much.
    const SMALL_AND_LARGE: [(f32, f32); 2] = [(1000., 700.), (1440., 860.)];

    /// How wide `name` is in a window of that size.
    fn wide_at(
        cx: &mut VisualTestContext,
        (width, height): (f32, f32),
        name: &'static str,
    ) -> Pixels {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        cx.debug_bounds(name).expect("it is drawn").size.width
    }

    /// Where the "+" after the tabs begins in a window of each of these sizes.
    fn new_tab_in_each(cx: &mut VisualTestContext) -> [Pixels; 2] {
        SMALL_AND_LARGE.map(|(width, height)| {
            cx.simulate_resize(size(px(width), px(height)));
            cx.run_until_parked();
            cx.debug_bounds("new tab").expect("it is drawn").left()
        })
    }

    /// Answers a question and goes back to the workspace while that is held.
    fn answers_and_goes_back(cx: &mut VisualTestContext) {
        cx.simulate_keystrokes("g h enter");
        cx.run_until_parked();
        // The questions came just now, and what answers rests that long.
        std::thread::sleep(komrade_hq_questions::ANSWERS_REST_FOR.to_std().unwrap());
        cx.simulate_keystrokes("1");
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("undo what leaves").is_none(),
            "its row says it"
        );
        cx.simulate_keystrokes("escape escape");
        cx.run_until_parked();
    }

    /// Makes the window narrower and narrower while an answer is held.
    fn undo_stays_and_the_question_is_cut_first(cx: &mut VisualTestContext) {
        let mut widest_answer = px(0.);
        for width in [1440., 1100., 1000., 900., 720.] {
            cx.simulate_resize(size(px(width), px(860.)));
            cx.run_until_parked();
            let mut bounds = |name| cx.debug_bounds(name).expect("it is drawn");
            let (undo, answer) = (bounds("undo what leaves"), bounds("what i said"));
            assert!(
                undo.right() <= px(width) && undo.bottom() <= px(HEAD_HEIGHT),
                "{width}: {undo:?}"
            );
            widest_answer = widest_answer.max(answer.size.width);
            if let Some(question) = cx.debug_bounds("what it answers") {
                assert!(question.size.width >= px(60.), "{width}: it can be read");
                assert_eq!(
                    answer.size.width, widest_answer,
                    "{width}: the question is cut first"
                );
            }
        }
    }

    /// It measures text with the fonts of the app, as a picture does: this is what the window looks like.
    #[gpui::test]
    fn what_is_about_to_leave_is_said_over_the_workspace_and_a_click_takes_it_back(
        cx: &mut TestAppContext,
    ) {
        let fonts = Arc::new(gpui_apple::AppleTextSystem::new());
        let mut app = TestAppContext::build_with_text_system(cx.dispatcher.clone(), None, fonts);
        let feed = Feed::FixturesQuestions(fixtures::QuestionsScene::EachKind);
        let (hq, mut cx) = window_over(feed, KeptIn::Nowhere, &mut app);
        let before = new_tab_in_each(&mut cx);
        answers_and_goes_back(&mut cx);
        assert_eq!(new_tab_in_each(&mut cx), before, "no tab moves");
        let [small, large] = SMALL_AND_LARGE.map(|it| wide_at(&mut cx, it, "what i said"));
        assert_eq!(small, large, "it is whole in the small window too");
        undo_stays_and_the_question_is_cut_first(&mut cx);

        let undo = cx.debug_bounds("undo what leaves").expect("it is drawn");
        cx.simulate_click(undo.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        let leaves = cx.update(|_, cx| hq.read(cx).hq.view().questions.leaves.clone());
        assert_eq!(leaves, None);
        assert!(cx.debug_bounds("undo what leaves").is_none());
    }

    /// It measures text with the font that gpui has for tests, in which every character is as wide as an `m`. So the tab is
    /// wider than in the app, as one with a longer name is there, and the bar of the small window has too little room.
    #[gpui::test]
    fn a_long_tab_gives_way_after_the_words_of_the_time_and_before_what_i_said(
        cx: &mut TestAppContext,
    ) {
        let feed = Feed::FixturesQuestions(fixtures::QuestionsScene::EachKind);
        let (_hq, mut cx) = window_over(feed, KeptIn::Nowhere, cx);
        let [before, _] = new_tab_in_each(&mut cx);
        answers_and_goes_back(&mut cx);
        let [after, _] = new_tab_in_each(&mut cx);
        assert!(after < before, "the tab is as wide as before: {after:?}");
        let mut widths = |name| SMALL_AND_LARGE.map(|it| wide_at(&mut cx, it, name));
        let [short, whole] = widths("when it leaves");
        assert!(short < whole, "the time has its words still: {short:?}");
        let [small, large] = widths("what i said");
        assert_eq!(small, large, "what I said is whole");
        undo_stays_and_the_question_is_cut_first(&mut cx);
    }

    #[gpui::test]
    fn the_rest_of_a_sentence_stays_in_the_field_when_its_question_ends(cx: &mut TestAppContext) {
        let scene = fixtures::QuestionsScene::EachKind;
        let (hq, mut cx) = window_over(Feed::FixturesQuestions(scene), KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(1440.), px(860.)));
        cx.simulate_keystrokes("g h enter m");
        cx.run_until_parked();
        cx.simulate_input("do not ");
        cx.run_until_parked();
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let now = Utc::now();
                let mut open = komrade_hq_questions::fixtures::open_at(now);
                let at = hq.hq.view().questions.selected.clone();
                open.retain(|it| Some(&it.question.id) != at.as_ref());
                let ended = komrade_hq_questions::QuestionsInput::Open(open);
                hq.arrive(Input::Questions(ended), now, window, cx);
            });
        });
        cx.run_until_parked();
        std::thread::sleep(komrade_hq_questions::ANSWERS_REST_FOR.to_std().unwrap());
        cx.simulate_input("touch the old table, just 1");
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();

        cx.update(|_, cx| {
            let hq = hq.read(cx);
            let words = hq.questions.field().read(cx).value();
            assert_eq!(words.as_ref(), "do not touch the old table, just 1");
            assert_eq!(hq.hq.view().front, Screen::Questions);
            assert_eq!(hq.hq.view().questions.place_of_the_selected(), Some(0));
        });
    }

    #[gpui::test]
    fn a_palette_that_a_message_closes_gives_the_keys_back_to_the_window(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        cx.simulate_keystrokes("u");
        cx.update(|window, cx| {
            let hq = hq.read(cx);
            assert_eq!(hq.hq.focus(), Focus::Menu);
            assert!(hq.palette.has_the_keys(window, cx));
        });

        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let now = Utc::now();
                let without_the_line = Input::Review(fixtures::snapshot_without_project_at(now));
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
    fn the_question_whether_a_workspace_ends_has_the_keys_and_enter_keeps_it(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        let ask = |cx: &mut VisualTestContext| {
            cx.simulate_keystrokes("cmd-k");
            cx.simulate_input("links");
            cx.simulate_keystrokes("enter cmd-k");
            cx.simulate_input("remove the workspace");
            cx.simulate_keystrokes("enter");
        };
        let at = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let question = hq.read(cx).hq.view().question?;
                Some(question.answers[question.at].answer)
            })
        };
        ask(&mut cx);
        assert_eq!(at(&mut cx), Some(Answer::Close));
        cx.simulate_keystrokes("tab");
        assert_eq!(at(&mut cx), Some(Answer::End));
        cx.simulate_keystrokes("tab enter");

        assert_eq!(at(&mut cx), None);
        cx.update(|_, cx| {
            let view = hq.read(cx).hq.view();
            assert_ne!(view.focus, Focus::Menu);
            assert!(view.toasts.is_empty(), "nothing was asked of the daemon");
        });
    }

    #[gpui::test]
    fn a_long_question_scrolls_by_the_arrows_with_its_answers_in_sight_in_a_low_window(
        cx: &mut TestAppContext,
    ) {
        let much = Feed::FixturesEnding(fixtures::Ending::HoldsMuch);
        let (hq, mut cx) = window_over(much, KeptIn::Nowhere, cx);
        let height = px(400.);
        cx.simulate_resize(size(px(1200.), height));
        cx.simulate_keystrokes("cmd-k");
        cx.simulate_input("links");
        cx.simulate_keystrokes("enter cmd-k");
        cx.simulate_input("remove the workspace");
        cx.simulate_keystrokes("enter tab enter");
        cx.run_until_parked();
        let last = cx.update(|_, cx| {
            let question = hq.read(cx).hq.view().question.expect("it asks again");
            assert_eq!(question.answers[1].title, "Remove and lose all 12");
            question.holds.len() - 1
        });
        let last: &'static str = format!("held:{last}").leak();
        let is_in_sight = |cx: &mut VisualTestContext, name| {
            let says = cx.debug_bounds("what it says").expect("it is drawn");
            let held = cx.debug_bounds(name).expect("it is drawn");
            held.top() >= says.top() && held.bottom() <= says.bottom()
        };
        let end = cx.debug_bounds("End").expect("it is an answer");
        assert!(end.bottom() < height, "{end:?}");
        assert!(!is_in_sight(&mut cx, last));

        for _ in 0..30 {
            cx.simulate_keystrokes("down");
        }
        assert!(is_in_sight(&mut cx, last));
        cx.update(|_, cx| {
            let question = hq.read(cx).hq.view().question.expect("it is open");
            assert_eq!(question.answers[question.at].answer, Answer::Close);
        });

        for _ in 0..30 {
            cx.simulate_keystrokes("up");
        }
        assert!(!is_in_sight(&mut cx, last));
    }

    #[gpui::test]
    fn a_toast_leaves_the_end_of_an_open_dialog_and_the_answers_of_a_question_free_in_a_low_window(
        cx: &mut TestAppContext,
    ) {
        let much = Feed::FixturesEnding(fixtures::Ending::HoldsMuch);
        let (hq, mut cx) = window_over(much, KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(800.), px(400.)));
        let toast: &'static str = cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let chosen = ["u", "enter"].map(|key| {
                    let command = hq.hq.command_for(key).expect("the key runs a command");
                    hq.hq.handle(Input::Command(command), Utc::now())
                });
                let [_, asked] = chosen;
                let [Effect::AdoptWorktree { row, .. }] = asked.as_slice() else {
                    panic!("the worktree is adopted, and nothing else: {asked:?}");
                };
                let row = row.clone();
                let reason = "git does not answer".to_owned();
                let outcome = AdoptionOutcome::Refused { reason };
                hq.arrive(Input::Adoption { row, outcome }, Utc::now(), window, cx);
                let id = hq.hq.view().toasts[0].id.as_u64();
                format!("toast:{id}").leak()
            })
        });
        cx.run_until_parked();
        let below = cx.debug_bounds(toast).expect("it is drawn");
        assert!(below.top() > px(200.), "{below:?}");

        cx.simulate_keystrokes("n");
        cx.run_until_parked();
        cx.update(|_, cx| assert!(hq.read(cx).hq.view().start.is_some(), "it is open"));
        let above = cx.debug_bounds(toast).expect("it is still there");
        assert!(above.top() < px(20.), "{above:?}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds(toast), Some(below), "the dialog is closed");

        cx.simulate_keystrokes("cmd-k");
        cx.simulate_input("links");
        cx.simulate_keystrokes("enter cmd-k");
        cx.simulate_input("remove the workspace");
        cx.simulate_keystrokes("enter tab enter");
        cx.run_until_parked();

        let end = cx.debug_bounds("End").expect("it is an answer");
        let above = cx.debug_bounds(toast).expect("it is still there");
        assert!(above.top() < px(20.), "{above:?}");
        assert!(!above.intersects(&end), "{above:?} is over {end:?}");
    }

    #[gpui::test]
    fn a_menu_runs_a_command_of_the_shell_and_is_grey_while_something_is_open(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.update(|_, cx| menu_bar::install(cx));
        let offered = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                [
                    window.is_action_available(&menu_bar::Refresh, cx),
                    window.is_action_available(&menu_bar::DisplayOptions, cx),
                ]
            })
        };
        assert_eq!(offered(&mut cx), [true, true]);

        cx.dispatch_action(menu_bar::DisplayOptions);
        cx.update(|_, cx| {
            let palette = hq.read(cx).hq.view().palette.expect("it is open");
            assert_eq!(palette.page, Page::DISPLAY_OPTIONS);
        });
        assert_eq!(offered(&mut cx), [false, false]);

        cx.simulate_keystrokes("escape");
        assert_eq!(offered(&mut cx), [true, true]);
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                hq.arrive(Input::StreamEnded, Utc::now(), window, cx);
            });
        });
        assert_eq!(offered(&mut cx), [false, true], "nobody can be asked");
    }

    #[gpui::test]
    fn a_click_on_the_header_of_a_hunk_opens_the_file_whole_and_the_key_goes_back(
        cx: &mut TestAppContext,
    ) {
        use komrade_hq_change::{ChangeView, Extent};

        let (hq, mut cx) = with_the_code(cx);
        let extent = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| match hq.read(cx).hq.view().change {
                ChangeView::Files(files) => files.code.head().map(|head| head.extent),
                _ => None,
            })
        };
        assert_eq!(extent(&mut cx), Some(Extent::Changes));

        let header = cx.debug_bounds("hunk:0").expect("the first hunk").center();
        click(&mut cx, header, 1);
        assert_eq!(extent(&mut cx), Some(Extent::Whole));

        cx.simulate_keystrokes("w");
        assert_eq!(extent(&mut cx), Some(Extent::Changes));
    }

    #[gpui::test]
    fn the_command_of_a_first_shell_takes_what_i_type_once_i_click_it(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        cx.simulate_keystrokes("n tab enter down");
        cx.run_until_parked();
        let field = cx.debug_bounds("the command").expect("a shell has one");
        click(&mut cx, field.center(), 1);
        cx.run_until_parked();
        cx.simulate_input("npm start");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let Some(StartView::Form(form)) = hq.read(cx).hq.view().start else {
                panic!("the dialog is open");
            };
            assert_eq!(form.sessions, None, "the list is closed");
            assert_eq!(form.session.hint, "runs npm start");
            assert_eq!(form.input, "");
        });
    }

    #[gpui::test]
    fn the_dialog_that_starts_work_has_the_keys_until_it_closes(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        cx.simulate_keystrokes("n");
        cx.simulate_input("jumpn");
        cx.run_until_parked();
        let form = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| match hq.read(cx).hq.view().start {
                Some(StartView::Form(form)) => Some(form.as_ref().clone()),
                _ => None,
            })
        };
        let open = form(&mut cx).expect("the dialog is open");
        assert_eq!(open.input, "jumpn", "no letter is a command of the list");
        assert!(open.makes.is_some());

        // The list takes the letters that I type, and gives the keys back to the input.
        cx.simulate_keystrokes("shift-tab shift-tab enter");
        cx.simulate_input("0.21");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let open = form(&mut cx).expect("the dialog is open");
        assert_eq!(open.project, "gadgets/0.21");
        cx.simulate_input("s");
        cx.run_until_parked();
        assert_eq!(form(&mut cx).map(|it| it.input), Some("jumpns".to_owned()));

        cx.simulate_keystrokes("escape");
        assert_eq!(form(&mut cx), None);
        cx.update(|window, cx| {
            let hq = hq.read(cx);
            assert_eq!(hq.hq.focus(), Focus::Commands);
            assert!(hq.focus.is_focused(window));
        });
    }

    #[gpui::test]
    fn what_i_type_in_the_palette_searches_it_and_its_keys_go_through_it(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        cx.simulate_keystrokes("/ cmd-k");
        cx.simulate_input("list");
        cx.run_until_parked();
        let shown = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let shown = hq.read(cx).hq.view().palette?;
                Some((shown.query.clone(), shown.at))
            })
        };
        assert_eq!(shown(&mut cx), Some(("list".to_owned(), Some(0))));
        cx.simulate_keystrokes("down");
        assert_eq!(shown(&mut cx), Some(("list".to_owned(), Some(1))));

        cx.simulate_keystrokes("cmd-k");
        assert_eq!(shown(&mut cx), None);
        cx.update(|window, cx| {
            let hq = hq.read(cx);
            assert_eq!(hq.hq.focus(), Focus::Text);
            assert!(hq.inbox.has_the_keys(window, cx));
        });

        cx.simulate_keystrokes("cmd-k");
        assert_eq!(shown(&mut cx), Some((String::new(), Some(0))));
        cx.simulate_keystrokes("escape");
        assert_eq!(shown(&mut cx), None);
    }

    #[gpui::test]
    fn a_file_is_found_from_a_session_and_what_was_not_looked_through_is_said_under_the_lines(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.simulate_keystrokes("t cmd-p");
        cx.simulate_input("docs md");
        cx.run_until_parked();
        let (first, last) = ("api.md", "start.md");
        for line in [first, last] {
            assert!(cx.debug_bounds(line).is_some(), "{line}");
        }
        assert_eq!(cx.debug_bounds("palette note"), None);

        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let side = hq.hq.view().side.row.clone().expect("a workspace is open");
                let worktree = side.as_str().trim_start_matches("worktree:").to_owned();
                let refusal = Refusal::Unreachable;
                let refused = Input::FilesRefused { worktree, refusal };
                hq.arrive(refused, Utc::now(), window, cx);
            });
        });
        cx.run_until_parked();
        let last = cx.debug_bounds(last).expect("it stays");
        let note = cx.debug_bounds("palette note").expect("it is said");
        assert!(note.top() >= last.bottom());

        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let view = hq.read(cx).hq.view();
            assert_eq!(view.focus, Focus::Session, "the keys are where they were");
            let row = view.side.at.and_then(|at| view.side.tree.rows.get(at));
            assert!(matches!(row, Some(TreeRow::Unchanged(file)) if file.name == "start.md"));
        });
    }

    #[gpui::test]
    fn no_key_reaches_what_is_behind_the_palette_or_the_list_of_every_key(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        let inbox =
            |cx: &mut VisualTestContext| cx.update(|_, cx| hq.read(cx).hq.view().inbox.clone());
        let behind = inbox(&mut cx);
        for tab in ["tab", "shift-tab", "ctrl-tab"] {
            cx.simulate_keystrokes("cmd-k");
            cx.simulate_keystrokes(tab);
            cx.simulate_input("rel");
            cx.run_until_parked();
            cx.update(|window, cx| {
                let hq = hq.read(cx);
                assert!(hq.palette.has_the_keys(window, cx), "{tab}");
                let palette = hq.hq.view().palette.expect("it is open");
                assert_eq!(palette.query, "rel", "{tab}");
            });
            cx.simulate_keystrokes("escape");
            assert_eq!(inbox(&mut cx), behind, "{tab}");

            // The worktrees of a project, a page of its own.
            cx.simulate_keystrokes("u");
            cx.simulate_keystrokes(tab);
            cx.simulate_keystrokes("j escape");
            assert_eq!(inbox(&mut cx), behind, "{tab}");

            cx.simulate_keystrokes("?");
            cx.simulate_keystrokes(tab);
            cx.simulate_keystrokes("j / \\ g i t cmd-] x");
            assert_eq!(inbox(&mut cx), behind, "{tab}");
            cx.update(|_, cx| {
                let view = hq.read(cx).hq.view();
                assert!(view.keys.is_some(), "{tab}");
                assert_eq!(view.list, Panel::Shown, "{tab}");
            });
            cx.simulate_keystrokes("escape");
        }
    }

    #[gpui::test]
    fn a_key_that_comes_while_the_keys_are_behind_the_palette_brings_them_back(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.simulate_keystrokes("cmd-k");
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| hq.inbox.take_the_keys(window, cx));
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("r e l");
        cx.update(|window, cx| {
            let hq = hq.read(cx);
            assert!(hq.palette.has_the_keys(window, cx));
            assert_eq!(hq.hq.view().inbox.search, None);
            let palette = hq.hq.view().palette.expect("it is open");
            assert_eq!(palette.query, "el");
        });
    }

    #[gpui::test]
    fn the_menu_of_the_plus_takes_what_i_type_and_a_click_beside_it_closes_it_alone(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.simulate_keystrokes("t cmd-t");
        cx.simulate_input("changes");
        cx.run_until_parked();
        cx.update(|window, cx| {
            let hq = hq.read(cx);
            assert!(hq.palette.has_the_keys(window, cx));
            let menu = hq.hq.view().palette.expect("it is open");
            assert_eq!((menu.page.clone(), menu.lines.len()), (Page::NEW_TAB, 1));
        });
        cx.simulate_keystrokes("enter");
        cx.update(|_, cx| {
            let view = hq.read(cx).hq.view();
            assert_eq!(view.tabs.front(), Some(&Tab::Changes));
            assert_eq!(view.focus, Focus::Tab);
        });

        cx.simulate_keystrokes("cmd-t");
        cx.run_until_parked();
        let in_the_list = point(px(100.), px(300.));
        let before = cx.update(|_, cx| hq.read(cx).hq.view().inbox.clone());
        cx.simulate_click(in_the_list, gpui::Modifiers::default());
        cx.update(|_, cx| {
            let view = hq.read(cx).hq.view();
            assert_eq!(view.palette, None);
            assert_eq!(*view.inbox, before, "the click only closed it");
            assert_eq!(view.focus, Focus::Tab);
        });
    }

    #[gpui::test]
    fn the_menu_of_a_session_has_the_keys_and_gives_them_back_to_it(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        let session = fixtures::first_session();
        let at = komrade_hq_shell::MenuAt::Button;
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let open = ShellCommand::OpenSessionMenu { session, at };
                hq.command(Command::Shell(open), window, cx);
            });
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("tab j up enter");
        cx.update(|window, cx| {
            let hq = hq.read(cx);
            assert!(hq.focus.is_focused(window));
            let menu = hq.hq.view().session_menu.expect("it is open");
            assert!(menu.asks.is_some(), "it asks first");
        });
        cx.simulate_keystrokes("escape");
        cx.update(|window, cx| {
            let hq = hq.read(cx);
            assert_eq!(hq.hq.view().session_menu, None);
            assert!(hq.terminal.has_the_keys(window));
        });
    }

    /// Clicks at `position`, as the click of this number in a row there.
    fn click(cx: &mut VisualTestContext, position: gpui::Point<Pixels>, click_count: usize) {
        let (button, modifiers) = (gpui::MouseButton::Left, gpui::Modifiers::default());
        cx.simulate_event(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        });
        cx.run_until_parked();
    }

    fn at_the_journal(cx: &mut TestAppContext) -> (Entity<HqWindow>, VisualTestContext) {
        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1440.), px(600.)));
        let place = Command::Shell(ShellCommand::Show(Screen::Journal));
        cx.update(|window, cx| hq.update(cx, |hq, cx| hq.command(place, window, cx)));
        cx.run_until_parked();
        (hq, cx)
    }

    fn journal(
        hq: &Entity<HqWindow>,
        cx: &mut VisualTestContext,
    ) -> komrade_hq_journal::JournalView {
        cx.update(|_, cx| hq.read(cx).hq.view().journal.clone())
    }

    /// The first line of the entry that is the newest of the fixtures, and is a fact.
    const NEWEST_FACT: &str = "entry:4781";

    #[gpui::test]
    fn a_click_opens_an_entry_of_the_journal_and_the_next_one_closes_it(cx: &mut TestAppContext) {
        let (hq, mut cx) = at_the_journal(cx);
        assert_eq!(cx.debug_bounds("open-entry"), None);
        let row = cx.debug_bounds(NEWEST_FACT).expect("the newest is drawn");
        click(&mut cx, row.center(), 1);
        assert!(journal(&hq, &mut cx).open().is_some());
        let open = cx.debug_bounds("open-entry").expect("it is drawn");
        let row = cx.debug_bounds(NEWEST_FACT).expect("the list stays");
        assert!(row.right() <= open.left(), "{row:?} {open:?}");
        click(&mut cx, row.center(), 1);
        assert!(journal(&hq, &mut cx).open().is_none());
    }

    #[gpui::test]
    fn a_click_on_a_line_of_a_conversation_opens_it_and_a_way_leads_out(cx: &mut TestAppContext) {
        let (hq, mut cx) = at_the_journal(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        let entries = journal(&hq, &mut cx).entries.expect("the fixtures");
        let reply = entries.iter().find(|it| {
            let replies = komrade_journal_client::RepliesTo::Message {
                id: "msg-7f3a9c-817".parse().expect("a message"),
            };
            matches!(&it.kind, komrade_journal_client::Kind::MessageSent { replies_to, .. } if *replies_to == replies)
        });
        let press =
            komrade_hq_journal::JournalCommand::Press(reply.expect("the fixtures have one").number);
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| hq.command(Command::Journal(press), window, cx))
        });
        cx.run_until_parked();

        let view = journal(&hq, &mut cx);
        let open = view.open().expect("it is open");
        let first = open.conversation.as_ref().expect("it has one").lines[0]
            .entry
            .number;
        let selector: &'static str = format!("said-{first}").leak();
        let line = cx.debug_bounds(selector).expect("it is drawn");
        click(&mut cx, line.center(), 1);
        assert_eq!(
            journal(&hq, &mut cx)
                .open()
                .expect("it is open")
                .entry
                .number,
            first
        );

        let way = cx.debug_bounds("go-to-the-workspace").expect("it is drawn");
        click(&mut cx, way.center(), 1);
        let front = cx.update(|_, cx| hq.read(cx).hq.view().front);
        assert_eq!(front, Screen::Workspace);
    }

    #[gpui::test]
    fn a_message_of_the_journal_opens_its_safehouse_to_read_with_no_field(cx: &mut TestAppContext) {
        let (hq, mut cx) = at_the_journal(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        let entries = journal(&hq, &mut cx).entries.expect("the fixtures");
        let sent = entries.iter().find(|it| {
            let id = "msg-7f3a9c-817".parse().expect("a message");
            matches!(&it.subject, Some(komrade_journal_client::Subject::Message { id: of, .. }) if *of == id)
        });
        let press =
            komrade_hq_journal::JournalCommand::Press(sent.expect("the fixtures have one").number);
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| hq.command(Command::Journal(press), window, cx))
        });
        cx.run_until_parked();
        let way = cx.debug_bounds("go-to-the-safehouse").expect("it is drawn");
        click(&mut cx, way.center(), 1);

        let writing = cx.update(|_, cx| {
            let view = hq.read(cx).hq.view();
            assert_eq!(view.front, Screen::WalkieTalkie);
            view.mail.open.as_ref().map(|it| it.writing)
        });
        assert_eq!(writing, Some(komrade_hq_mail::Writing::ReadOnly));
        assert!(
            cx.debug_bounds("field:none").is_some(),
            "it says that I only read"
        );
    }

    #[gpui::test]
    fn where_it_was_has_room_in_a_small_window_without_an_open_entry(cx: &mut TestAppContext) {
        let (hq, mut cx) = at_the_journal(cx);
        let entries = journal(&hq, &mut cx).entries.expect("the fixtures");
        let numbers: Vec<u64> = entries.iter().map(|it| it.number.get()).collect();
        for width in [1000., 1100., 1200., 1300., 1440.] {
            cx.simulate_resize(size(px(width), px(1200.)));
            cx.run_until_parked();
            let mut in_sight = 0;
            for number in &numbers {
                let mut bounds = |part: &str| {
                    let selector: &'static str = format!("{part}:{number}").leak();
                    cx.debug_bounds(selector)
                };
                let row = bounds("entry").expect("every one is drawn");
                let what = bounds("what").expect("it says what happened");
                assert!(what.right() <= row.right(), "{number} at {width}: {what:?}");
                assert!(what.size.width > px(40.), "{number} at {width}: {what:?}");
                if let Some(place) = bounds("where") {
                    in_sight += 1;
                    let both = format!("{number} at {width}: {what:?} {place:?}");
                    assert!(place.size.width >= px(160.), "{both}");
                    assert!(what.right() <= place.left(), "{both}");
                    assert!(place.right() <= row.right(), "{both}");
                }
            }
            assert!(in_sight > 0, "at {width}");
        }
    }

    #[gpui::test]
    fn what_happened_stays_in_its_column_next_to_an_open_entry(cx: &mut TestAppContext) {
        let (hq, mut cx) = at_the_journal(cx);
        let row = cx.debug_bounds(NEWEST_FACT).expect("the newest is drawn");
        click(&mut cx, row.center(), 1);
        let entries = journal(&hq, &mut cx).entries.expect("the fixtures");
        let numbers: Vec<u64> = entries.iter().map(|it| it.number.get()).collect();
        for width in [1000., 1100., 1200., 1300., 1440.] {
            cx.simulate_resize(size(px(width), px(1200.)));
            cx.run_until_parked();
            let open = cx.debug_bounds("open-entry").expect("it is open");
            // How many say where, and in their own line.
            let mut in_sight = 0;
            for number in &numbers {
                let mut bounds = |part: &str| {
                    let selector: &'static str = format!("{part}:{number}").leak();
                    cx.debug_bounds(selector)
                };
                let row = bounds("entry").expect("every one is drawn");
                let what = bounds("what").expect("it says what happened");
                assert!(what.right() <= open.left(), "{number} at {width}: {what:?}");
                assert!(what.size.width > px(40.), "{number} at {width}: {what:?}");
                let place = bounds("where").filter(|it| it.top() < row.bottom());
                if let Some(place) = place {
                    in_sight += 1;
                    assert!(
                        what.right() <= place.left(),
                        "{number} at {width}: {what:?} {place:?}"
                    );
                }
            }
            assert_eq!(in_sight > 0, width >= 1200., "at {width}");
        }
    }

    #[gpui::test]
    fn the_journal_is_filtered_in_its_field_and_by_the_columns(cx: &mut TestAppContext) {
        use komrade_hq_journal::{Choice, Column, Topic};

        let (hq, mut cx) = at_the_journal(cx);
        let count =
            |cx: &mut VisualTestContext| journal(&hq, cx).entries.expect("the fixtures").len();
        let all = count(&mut cx);
        cx.simulate_keystrokes("/");
        cx.simulate_input("sent a");
        cx.run_until_parked();
        assert_eq!(journal(&hq, &mut cx).filter.words, "sent a");
        assert!(count(&mut cx) < all);
        cx.simulate_keystrokes("escape escape");
        assert_eq!(count(&mut cx), all);
        cx.update(|_, cx| assert_eq!(hq.read(cx).hq.focus(), Focus::Tab));

        for width in [1000., 1440.] {
            cx.simulate_resize(size(px(width), px(600.)));
            cx.run_until_parked();
            for name in ["column:Who", "column:What", "column:Where"] {
                let column = cx.debug_bounds(name).expect("it is drawn");
                click(&mut cx, column.center(), 1);
                let line = cx.debug_bounds("drop-down-line:1").expect("it is open");
                assert!(line.top() > column.top(), "{name} at {width}");
                assert!(line.right() <= px(width), "{name} at {width}: {line:?}");
                // A press beside it closes it, and does nothing else.
                click(&mut cx, column.center(), 1);
                assert_eq!(
                    cx.debug_bounds("drop-down-line:1"),
                    None,
                    "{name} at {width}"
                );
            }
        }

        let column = cx.debug_bounds("column:What").expect("it is drawn");
        click(&mut cx, column.center(), 1);
        let line = cx.debug_bounds("drop-down-line:1").expect("it is open");
        click(&mut cx, line.center(), 1);
        let chosen = journal(&hq, &mut cx).filter.chosen(Column::What);
        assert_eq!(chosen, Some(Choice::What(Topic::Agents)));
        assert!(count(&mut cx) < all);
        let everything = cx.debug_bounds("shown:Everything").expect("it is drawn");
        click(&mut cx, everything.center(), 1);
        cx.simulate_keystrokes("escape");
        assert!(count(&mut cx) > all);
    }

    #[gpui::test]
    fn a_choice_of_where_is_seen_and_ended_next_to_an_open_entry(cx: &mut TestAppContext) {
        use komrade_hq_journal::Column;

        let (hq, mut cx) = at_the_journal(cx);
        let chosen =
            |cx: &mut VisualTestContext| journal(&hq, cx).filter.chosen(Column::Where).is_some();
        for width in [1000., 1440.] {
            cx.simulate_resize(size(px(width), px(600.)));
            cx.run_until_parked();
            let column = cx.debug_bounds("column:Where").expect("it is drawn");
            click(&mut cx, column.center(), 1);
            let line = cx.debug_bounds("drop-down-line:1").expect("it is open");
            click(&mut cx, line.center(), 1);
            assert!(chosen(&mut cx));

            cx.simulate_keystrokes("j enter");
            let open = cx.debug_bounds("open-entry").expect("it is open");
            let column = cx.debug_bounds("column:Where").expect("it is drawn");
            assert!(column.right() <= open.left(), "{column:?} at {width}");
            click(&mut cx, column.center(), 1);
            let any = cx.debug_bounds("drop-down-line:0").expect("it is open");
            click(&mut cx, any.center(), 1);
            assert!(!chosen(&mut cx), "at {width}");
        }
    }

    #[gpui::test]
    fn a_field_of_a_place_keeps_the_keys_while_another_window_is_in_front(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        for screen in [Screen::Journal, Screen::WalkieTalkie] {
            cx.update(|window, cx| {
                hq.update(cx, |hq, cx| {
                    hq.command(Command::Shell(ShellCommand::Show(screen)), window, cx);
                });
            });
            cx.simulate_keystrokes("/");
            cx.simulate_input("a");
            cx.deactivate_window();
            cx.run_until_parked();
            cx.update(|window, _| window.activate_window());
            cx.run_until_parked();
            cx.update(|_, cx| assert_eq!(hq.read(cx).hq.focus(), Focus::TextInPlace, "{screen:?}"));
        }
    }

    #[gpui::test]
    fn the_meter_of_a_forge_lists_what_it_was_asked_in_a_small_window_too(cx: &mut TestAppContext) {
        let (hq, mut cx) = at_the_journal(cx);
        for width in [1000., 1440.] {
            cx.simulate_resize(size(px(width), px(600.)));
            cx.run_until_parked();
            let meter = cx.debug_bounds("meter:github.com").expect("it is drawn");
            let words = cx
                .debug_bounds("words-of-the-journal")
                .expect("it is drawn");
            assert!(
                words.right() <= meter.left(),
                "{width}: {words:?} {meter:?}"
            );
            assert!(meter.right() <= px(width), "{width}: {meter:?}");
            click(&mut cx, meter.center(), 1);
            let entries = journal(&hq, &mut cx).entries.expect("the fixtures");
            assert_eq!(entries.len(), 3);
            let number = entries[0].number;
            let mut bounds = |part: &str| {
                let selector: &'static str = format!("{part}:{number}").leak();
                cx.debug_bounds(selector).expect("it is drawn")
            };
            let (row, asked) = (bounds("entry"), bounds("asked"));
            assert!(asked.size.width > px(100.), "{width}: {asked:?}");
            click(&mut cx, row.center(), 1);
            assert!(journal(&hq, &mut cx).open().is_some());
            click(&mut cx, row.origin + gpui::point(px(30.), px(10.)), 1);
            let back = cx.debug_bounds("back-to-the-journal").expect("it is drawn");
            click(&mut cx, back.center(), 1);
            assert_eq!(journal(&hq, &mut cx).filter.forge(), None);
        }
    }

    #[gpui::test]
    fn the_keys_bring_the_last_entry_of_the_journal_in_sight(cx: &mut TestAppContext) {
        let (hq, mut cx) = at_the_journal(cx);
        let count = journal(&hq, &mut cx).entries.expect("the fixtures").len();
        assert_eq!(cx.debug_bounds("entry:4761"), None, "it is far below");
        for _ in 0..count {
            cx.simulate_keystrokes("j");
        }
        cx.run_until_parked();
        let last = cx.debug_bounds("entry:4761").expect("it is drawn");
        assert!(last.bottom() <= px(600.), "{last:?}");
    }

    #[gpui::test]
    fn what_comes_while_i_scrolled_the_journal_waits_until_i_go_to_the_newest(
        cx: &mut TestAppContext,
    ) {
        use komrade_control_api::StreamMessage;
        use komrade_hq_journal::{ReadingAt, fixtures::entries_at};
        use komrade_journal_client::JournalChange;

        let (hq, mut cx) = at_the_journal(cx);
        cx.simulate_event(ScrollEvent {
            position: point(px(900.), px(400.)),
            delta: ScrollDelta::Lines(point(0., -10.)),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        assert_eq!(journal(&hq, &mut cx).reading_at, ReadingAt::FurtherDown);
        let mut entry = entries_at(Utc::now()).swap_remove(1);
        entry.number = 4783.try_into().unwrap();
        let change = komrade_control_api::Change {
            revision: komrade_control_api::Revision::INITIAL,
            change: JournalChange::EntryAdded {
                entry: Box::new(entry),
            },
        };
        let came = Input::Journal(StreamMessage::Change(change));
        cx.update(|window, cx| hq.update(cx, |hq, cx| hq.arrive(came, Utc::now(), window, cx)));
        cx.run_until_parked();
        assert_eq!(journal(&hq, &mut cx).came, 1);

        let button = cx.debug_bounds("came").expect("it says that one came");
        click(&mut cx, button.center(), 1);
        let view = journal(&hq, &mut cx);
        assert_eq!((view.came, view.reading_at), (0, ReadingAt::TheNewest));
        assert!(cx.debug_bounds("entry:4783").is_some(), "it is at the top");
    }

    #[gpui::test]
    fn a_right_click_on_a_session_in_its_card_opens_its_menu_there(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        let line: &'static str = format!("session:{}", fixtures::first_session()).leak();
        let line = cx.debug_bounds(line).expect("its card has it").center();
        cx.simulate_mouse_down(line, MouseButton::Right, gpui::Modifiers::default());
        cx.simulate_mouse_up(line, MouseButton::Right, gpui::Modifiers::default());
        cx.run_until_parked();
        let menu = cx.update(|_, cx| hq.read(cx).hq.view().session_menu);
        assert!(menu.is_some(), "it is open");
        let ask = cx.debug_bounds("AskToEnd").expect("it can end");
        assert!(ask.left() >= line.x && ask.top() > line.y, "{ask:?}");
    }

    #[gpui::test]
    fn a_double_click_on_ending_a_session_only_asks(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        let session = fixtures::first_session();
        let at = komrade_hq_shell::MenuAt::Pointer { x: 600, y: 200 };
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let open = ShellCommand::OpenSessionMenu { session, at };
                hq.command(Command::Shell(open), window, cx);
            });
        });
        cx.run_until_parked();
        let menu =
            |cx: &mut VisualTestContext| cx.update(|_, cx| hq.read(cx).hq.view().session_menu);
        let ask = cx.debug_bounds("AskToEnd").expect("it is a line").center();
        click(&mut cx, ask, 1);
        assert!(menu(&mut cx).expect("it is open").asks.is_some());
        let end = cx.debug_bounds("End").expect("it is a line").center();
        click(&mut cx, end, 2);
        assert!(menu(&mut cx).expect("it is still open").asks.is_some());

        // A click of its own there does end it, so the line takes clicks.
        click(&mut cx, end, 1);
        assert_eq!(menu(&mut cx), None);
        let is_said = cx.update(|_, cx| {
            let toasts = hq.read(cx).hq.view().toasts;
            toasts
                .iter()
                .any(|it| it.toast.title.ends_with(" did not end"))
        });
        assert!(is_said, "the fixtures end nothing");
    }

    #[gpui::test]
    fn every_quick_click_on_a_line_of_display_options_counts_but_not_the_one_that_opened_them(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        let changed_in = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| hq.read(cx).hq.settings().display.changed_in)
        };
        let before = changed_in(&mut cx);
        cx.simulate_keystrokes("cmd-k");
        cx.simulate_input("display options");
        cx.run_until_parked();
        let opens = cx.debug_bounds("Display options").expect("it is a line");
        click(&mut cx, opens.center(), 1);
        let line = cx.debug_bounds("Changed in").expect("it is a line");
        click(&mut cx, line.center(), 2);
        assert_eq!(changed_in(&mut cx), before, "it was for the line before");

        let mut values = vec![before];
        for click_count in 1..=3 {
            click(&mut cx, line.center(), click_count);
            values.push(changed_in(&mut cx));
        }
        for (at, value) in values.iter().enumerate() {
            assert!(
                !values[..at].contains(value),
                "each click goes on: {values:?}"
            );
        }
    }

    #[gpui::test]
    fn what_i_do_waits_for_one_batch_of_a_terminal_and_not_for_all_that_came(
        cx: &mut TestAppContext,
    ) {
        const BATCHES: usize = 20;
        let (effects, _asked) = Effects::held();
        let (to_the_window, inputs) = futures::channel::mpsc::unbounded();
        let feed = Feed::Review {
            socket: "/run/daemon.sock".into(),
            effects,
            inputs,
        };
        let (_hq, mut cx) = window_over(feed, KeptIn::Nowhere, cx);
        let waiting = Arc::new(Semaphore::new(BATCHES));
        for _ in 0..BATCHES {
            let permit = Arc::clone(&waiting).try_acquire_owned();
            let batch = Batch {
                _permit: permit.expect("there is one for each"),
            };
            let arrived = Arrived {
                batch: Some(batch),
                ..Arrived::now(Input::TimePassed)
            };
            to_the_window.unbounded_send(arrived).unwrap();
        }

        // A key is one more thing for the main thread, which comes after what is there.
        let taken_in = Rc::new(Cell::new(None));
        let (at_the_key, seen) = (Arc::clone(&waiting), Rc::clone(&taken_in));
        cx.update(|_, cx| {
            cx.spawn(async move |_| seen.set(Some(at_the_key.available_permits())))
                .detach();
        });
        cx.run_until_parked();

        assert!(taken_in.get().is_some_and(|taken| taken <= 1));
        assert_eq!(waiting.available_permits(), BATCHES, "all came in time");
    }

    #[gpui::test]
    fn a_click_on_a_session_in_its_card_opens_it_again_after_i_closed_its_tab(
        cx: &mut TestAppContext,
    ) {
        for adoption in [None, Some(komrade_review_client::Adoption::NotAdopted)] {
            let (effects, _asked) = Effects::held();
            let (_to_the_window, inputs) = futures::channel::mpsc::unbounded();
            let feed = Feed::Review {
                socket: "/run/daemon.sock".into(),
                effects,
                inputs,
            };
            let (hq, mut cx) = window_over(feed, KeptIn::Nowhere, cx);
            let InboxMessage::Snapshot(mut snapshot) = fixtures::snapshot() else {
                panic!("the fixtures are a snapshot");
            };
            let first = fixtures::first_session();
            let mut rows = snapshot.state.groups.iter_mut().flat_map(|it| &mut it.rows);
            let row = rows.find(|row| {
                row.attachments.iter().any(|it| {
                    matches!(it, komrade_review_client::Attachment::Session { id, .. } if *id == first)
                })
            });
            let row = row.expect("a workspace has it");
            // Without an address the window lays its tabs out by itself, and waits for no daemon.
            row.full_title = None;
            row.adoption = adoption;
            let another = komrade_kernel::SessionId::from("b2c3d4e5");
            row.attachments
                .push(komrade_review_client::Attachment::Session {
                    id: another.clone(),
                    name: Some("another".to_owned()),
                });
            // A card has a line for each once the daemon said its sessions, also one that these do not name.
            let mut sessions = fixtures::sessions_at(Utc::now());
            if let komrade_control_api::StreamMessage::Snapshot(said) = &mut sessions {
                said.state.sessions.clear();
            }
            let inbox = Input::Review(InboxMessage::Snapshot(snapshot));
            for input in [Input::Sessions(sessions), inbox] {
                cx.update(|window, cx| {
                    hq.update(cx, |hq, cx| hq.arrive(input, Utc::now(), window, cx));
                });
            }
            cx.run_until_parked();
            cx.simulate_keystrokes("cmd-w cmd-w");
            cx.run_until_parked();
            let front = |cx: &mut VisualTestContext| {
                cx.update(|_, cx| {
                    let view = hq.read(cx).hq.view();
                    (view.tabs.front().cloned(), view.focus)
                })
            };
            assert_eq!(front(&mut cx).0, None, "{adoption:?}");

            for session in [another, first] {
                let line: &'static str = format!("session:{session}").leak();
                let line = cx.debug_bounds(line).expect("its card has it").center();
                click(&mut cx, line, 1);
                let tab = Some(Tab::Session(session));
                assert_eq!(front(&mut cx), (tab, Focus::Session), "{adoption:?}");
                // The next one is then in a card that is not selected.
                cx.update(|window, cx| {
                    hq.update(cx, |hq, cx| {
                        let next = Command::Inbox(InboxCommand::NextWorkspace);
                        hq.command(next, window, cx);
                    });
                });
                cx.run_until_parked();
            }
        }
    }

    #[gpui::test]
    fn a_double_click_on_plain_shell_starts_one_that_comes_to_the_front(cx: &mut TestAppContext) {
        let (effects, mut asked) = Effects::held();
        let (_to_the_window, inputs) = futures::channel::mpsc::unbounded();
        let feed = Feed::Review {
            socket: "/run/daemon.sock".into(),
            effects,
            inputs,
        };
        let (hq, mut cx) = window_over(feed, KeptIn::Nowhere, cx);
        let arrives = |cx: &mut VisualTestContext, input: Input| {
            cx.update(|window, cx| {
                hq.update(cx, |hq, cx| hq.arrive(input, Utc::now(), window, cx));
            });
            cx.run_until_parked();
        };
        // Without an address the window lays its tabs out by itself, and waits for no daemon.
        let has_the_first = |row: &&mut komrade_review_client::Row| {
            row.attachments.iter().any(|it| {
                matches!(it, komrade_review_client::Attachment::Session { id, .. }
                    if *id == fixtures::first_session())
            })
        };
        let InboxMessage::Snapshot(mut snapshot) = fixtures::snapshot() else {
            panic!("the fixtures are a snapshot");
        };
        let mut rows = snapshot.state.groups.iter_mut().flat_map(|it| &mut it.rows);
        let row = rows.find(has_the_first).expect("a workspace has it");
        row.full_title = None;
        let first = InboxMessage::Snapshot(snapshot.clone());
        arrives(&mut cx, Input::Review(first));
        cx.simulate_keystrokes("cmd-w");
        cx.run_until_parked();
        let button = cx.debug_bounds("start a shell").expect("it is offered");
        click(&mut cx, button.center(), 1);
        click(&mut cx, button.center(), 2);
        assert_eq!(cx.debug_bounds("start a shell"), None, "one is on its way");
        let mut starts = Vec::new();
        while let Ok(effect) = asked.try_recv() {
            if let Effect::StartInTabs(start) = effect {
                starts.push(start);
            }
        }
        assert_eq!(starts.len(), 1);

        let session = komrade_kernel::SessionId::from("b2c3d4e5");
        let start = starts.remove(0);
        let answer = komrade_hq_shell::StartAnswer::Started(session.clone());
        arrives(&mut cx, Input::StartAnswered { start, answer });
        let mut rows = snapshot.state.groups.iter_mut().flat_map(|it| &mut it.rows);
        let row = rows.find(has_the_first).expect("a workspace has it");
        let attached = komrade_review_client::Attachment::Session {
            id: session.clone(),
            name: Some("another".to_owned()),
        };
        row.attachments.push(attached);
        arrives(&mut cx, Input::Review(InboxMessage::Snapshot(snapshot)));
        cx.update(|_, cx| {
            let view = hq.read(cx).hq.view();
            assert_eq!(view.tabs.front(), Some(&Tab::Session(session)));
            assert_eq!(view.focus, Focus::Session);
        });
    }

    /// Presses `key`, and holds it down until it came twice more.
    fn hold(hq: &Entity<HqWindow>, key: &'static str, cx: &mut VisualTestContext) {
        cx.simulate_keystrokes(key);
        comes_again(hq, key, cx);
    }

    /// `key` comes twice more, because I hold it down.
    fn comes_again(hq: &Entity<HqWindow>, key: &'static str, cx: &mut VisualTestContext) {
        cx.update(|_, cx| hq.update(cx, |hq, _| hq.is_held = || true));
        for _ in 0..2 {
            cx.simulate_event(KeyDownEvent {
                keystroke: Keystroke::parse(key).expect("it is a keystroke"),
                is_held: true,
                prefer_character_input: false,
            });
        }
        cx.update(|_, cx| hq.update(cx, |hq, _| hq.is_held = || false));
    }

    #[gpui::test]
    fn a_key_that_is_held_goes_on_only_when_it_moves(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        let open = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| hq.read(cx).hq.view().inbox.open.clone())
        };
        let palette = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let shown = hq.read(cx).hq.view().palette?;
                Some((shown.query.clone(), shown.at))
            })
        };
        let search = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| hq.read(cx).hq.view().inbox.search.clone())
        };
        cx.simulate_keystrokes("j j j");
        let after_three = open(&mut cx);
        cx.simulate_keystrokes("k k k");
        hold(&hq, "j", &mut cx);
        assert_eq!(open(&mut cx), after_three);

        cx.simulate_keystrokes("/");
        let searching = search(&mut cx);
        assert!(searching.is_some());
        hold(&hq, "cmd-k", &mut cx);
        assert_eq!(palette(&mut cx), Some((String::new(), Some(0))));
        hold(&hq, "down", &mut cx);
        assert_eq!(palette(&mut cx), Some((String::new(), Some(3))));
        hold(&hq, "escape", &mut cx);
        assert_eq!(palette(&mut cx), None);
        assert_eq!(search(&mut cx), searching, "the search behind it goes on");
        cx.simulate_keystrokes("escape");
        assert_eq!(search(&mut cx), None, "a press of its own ends it");
    }

    #[gpui::test]
    fn enter_that_is_held_chooses_nothing_in_the_palette_that_it_opened(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        let palette =
            |cx: &mut VisualTestContext| cx.update(|_, cx| hq.read(cx).hq.view().palette.cloned());
        cx.simulate_keystrokes("cmd-k");
        let opened = palette(&mut cx);
        assert!(opened.is_some());

        comes_again(&hq, "enter", &mut cx);
        cx.run_until_parked();
        assert_eq!(palette(&mut cx), opened, "a held key chose nothing");

        cx.simulate_keystrokes("enter");
        assert_ne!(palette(&mut cx), opened);
    }

    #[gpui::test]
    fn a_branch_with_no_pull_request_says_so_where_the_number_would_be_and_as_of_when_its_files_are(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        let open = |branch: &str, cx: &mut VisualTestContext| {
            let mut named = komrade_hq_inbox::fixtures::changes().into_iter();
            let row = named.find(|it| it.change.branch == branch);
            let row = row.expect("a row of that branch").row;
            cx.update(|window, cx| {
                hq.update(cx, |hq, cx| {
                    hq.command(Command::Inbox(InboxCommand::SelectRow { row }), window, cx);
                    let changes = ShellCommand::Tabs(TabCommand::GoTo(Tab::Changes));
                    hq.command(Command::Shell(changes), window, cx);
                });
            });
            cx.run_until_parked();
            ["no-pull-request", "the-branch", "as-of"].map(|part| cx.debug_bounds(part))
        };

        let [none, branch, as_of] = open("spike/partitions", &mut cx).map(|it| it.expect("it"));
        assert!(none.right() < branch.left() && branch.right() < as_of.left());
        assert_eq!((none.top(), as_of.top()), (branch.top(), branch.top()));
        assert!(files_in(&hq, &mut cx).count > 0);

        // Nobody says what this one was started from, so it has no files.
        let [none, branch, as_of] = open("scratch", &mut cx);
        assert!(none.is_some() && branch.is_some() && as_of.is_none());
        let shows = cx.update(|_, cx| hq.read(cx).hq.view().change.clone());
        assert_eq!(shows, komrade_hq_change::ChangeView::NoBase);

        let of_a_pull_request = open("feature/api/operations", &mut cx);
        assert_eq!(of_a_pull_request, [None; 3]);
    }

    #[gpui::test]
    fn in_a_narrow_window_the_moment_goes_first_then_the_base_and_only_then_the_branch_is_cut(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        let mut named = komrade_hq_inbox::fixtures::changes().into_iter();
        let row = named.find(|it| it.change.branch == "spike/partitions");
        let row = row.expect("a branch with no pull request").row;
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                hq.command(Command::Inbox(InboxCommand::SelectRow { row }), window, cx);
                let changes = ShellCommand::Tabs(TabCommand::GoTo(Tab::Changes));
                hq.command(Command::Shell(changes), window, cx);
            });
        });
        cx.run_until_parked();
        let mut at = |width: f32| {
            cx.simulate_resize(size(px(width), px(900.)));
            cx.run_until_parked();
            let mut bounds = |part| cx.debug_bounds(part).expect("it is drawn");
            let line = bounds("named");
            let is_seen = |part: Bounds<Pixels>| part.bottom() <= line.bottom() + px(1.);
            let (against, as_of) = (bounds("against"), bounds("as-of"));
            (
                bounds("the-branch").size.width,
                is_seen(against),
                is_seen(as_of),
            )
        };

        let (whole, against, as_of) = at(1440.);
        assert!(against && as_of, "there is room for all of it");
        let widths = (0_u16..=36).map(|step| 1440. - 20. * f32::from(step));
        let narrower: Vec<_> = widths.map(|width| (width, at(width))).collect();
        for (width, (branch, against, as_of)) in &narrower {
            assert!(*against || !as_of, "at {width} the moment goes first");
            assert!(
                *branch == whole || !against,
                "at {width} the branch is cut last"
            );
        }
        let without = |goes: fn(&(Pixels, bool, bool)) -> bool| {
            narrower.iter().filter(|(_, it)| goes(it)).count()
        };
        assert!(without(|(_, against, as_of)| *against && !as_of) > 0);
        assert!(without(|(_, against, _)| !against) > 0);
    }

    #[gpui::test]
    fn a_short_name_of_a_session_is_whole_on_its_card_however_narrow_the_list_is(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        let sessions: Vec<TileSession> = cx.update(|_, cx| {
            let inbox = hq.read(cx).hq.view().inbox;
            let tiles = inbox.groups.iter().flat_map(|group| group.tiles());
            tiles.flat_map(|tile| tile.sessions.clone()).collect()
        });
        let mut at = |width: f32| {
            cx.simulate_resize(size(px(width), px(1600.)));
            cx.run_until_parked();
            let called_so = sessions.iter().filter(|it| it.name == "claude");
            let parts = called_so.filter_map(|session| {
                let mut drawn = |part| cx.debug_bounds(format!("{part}:{}", session.id).leak());
                let (line, name) = (drawn("session")?, drawn("name")?);
                Some([line, name, drawn("about")?, drawn("says")?, drawn("age")?])
            });
            parts.collect::<Vec<[Bounds<Pixels>; 5]>>()
        };

        let (wide, narrow) = (at(1440.), at(900.));

        assert!(wide.len() > 2 && narrow.len() == wide.len());
        for (wide, [line, name, about, says, age]) in wide.iter().zip(narrow) {
            assert_eq!(name.size.width, wide[1].size.width);
            let is_out_of_sight = about.top() >= name.bottom();
            assert!(is_out_of_sight || about.size.width >= px(47.), "a dot");
            let is_whole = says.size.width == wide[3].size.width;
            assert!(is_out_of_sight || is_whole, "its title goes first");
            assert!(age.right() <= line.right(), "the age is on the card");
        }
    }

    #[gpui::test]
    fn at_the_end_of_every_file_the_head_and_the_card_are_at_the_last_repository(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1200.), px(400.)));
        let changes = cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let inbox = hq.hq.view().inbox.clone();
                let mut tiles = inbox.groups.iter().flat_map(|group| group.tiles());
                let workspace = tiles.find(|tile| tile.lines.len() == 2);
                let row = workspace.expect("one of two repositories").lines[0]
                    .id
                    .clone();
                hq.command(Command::Inbox(InboxCommand::SelectRow { row }), window, cx);
                let changes = ShellCommand::Tabs(TabCommand::GoTo(Tab::Changes));
                hq.command(Command::Shell(changes), window, cx);
                let streams = hq.hq.view().streams;
                streams
                    .into_iter()
                    .map(|(change, _)| change)
                    .collect::<Vec<_>>()
            })
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("alt-a");
        cx.run_until_parked();
        let at = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let view = hq.read(cx).hq.view();
                let mut tiles = view.inbox.groups.iter().flat_map(|group| group.tiles());
                let opened = tiles.find_map(|tile| tile.lines.iter().position(|it| it.opened));
                (view.change_head.map(|head| head.change), opened)
            })
        };
        assert_eq!(at(&mut cx), (Some(changes[0].clone()), Some(0)));

        cx.simulate_event(ScrollEvent {
            position: point(px(600.), px(300.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-5000.))),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        assert_eq!(at(&mut cx), (Some(changes[1].clone()), Some(1)));
    }

    #[gpui::test]
    fn the_head_that_stays_at_the_top_ends_a_selection_and_a_click_folds_its_file_once(
        cx: &mut TestAppContext,
    ) {
        use komrade_hq_change::{ChangeView, FilesView, Fold, Gesture};

        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        cx.simulate_keystrokes("cmd-shift-d alt-a");
        cx.run_until_parked();
        // Within the first row of the code, so that the head lies over the one in the rows.
        cx.simulate_event(ScrollEvent {
            position: point(px(600.), px(500.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-10.))),
            ..ScrollEvent::default()
        });
        cx.run_until_parked();
        let files = |cx: &mut VisualTestContext| -> FilesView {
            cx.run_until_parked();
            cx.update(|_, cx| match hq.read(cx).hq.view().change {
                ChangeView::Files(files) => (**files).clone(),
                other => panic!("the files of a change, and not {other:?}"),
            })
        };
        let head = cx.debug_bounds("stuck").expect("it is drawn");
        let (left, no_keys) = (MouseButton::Left, gpui::Modifiers::default());

        let in_the_code = point(px(420.), head.bottom() + px(65.));
        cx.simulate_mouse_down(in_the_code, left, no_keys);
        cx.run_until_parked();
        cx.simulate_mouse_move(head.center(), left, no_keys);
        let gesture = |cx: &mut VisualTestContext| files(cx).selection.map(|it| it.gesture());
        assert_eq!(gesture(&mut cx), Some(Gesture::Dragging));
        cx.simulate_mouse_up(head.center(), left, no_keys);
        assert_eq!(gesture(&mut cx), Some(Gesture::Done));

        let at_the_top = files(&mut cx).code.head().expect("the file I am at");
        assert_eq!(at_the_top.fold, Fold::Expanded);
        click(&mut cx, head.center(), 1);
        let folded = files(&mut cx).code.head().expect("I am still at it");
        assert_eq!(
            (folded.path, folded.fold),
            (at_the_top.path, Fold::Collapsed)
        );
    }

    /// Changes with `Cargo.toml` alone, in one column.
    fn with_the_code(cx: &mut TestAppContext) -> (Entity<HqWindow>, VisualTestContext) {
        use komrade_hq_change::{ChangeCommand, DiffStyle};

        let (hq, mut cx) = window(cx);
        cx.update(|window, _| window.activate_window());
        cx.simulate_resize(size(px(1440.), px(900.)));
        cx.simulate_keystrokes("cmd-shift-d");
        let path = komrade_hq_shell::FilePath::new("Cargo.toml");
        let style = DiffStyle::Unified;
        for command in [
            ChangeCommand::SelectFile { path },
            ChangeCommand::LayOut { style },
        ] {
            cx.update(|window, cx| {
                hq.update(cx, |hq, cx| {
                    hq.command(Command::Change(command), window, cx)
                });
            });
            cx.run_until_parked();
        }
        (hq, cx)
    }

    #[gpui::test]
    fn a_click_lists_every_file_and_one_on_the_box_of_a_file_says_that_i_viewed_it(
        cx: &mut TestAppContext,
    ) {
        use komrade_hq_change::Shows;

        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        cx.simulate_keystrokes("cmd-shift-d");
        cx.run_until_parked();
        let marks = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| hq.read(cx).hq.view().side.marks.clone())
                .expect("files that changed")
        };
        let before = marks(&mut cx);
        assert_eq!(before.shows, Shows::New);
        let head = files_in(&hq, &mut cx).code.head();
        let head = head.expect("the file I am at");
        assert!(head.stands.is_new && !head.stands.is_viewed);
        assert_eq!(head.nth.map(|it| it.nth), Some(1));

        let selector: &'static str = format!("viewed:{}", head.path).leak();
        let the_box = cx.debug_bounds(selector).expect("the file has one");
        let dot: &'static str = format!("is-new:{}", head.path).leak();
        assert!(cx.debug_bounds(dot).is_some());
        click(&mut cx, the_box.center(), 1);
        cx.run_until_parked();
        assert_eq!(marks(&mut cx).viewed, before.viewed + 1);
        let after = files_in(&hq, &mut cx).code.head();
        let after = after.expect("I am still at it");
        assert_eq!(
            (after.path, after.fold),
            (head.path, head.fold),
            "it folds nothing"
        );
        assert!(cx.debug_bounds(dot).is_none(), "it has a check now");

        let all = cx.debug_bounds("shows:All").expect("the switch is there");
        click(&mut cx, all.center(), 1);
        assert_eq!(marks(&mut cx).shows, Shows::All);
        let files = files_in(&hq, &mut cx);
        let is_file = |row: &&TreeRow| matches!(row, TreeRow::File(_));
        assert_eq!(files.tree.rows.iter().filter(is_file).count(), before.files);
    }

    #[gpui::test]
    fn that_nothing_is_new_any_more_is_said_right_over_the_files(cx: &mut TestAppContext) {
        const SAID: &str = "since-my-last-look";
        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        cx.simulate_keystrokes("cmd-shift-d");
        let head = files_in(&hq, &mut cx).code.head();
        let path = head.expect("the file I am at").path;
        let dot: &'static str = format!("is-new:{path}").leak();
        let first_file = cx.debug_bounds(dot).expect("it is a new one");
        assert!(cx.debug_bounds(SAID).is_none());

        cx.simulate_keystrokes("r");
        cx.run_until_parked();
        let said = cx.debug_bounds(SAID).expect("I have seen all of it");
        assert!(said.top() < first_file.bottom(), "{said:?}");
        let head = files_in(&hq, &mut cx).code.head();
        assert_eq!(head.expect("I am still at it").path, path);
    }

    #[gpui::test]
    fn whoever_scrolls_before_it_is_known_what_is_new_stays_at_the_file_they_read(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        let fixture = komrade_hq_change::fixtures::changes().remove(0);
        let says = |message, cx: &mut VisualTestContext| {
            let (change, message) = (fixture.change.clone(), Box::new(message));
            let said = Input::Change { change, message };
            cx.update(|window, cx| {
                hq.update(cx, |hq, cx| hq.arrive(said, Utc::now(), window, cx));
            });
            cx.run_until_parked();
        };
        // The stream begins again while the workspace is not open, and what is new is not known yet.
        cx.simulate_keystrokes("j");
        says(fixture.message.clone(), &mut cx);
        cx.simulate_keystrokes("k cmd-shift-d");
        let before = files_in(&hq, &mut cx);
        assert!(before.i_did_nothing);

        scrolls_the_code(&mut cx);
        assert!(!files_in(&hq, &mut cx).i_did_nothing);

        let marked = fixture.marked.clone().expect("I have seen it");
        says(marked, &mut cx);
        assert_eq!(files_in(&hq, &mut cx).at, before.at);
    }

    #[gpui::test]
    fn whoever_scrolled_among_the_new_files_has_every_file_listed_after_a_push(
        cx: &mut TestAppContext,
    ) {
        use komrade_hq_change::Shows;

        let (hq, mut cx) = window(cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        let fixture = komrade_hq_change::fixtures::changes().remove(0);
        let says = |message, cx: &mut VisualTestContext| {
            let (change, message) = (fixture.change.clone(), Box::new(message));
            let said = Input::Change { change, message };
            cx.update(|window, cx| {
                hq.update(cx, |hq, cx| hq.arrive(said, Utc::now(), window, cx));
            });
            cx.run_until_parked();
        };
        let shows = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|_, cx| {
                let side = hq.read(cx).hq.view().side;
                side.marks.as_ref().expect("the files").shows
            })
        };
        cx.simulate_keystrokes("cmd-shift-d");
        assert_eq!(shows(&mut cx), Shows::New, "it opens on the new ones");

        scrolls_the_code(&mut cx);
        // What a push does: every file is there again, and it is not known yet which of them are new.
        says(fixture.message.clone(), &mut cx);
        assert_eq!(shows(&mut cx), Shows::All);
        says(fixture.marked.clone().expect("I have seen it"), &mut cx);
        assert_eq!(shows(&mut cx), Shows::All);
    }

    #[gpui::test]
    fn a_made_up_change_is_read_once_i_open_it(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        let is_unread = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|_, cx| {
                let groups = &hq.read(cx).hq.view().inbox.groups;
                let mut tiles = groups.iter().flat_map(|group| group.tiles());
                let selected = tiles.find(|tile| tile.selected).expect("a workspace");
                selected.dot.is_some()
            })
        };
        assert!(is_unread(&mut cx));
        cx.simulate_keystrokes("cmd-shift-d");
        assert!(!is_unread(&mut cx));
    }

    /// Scrolls the code down, with the mouse on its first hunk.
    fn scrolls_the_code(cx: &mut VisualTestContext) {
        let code = cx.debug_bounds("hunk:0").expect("the first hunk");
        cx.simulate_event(gpui::ScrollEvent {
            position: code.center(),
            delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-40.))),
            ..gpui::ScrollEvent::default()
        });
    }

    /// The files of the change that `hq` shows.
    fn files_in(hq: &Entity<HqWindow>, cx: &mut VisualTestContext) -> komrade_hq_change::FilesView {
        cx.run_until_parked();
        cx.update(|_, cx| match hq.read(cx).hq.view().change {
            komrade_hq_change::ChangeView::Files(files) => (**files).clone(),
            other => panic!("the files of a change, and not {other:?}"),
        })
    }

    #[gpui::test]
    fn a_click_marks_its_line_until_one_below_the_code_and_only_a_longer_move_is_a_drag(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = with_the_code(cx);
        let (left, no_keys) = (MouseButton::Left, gpui::Modifiers::default());
        let numbers = cx.debug_bounds("numbers:5").expect("the line is drawn");
        let selected = |cx: &mut VisualTestContext| {
            let selection = files_in(&hq, cx).selection;
            selection.map(|it| (it.rows(), it.is_empty()))
        };

        click(&mut cx, numbers.center(), 1);
        assert_eq!(selected(&mut cx), Some((5..6, true)));
        assert!(cx.debug_bounds("marked").is_some());

        let in_the_code = point(numbers.right() + px(60.), numbers.center().y);
        for (by, is_a_click) in [(3., true), (40., false)] {
            cx.simulate_mouse_down(in_the_code, left, no_keys);
            cx.run_until_parked();
            let to = in_the_code + point(px(by), px(0.));
            cx.simulate_mouse_move(to, left, no_keys);
            cx.simulate_mouse_up(to, left, no_keys);
            assert_eq!(selected(&mut cx), Some((5..6, is_a_click)), "{by}");
        }

        let another = cx.debug_bounds("numbers:2").expect("it is drawn");
        cx.simulate_event(MouseDownEvent {
            button: left,
            position: another.center(),
            modifiers: no_keys,
            click_count: 1,
            first_mouse: true,
        });
        assert_eq!(
            selected(&mut cx),
            Some((5..6, false)),
            "it brings the window to the front"
        );

        let last = cx.debug_bounds("numbers:18").expect("the last line");
        click(&mut cx, point(in_the_code.x, last.bottom() + px(30.)), 1);
        assert_eq!(selected(&mut cx), None);
    }

    /// The right button goes down at `at`, `by` from there the mouse is moved, and it is let go when `then` says so.
    fn right_button(
        cx: &mut VisualTestContext,
        at: gpui::Point<Pixels>,
        by: (f32, f32),
        then: LetGo,
    ) {
        let (right, no_keys) = (MouseButton::Right, gpui::Modifiers::default());
        cx.simulate_mouse_down(at, right, no_keys);
        cx.run_until_parked();
        let to = at + point(px(by.0), px(by.1));
        if to != at {
            cx.simulate_mouse_move(to, right, no_keys);
        }
        if then == LetGo::Now {
            cx.simulate_mouse_up(to, right, no_keys);
        }
        cx.run_until_parked();
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum LetGo {
        Now,
        Later,
    }

    /// Lets so much time pass that a ring is drawn, when there is one.
    fn the_ring_is_drawn(cx: &mut VisualTestContext) {
        for _ in 0..2 {
            cx.executor().advance_clock(Duration::from_millis(200));
            cx.run_until_parked();
        }
    }

    /// The letters of the stamps that were set on the line `line` of the new Cargo.toml.
    fn stamps_on(
        hq: &Entity<HqWindow>,
        line: u32,
        cx: &mut VisualTestContext,
    ) -> Vec<&'static str> {
        let files = files_in(hq, cx);
        let on_it = files.stamps.iter().filter(|it| {
            let is_there = it.place.new.is_some_and(|span| span.start == line);
            it.path.as_str() == "Cargo.toml" && is_there
        });
        on_it
            .map(|it| komrade_hq_change::words::stamp(it).0)
            .collect()
    }

    #[gpui::test]
    fn a_quick_move_with_the_right_button_sets_a_stamp_and_no_ring_is_seen(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = with_the_code(cx);
        let numbers = cx.debug_bounds("numbers:5").expect("the line is drawn");
        let in_the_code = point(numbers.right() + px(60.), numbers.center().y);
        for (at, by, letter) in [
            (numbers.center(), (0., 40.), "B"),
            (in_the_code, (-40., 0.), "D"),
            (in_the_code, (300., 0.), "K"),
        ] {
            right_button(&mut cx, at, by, LetGo::Now);
            assert!(cx.debug_bounds("ring").is_none());
            assert_eq!(stamps_on(&hq, 5, &mut cx), [letter]);
            assert_eq!(stamps_in(&hq, &mut cx).ring, None);
            the_ring_is_drawn(&mut cx);
            assert!(cx.debug_bounds("ring").is_none(), "also not later");
        }
    }

    #[gpui::test]
    fn the_ring_is_drawn_while_the_button_is_down_and_says_the_word_of_the_way_i_go(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = with_the_code(cx);
        let (right, no_keys) = (MouseButton::Right, gpui::Modifiers::default());
        let at = point(
            px(700.),
            cx.debug_bounds("numbers:12")
                .expect("it is drawn")
                .center()
                .y,
        );
        right_button(&mut cx, at, (0., 0.), LetGo::Later);
        assert!(cx.debug_bounds("ring").is_none(), "not yet");
        the_ring_is_drawn(&mut cx);
        let ring = cx.debug_bounds("ring").expect("now it is");
        assert_eq!((ring.center(), ring.size), (at, size(px(168.), px(168.))));
        let row = cx
            .debug_bounds("in-the-row:P")
            .expect("the row is under it");
        assert_eq!(row.center().y, at.y + px(133.));
        assert!(cx.debug_bounds("ring-circle").is_some());
        assert!(cx.debug_bounds("ring-word").is_none());

        cx.simulate_mouse_move(at + point(px(50.), px(0.)), right, no_keys);
        let word = cx.debug_bounds("ring-word").expect("its word is beside it");
        assert_eq!(word.left(), at.x + px(94.));
        assert_eq!((word.center().y, word.size.height), (at.y, px(24.)));
        cx.simulate_mouse_move(at + point(px(0.), px(-50.)), right, no_keys);
        let word = cx.debug_bounds("ring-word").expect("its word is over it");
        assert_eq!((word.center().x, word.bottom()), (at.x, at.y - px(94.)));

        cx.simulate_mouse_move(at, right, no_keys);
        assert!(cx.debug_bounds("ring-word").is_none());
        let before = files_in(&hq, &mut cx).stamps;
        cx.simulate_mouse_up(at, right, no_keys);
        let files = files_in(&hq, &mut cx);
        assert_eq!(
            (stamps_in(&hq, &mut cx).ring, files.stamps),
            (None, before),
            "nothing is set"
        );
        assert!(files.selection.is_some(), "the line stays marked");
    }

    #[gpui::test]
    fn a_short_press_leaves_the_ring_for_a_click_a_letter_or_to_be_closed(cx: &mut TestAppContext) {
        let (hq, mut cx) = with_the_code(cx);
        let numbers = cx.debug_bounds("numbers:5").expect("the line is drawn");
        let at = point(px(700.), numbers.center().y);
        let opens = |cx: &mut VisualTestContext| {
            right_button(cx, at, (0., 0.), LetGo::Now);
            the_ring_is_drawn(cx);
            assert!(cx.debug_bounds("ring").is_some());
        };

        opens(&mut cx);
        let keep = cx.debug_bounds("way:K").expect("it is on the ring");
        click(&mut cx, keep.center(), 1);
        assert_eq!(stamps_on(&hq, 5, &mut cx), ["K"]);
        assert!(cx.debug_bounds("ring").is_none());

        opens(&mut cx);
        cx.simulate_keystrokes("t");
        assert_eq!(stamps_on(&hq, 5, &mut cx), ["T"]);
        assert!(cx.debug_bounds("ring").is_none());

        opens(&mut cx);
        let another = cx.debug_bounds("numbers:2").expect("it is drawn");
        click(&mut cx, another.center(), 1);
        let files = files_in(&hq, &mut cx);
        assert_eq!(stamps_in(&hq, &mut cx).ring, None);
        let marked = files.selection.map(|it| it.rows());
        assert_eq!(marked, Some(5..6), "the click marked nothing");

        opens(&mut cx);
        for (by, stays) in [(0., true), (-10., false)] {
            cx.simulate_event(gpui::ScrollEvent {
                position: at,
                delta: gpui::ScrollDelta::Pixels(point(px(0.), px(by))),
                ..gpui::ScrollEvent::default()
            });
            assert_eq!(stamps_in(&hq, &mut cx).ring.is_some(), stays, "{by}");
        }

        opens(&mut cx);
        cx.simulate_keystrokes("j");
        let files = files_in(&hq, &mut cx);
        assert_eq!(
            (stamps_in(&hq, &mut cx).ring, files.selection.is_some()),
            (None, true)
        );
        assert_eq!(cx.update(|_, cx| hq.read(cx).hq.focus()), Focus::Tab);

        opens(&mut cx);
        let voice = cx.debug_bounds("in-the-row:V").expect("it is in the row");
        click(&mut cx, voice.center(), 1);
        let toasts = cx.update(|_, cx| hq.read(cx).hq.view().toasts.to_vec());
        assert!(
            toasts
                .iter()
                .any(|it| it.toast.title == "Voice is not there yet")
        );
    }

    #[gpui::test]
    fn the_right_button_opens_nothing_in_a_window_behind_another_one(cx: &mut TestAppContext) {
        let (hq, mut cx) = with_the_code(cx);
        let line = cx.debug_bounds("numbers:5").expect("the line is drawn");
        for (is_in_front, opens) in [(false, false), (true, true)] {
            match is_in_front {
                true => cx.update(|window, _| window.activate_window()),
                false => cx.deactivate_window(),
            }
            cx.run_until_parked();
            right_button(&mut cx, line.center(), (0., 0.), LetGo::Now);
            let files = files_in(&hq, &mut cx);
            assert_eq!(files.selection.is_some(), opens);
            assert_eq!(stamps_in(&hq, &mut cx).ring.is_some(), opens);
        }
    }

    #[gpui::test]
    fn the_ring_closes_when_something_else_comes_to_the_front(cx: &mut TestAppContext) {
        let (hq, mut cx) = with_the_code(cx);
        let line = cx.debug_bounds("numbers:5").expect("the line is drawn");
        let opens = |cx: &mut VisualTestContext| {
            right_button(cx, line.center(), (0., 0.), LetGo::Now);
            assert!(stamps_in(&hq, cx).ring.is_some());
        };
        for command in [
            ShellCommand::Open(Page::DISPLAY_OPTIONS),
            ShellCommand::Show(Screen::WalkieTalkie),
        ] {
            opens(&mut cx);
            // As the menu bar runs it, which no key of the ring is before.
            cx.update(|window, cx| {
                hq.update(cx, |hq, cx| {
                    hq.command(Command::Shell(command.clone()), window, cx);
                });
            });
            assert_eq!(stamps_in(&hq, &mut cx).ring, None, "{command:?}");
            cx.simulate_keystrokes("escape");
            cx.update(|window, cx| {
                hq.update(cx, |hq, cx| {
                    let back = ShellCommand::Show(Screen::Workspace);
                    hq.command(Command::Shell(back), window, cx);
                });
            });
            cx.run_until_parked();
        }
        opens(&mut cx);
        cx.deactivate_window();
        assert_eq!(stamps_in(&hq, &mut cx).ring, None, "the window is left");
    }

    #[gpui::test]
    fn at_an_edge_the_ring_moves_in_and_the_way_counts_from_where_i_pressed(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = with_the_code(cx);
        let line = cx.debug_bounds("numbers:0").map(|it| it.center().y);
        let line = line.or_else(|| cx.debug_bounds("numbers:1").map(|it| it.center().y));
        let line = line.expect("the first line is drawn");
        cx.simulate_resize(size(px(1440.), line + px(100.)));
        let numbers = cx.debug_bounds("numbers:2").expect("it is drawn");
        let at = point(px(700.), numbers.center().y);
        right_button(&mut cx, at, (-40., 0.), LetGo::Later);
        the_ring_is_drawn(&mut cx);
        let ring = cx.debug_bounds("ring").expect("it is drawn");
        assert_ne!(ring.center().y, at.y);
        assert!(
            cx.debug_bounds("ring-circle").is_none(),
            "it would lie on the band"
        );
        let word = cx.debug_bounds("ring-word").expect("left is Delete");
        assert_eq!(word.right(), at.x - px(94.));
        cx.simulate_mouse_up(
            at + point(px(-40.), px(0.)),
            MouseButton::Right,
            gpui::Modifiers::default(),
        );
        assert_eq!(stamps_on(&hq, 2, &mut cx), ["D"]);
    }

    #[gpui::test]
    fn i_write_words_next_to_the_code_and_a_press_in_their_field_leaves_the_keys_there(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = with_the_code(cx);
        let focus = |cx: &mut VisualTestContext| cx.update(|_, cx| hq.read(cx).hq.focus());
        let words_of_the_line = |cx: &mut VisualTestContext| {
            let files = files_in(&hq, cx);
            let of_the_line = files.stamps.iter().find(|it| {
                let is_there = it.place.new.is_some_and(|span| span.start == 5);
                it.path.as_str() == "Cargo.toml" && is_there
            });
            let words = of_the_line.and_then(|it| it.words.clone());
            words.map(|words| words.as_str().to_owned())
        };
        let line = cx.debug_bounds("numbers:5").expect("the line is drawn");
        click(&mut cx, line.center(), 1);
        cx.simulate_keystrokes("b c");
        cx.run_until_parked();
        assert_eq!(focus(&mut cx), Focus::TextInPlace);
        cx.simulate_input("too");
        let field = cx.debug_bounds("my-words").expect("the field is drawn");
        assert!(field.top() >= line.bottom(), "never over the line");
        click(
            &mut cx,
            point(field.right() - px(20.), field.top() + px(18.)),
            1,
        );
        assert_eq!(focus(&mut cx), Focus::TextInPlace);
        cx.simulate_input(" long");
        cx.simulate_keystrokes("enter");
        assert_eq!(words_of_the_line(&mut cx).as_deref(), Some("too long"));
        assert_eq!(focus(&mut cx), Focus::Tab);
        assert!(cx.debug_bounds("my-words").is_none());

        cx.simulate_keystrokes("c");
        cx.simulate_input(" by far");
        // A press elsewhere on the code keeps them.
        let another = cx.debug_bounds("numbers:2").expect("it is drawn");
        click(&mut cx, another.center(), 1);
        assert_eq!(
            words_of_the_line(&mut cx).as_deref(),
            Some("too long by far")
        );
        assert_eq!(focus(&mut cx), Focus::Tab);
        let selection = files_in(&hq, &mut cx).selection;
        assert_eq!(
            selection.map(|it| it.rows()),
            Some(2..3),
            "that line is marked"
        );
    }

    #[gpui::test]
    fn the_word_of_a_stamp_is_in_sight_on_a_line_that_is_too_long_for_the_window(
        cx: &mut TestAppContext,
    ) {
        use komrade_hq_change::ChangeCommand;

        let (hq, mut cx) = with_the_code(cx);
        let width = px(1000.);
        cx.simulate_resize(size(width, px(900.)));
        let path = komrade_hq_shell::FilePath::new("gadgets_api/src/revision.rs");
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let command = Command::Change(ChangeCommand::SelectFile { path });
                hq.command(command, window, cx);
            });
        });
        cx.run_until_parked();
        let word = cx.debug_bounds("word:7").expect("it is drawn");
        assert!(word.size.width > px(20.));
        assert!(word.right() <= width, "it ends at {:?}", word.right());
    }

    #[gpui::test]
    fn my_words_have_all_the_room_that_a_short_line_leaves(cx: &mut TestAppContext) {
        use komrade_hq_change::ChangeCommand;

        let (hq, mut cx) = with_the_code(cx);
        let path = komrade_hq_shell::FilePath::new("gadgets_api/src/revision.rs");
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let command = Command::Change(ChangeCommand::SelectFile { path });
                hq.command(command, window, cx);
            });
        });
        let word = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.debug_bounds("word:4").expect("it is drawn")
        };
        let whole = word(&mut cx).size;
        for width in [1100., 900.] {
            cx.simulate_resize(size(px(width), px(900.)));
            // The next frame knows how wide the code is.
            cx.update(|window, _| window.refresh());
            let now = word(&mut cx);
            // The frame of the marked line is as wide as the line.
            let numbers = (0..60).find_map(|row| {
                let name: &'static str = format!("numbers:{row}").leak();
                let bounds = cx.debug_bounds(name)?;
                (bounds.top()..bounds.bottom())
                    .contains(&now.center().y)
                    .then_some(bounds)
            });
            let numbers = numbers.expect("its line has numbers");
            click(&mut cx, numbers.center(), 1);
            cx.run_until_parked();
            let line = cx.debug_bounds("marked").expect("the line is marked");
            assert_eq!(now.size.height, whole.height, "one line at {width}");
            assert!(now.right() <= line.right(), "{now:?} in {line:?}");
            let is_whole = now.size.width == whole.width;
            let reaches_the_edge = now.right() > line.right() - px(2.);
            assert!(is_whole || reaches_the_edge, "{now:?} in {line:?}");
        }
    }

    #[gpui::test]
    fn the_field_for_my_words_is_over_a_line_at_the_bottom_of_the_window(cx: &mut TestAppContext) {
        let (_, mut cx) = with_the_code(cx);
        cx.simulate_resize(size(px(1440.), px(420.)));
        cx.run_until_parked();
        // The last one may be cut by the edge.
        let rows = (0..19).rev();
        let mut drawn = rows.filter_map(|row| {
            let name: &'static str = format!("numbers:{row}").leak();
            cx.debug_bounds(name)
        });
        let line = drawn.nth(1).expect("some lines are drawn");
        click(&mut cx, line.center(), 1);
        cx.simulate_keystrokes("c");
        cx.run_until_parked();
        let field = cx.debug_bounds("my-words").expect("the field is drawn");
        assert!(field.bottom() <= line.top(), "{field:?} over {line:?}");
    }

    fn is_drawn(cx: &mut VisualTestContext, what: &'static str) -> bool {
        cx.run_until_parked();
        cx.debug_bounds(what).is_some()
    }

    /// Goes with `↓` until I am at `what`, which has to come in sight then.
    fn goes_down_to(cx: &mut VisualTestContext, what: &'static str) -> gpui::Bounds<gpui::Pixels> {
        for _ in 0..40 {
            cx.simulate_keystrokes("down");
        }
        assert!(is_drawn(cx, what), "{what} is in sight");
        let room = cx.debug_bounds("the-overview").expect("it is open");
        let there = cx.debug_bounds(what).expect("it is drawn");
        assert!(there.top() >= room.top() && there.bottom() <= room.bottom());
        there
    }

    #[gpui::test]
    fn the_overview_slides_over_the_code_and_a_click_next_to_it_goes_back(cx: &mut TestAppContext) {
        let (_, mut cx) = with_the_code(cx);
        assert!(!is_drawn(&mut cx, "the-overview"));
        cx.simulate_keystrokes("i");
        assert!(is_drawn(&mut cx, "the-overview"));
        assert!(is_drawn(&mut cx, "numbers:1"), "the code is under it");
        for part in ["overview-stack", "overview-passed", "overview-description"] {
            assert!(is_drawn(&mut cx, part), "{part}");
        }
        goes_down_to(&mut cx, "overview-opened");
        cx.simulate_keystrokes("s");
        assert!(is_drawn(&mut cx, "overview-stack"), "it scrolls back up");

        let code = cx.debug_bounds("the-code-under-the-overview");
        click(&mut cx, code.expect("some of it").center(), 1);
        assert!(!is_drawn(&mut cx, "the-overview"));
        assert!(!is_drawn(&mut cx, "marked"), "the click marked no line");
        cx.simulate_keystrokes("i i");
        assert!(!is_drawn(&mut cx, "the-overview"));
    }

    #[gpui::test]
    fn the_overview_takes_the_place_of_the_code_when_i_chose_that(cx: &mut TestAppContext) {
        use komrade_hq_change::{ChangeCommand, OverviewLayout};

        let (hq, mut cx) = with_the_code(cx);
        let layout = OverviewLayout::InPlaceOfTheCode;
        let command = Command::Change(ChangeCommand::LayOutTheOverview { layout });
        cx.update(|window, cx| hq.update(cx, |hq, cx| hq.command(command, window, cx)));
        cx.simulate_keystrokes("i");
        assert!(is_drawn(&mut cx, "the-overview"));
        assert!(!is_drawn(&mut cx, "numbers:1"));
        let text = cx.debug_bounds("overview-description").expect("the text");
        let stack = cx.debug_bounds("overview-stack").expect("the stack");
        assert!(stack.left() > text.right(), "beside the text");
        goes_down_to(&mut cx, "overview-opened");

        let hides = cx.debug_bounds("hide-the-overview").expect("its key");
        click(&mut cx, hides.center(), 1);
        assert!(!is_drawn(&mut cx, "the-overview"));
        assert!(is_drawn(&mut cx, "numbers:1"));
    }

    #[gpui::test]
    fn a_page_of_the_overview_opens_in_the_browser_and_a_forge_that_is_silent_is_asked_again(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = with_the_code(cx);
        cx.simulate_keystrokes("i");
        goes_down_to(&mut cx, "overview-opened");
        assert_eq!(cx.opened_url(), None);
        cx.simulate_keystrokes("enter");
        let page = cx.opened_url().expect("the page of the pull request");
        assert!(page.ends_with("/pull/104"), "{page}");

        let again = cx.debug_bounds("ask-the-forge-again");
        click(
            &mut cx,
            again.expect("this one does not answer").center(),
            1,
        );
        let asking = cx.update(|_, cx| hq.read(cx).hq.asking(Utc::now()));
        assert!(asking.is_some(), "it waits for the forge");
    }

    #[gpui::test]
    fn a_check_that_failed_opens_its_page_and_a_long_description_is_drawn_to_its_end(
        cx: &mut TestAppContext,
    ) {
        let (_, mut cx) = with_the_code(cx);
        // The one that says much of itself, two further up the stack.
        cx.simulate_keystrokes("cmd-] cmd-] cmd-shift-d i");
        assert!(is_drawn(&mut cx, "overview-check-0"));
        let failed = cx.debug_bounds("overview-check-0").expect("it is drawn");
        click(&mut cx, failed.center(), 1);
        let page = cx.opened_url().expect("its page");
        assert!(page.ends_with("/pull/107/checks"), "{page}");
        goes_down_to(&mut cx, "overview-opened");
        assert!(!is_drawn(&mut cx, "overview-check-0"), "it is out of sight");
    }

    fn focus_of(hq: &Entity<HqWindow>, cx: &mut VisualTestContext) -> Focus {
        cx.run_until_parked();
        cx.update(|_, cx| hq.read(cx).hq.focus())
    }

    /// The keys are with a terminal at the left of Changes, in which `opens` was pressed before.
    fn beside_a_terminal(
        cx: &mut TestAppContext,
        opens: &str,
    ) -> (Entity<HqWindow>, VisualTestContext) {
        let (hq, mut cx) = with_the_code(cx);
        cx.simulate_keystrokes("cmd-shift-right");
        cx.run_until_parked();
        cx.simulate_keystrokes(opens);
        cx.run_until_parked();
        cx.simulate_keystrokes("alt-cmd-left");
        assert_eq!(focus_of(&hq, &mut cx), Focus::Session);
        (hq, cx)
    }

    #[gpui::test]
    fn a_press_on_the_overview_or_beside_it_takes_the_keys_from_the_terminal(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = beside_a_terminal(cx, "i");
        let text = cx.debug_bounds("overview-description").expect("the text");
        click(&mut cx, text.center(), 1);
        assert_eq!(focus_of(&hq, &mut cx), Focus::Tab);

        cx.simulate_keystrokes("alt-cmd-left");
        assert_eq!(focus_of(&hq, &mut cx), Focus::Session);
        let hides = cx.debug_bounds("hide-the-overview").expect("its key");
        click(&mut cx, hides.center(), 1);
        assert!(!is_drawn(&mut cx, "the-overview"));
        assert_eq!(focus_of(&hq, &mut cx), Focus::Tab);
    }

    #[gpui::test]
    fn a_press_on_the_dimmed_code_takes_the_keys_from_the_terminal(cx: &mut TestAppContext) {
        let (hq, mut cx) = beside_a_terminal(cx, "i");
        cx.simulate_resize(size(px(2400.), px(900.)));
        cx.run_until_parked();
        let code = cx.debug_bounds("the-code-under-the-overview");
        click(&mut cx, code.expect("some of it").center(), 1);
        assert!(!is_drawn(&mut cx, "the-overview"));
        assert_eq!(focus_of(&hq, &mut cx), Focus::Tab);
    }

    #[gpui::test]
    fn a_press_on_the_list_of_the_stamps_takes_the_keys_from_the_terminal(cx: &mut TestAppContext) {
        let (hq, mut cx) = beside_a_terminal(cx, "");
        let button = cx.debug_bounds("stamps").expect("the button is drawn");
        click(&mut cx, button.center(), 1);
        assert!(is_drawn(&mut cx, "the-stamps"));
        assert_eq!(focus_of(&hq, &mut cx), Focus::Tab);

        cx.simulate_keystrokes("alt-cmd-left");
        assert_eq!(focus_of(&hq, &mut cx), Focus::Session);
        let list = cx.debug_bounds("the-stamps").expect("it stays open");
        click(&mut cx, list.center(), 1);
        assert_eq!(focus_of(&hq, &mut cx), Focus::Tab);
    }

    #[gpui::test]
    fn the_ring_of_a_line_has_the_keys_when_they_were_in_the_terminal(cx: &mut TestAppContext) {
        let (hq, mut cx) = beside_a_terminal(cx, "");
        let line = cx.debug_bounds("numbers:2").expect("a line").center();
        cx.simulate_mouse_down(line, MouseButton::Right, gpui::Modifiers::default());
        assert_eq!(focus_of(&hq, &mut cx), Focus::Tab);
    }

    /// The stream of the change that is in front starts again, or goes on, with what the forge says of its pull request.
    fn forge_says(
        hq: &Entity<HqWindow>,
        cx: &mut VisualTestContext,
        stream: StreamOfTheForge,
        said: komrade_review_client::ReadContent,
    ) {
        use komrade_control_api::{Change, Revision, StreamMessage};
        use komrade_review_client::{
            ChangeSummary, Checks, ContentChange, ContentNow, ContentState, LastSaid, PullRequest,
        };

        let head = cx.update(|_, cx| hq.read(cx).hq.view().change_head.clone());
        let change = head.expect("a change").change;
        let first = Revision::new(1);
        let message = match stream {
            StreamOfTheForge::Starts => {
                let mut made = komrade_hq_change::fixtures::changes().into_iter();
                let made = made.find(|it| it.change == change);
                let Some(StreamMessage::Snapshot(mut all)) = made.map(|it| it.message) else {
                    panic!("it starts with all of it");
                };
                all.revision = first;
                all.state.content.state = ContentState::Read;
                all.state.summary = ChangeSummary {
                    pull_request: Some(PullRequest {
                        number: 104,
                        code: None,
                        title: "feat(api): operations".into(),
                        author: "mira".into(),
                        draft: false,
                        head_commit: said.head_commit.clone(),
                        checks: Some(Checks::default()),
                        updated_at: said.at,
                        url: "https://example.com/104".into(),
                        concern: None,
                    }),
                    ..ChangeSummary::default()
                };
                all.state.content.last = Some(said);
                StreamMessage::Snapshot(all)
            }
            StreamOfTheForge::GoesOn => StreamMessage::Change(Change {
                revision: first.next(),
                change: ContentChange::ContentChanged(Box::new(ContentNow {
                    state: ContentState::Read,
                    last: LastSaid::Another(said),
                })),
            }),
        };
        let message = Box::new(message);
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                hq.arrive(Input::Change { change, message }, Utc::now(), window, cx);
            });
        });
        cx.run_until_parked();
    }

    enum StreamOfTheForge {
        Starts,
        GoesOn,
    }

    #[gpui::test]
    fn what_i_read_in_the_timeline_stays_there_when_a_comment_comes_and_a_check_ends(
        cx: &mut TestAppContext,
    ) {
        use komrade_review_client::{
            Check, CheckState, Happened, HeadChecks, ItemText, LongText, Opened, ReadContent,
            Shown, Timeline, TimelineEntry,
        };

        let says = |comments: usize, state: CheckState| {
            let text = |says: String| LongText {
                text: ItemText::new(says),
                shown: Shown::Whole,
            };
            let entries = (0..comments).map(|nth| TimelineEntry {
                by: Some("lin".into()),
                at: chrono::DateTime::UNIX_EPOCH,
                what: Happened::Comment {
                    text: text(format!("The comment {nth}.")),
                    url: format!("https://example.com/{nth}"),
                },
            });
            let check = |name: &str| Check {
                name: name.into(),
                state,
                url: None,
            };
            ReadContent {
                at: chrono::DateTime::UNIX_EPOCH,
                head_commit: "1".repeat(40),
                opened: Opened {
                    by: Some("lin".into()),
                    at: chrono::DateTime::UNIX_EPOCH,
                },
                description: text("It stops.".into()),
                checks: HeadChecks::Known {
                    checks: vec![check("lint"), check("test")],
                    left_out: 0,
                },
                timeline: Timeline {
                    entries: entries.collect(),
                    left_out: 0,
                },
            }
        };
        let (hq, mut cx) = with_the_code(cx);
        cx.simulate_keystrokes("i");
        forge_says(
            &hq,
            &mut cx,
            StreamOfTheForge::Starts,
            says(30, CheckState::Failed),
        );
        let middle = cx.debug_bounds("the-overview").expect("it is open");
        // A step goes no further than the rows that were measured.
        for _ in 0..9 {
            cx.simulate_event(gpui::ScrollEvent {
                position: middle.center(),
                delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-100.))),
                ..Default::default()
            });
            cx.run_until_parked();
        }
        // Each by its number from the newest one.
        let top = |cx: &mut VisualTestContext, nth: usize| {
            let name: &'static str = format!("overview-entry-{nth}").leak();
            cx.debug_bounds(name).map(|it| it.top())
        };
        let before: Vec<_> = (0..30).map(|nth| top(&mut cx, nth)).collect();
        assert_eq!(before[0], None, "it is scrolled into the timeline");
        assert!(before.iter().flatten().count() > 5);

        forge_says(
            &hq,
            &mut cx,
            StreamOfTheForge::GoesOn,
            says(31, CheckState::Passed),
        );
        let in_sight = before.iter().enumerate();
        // What is drawn above and below what is in sight may be another one now.
        let in_sight = in_sight.filter(|(_, at)| {
            at.is_some_and(|at| at > middle.top() + px(140.) && at < middle.bottom())
        });
        let mut compared = 0;
        for (nth, at) in in_sight {
            assert_eq!(top(&mut cx, nth + 1), *at, "the one that was {nth}");
            compared += 1;
        }
        assert!(compared > 5, "{compared}");
    }

    #[gpui::test]
    fn enter_on_the_stack_goes_to_that_change_with_its_overview_and_escape_comes_back(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = with_the_code(cx);
        let branch = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            let head = cx.update(|_, cx| hq.read(cx).hq.view().change_head.clone());
            head.expect("a change").change.branch
        };
        let first = branch(&mut cx);
        cx.simulate_keystrokes("i s down enter");
        let second = branch(&mut cx);
        assert_ne!(second, first);
        assert!(is_drawn(&mut cx, "the-overview"));
        assert_eq!(focus_of(&hq, &mut cx), Focus::Tab);

        cx.simulate_keystrokes("escape");
        assert_eq!(branch(&mut cx), first);
        assert!(is_drawn(&mut cx, "the-overview"));
        cx.simulate_keystrokes("escape");
        assert!(!is_drawn(&mut cx, "the-overview"));

        cx.simulate_keystrokes("i");
        let row = cx.debug_bounds("overview-stack-1").expect("the next one");
        click(&mut cx, row.center(), 1);
        assert_eq!(branch(&mut cx), second);
        assert!(is_drawn(&mut cx, "the-overview"));
    }

    #[gpui::test]
    fn a_page_in_a_narrow_pane_has_the_checks_under_the_text_and_nothing_runs_out_of_it(
        cx: &mut TestAppContext,
    ) {
        use komrade_hq_change::{ChangeCommand, OverviewLayout};

        let (hq, mut cx) = with_the_code(cx);
        cx.simulate_keystrokes("cmd-] cmd-] cmd-shift-d");
        let layout = OverviewLayout::InPlaceOfTheCode;
        let command = Command::Change(ChangeCommand::LayOutTheOverview { layout });
        cx.update(|window, cx| hq.update(cx, |hq, cx| hq.command(command, window, cx)));
        cx.simulate_keystrokes("i");
        assert!(is_drawn(&mut cx, "overview-checks-bar"), "two columns");
        let page = cx.debug_bounds("the-overview").expect("it is open");
        let bar = cx.debug_bounds("overview-checks-bar").expect("the bar");
        let sign = cx.debug_bounds("overview-stack-1-checks").expect("a sign");
        assert_eq!(bar.right(), page.right() - px(24.), "one right edge");
        assert_eq!(sign.right(), bar.right());
        assert!(!is_drawn(&mut cx, "overview-checks-in-short"), "beside it");

        cx.simulate_resize(size(px(900.), px(600.)));
        assert!(
            !is_drawn(&mut cx, "overview-checks-bar"),
            "it is further down"
        );
        assert!(is_drawn(&mut cx, "overview-checks-in-short"), "in the head");
        cx.simulate_keystrokes("s");
        assert!(is_drawn(&mut cx, "overview-stack"));
        let page = cx.debug_bounds("the-overview").expect("it is open");
        let stack = cx.debug_bounds("overview-stack").expect("the stack");
        assert_eq!(
            stack.left(),
            page.left() + px(12.),
            "it has the whole width"
        );
        assert_eq!(stack.right(), page.right() - px(12.));
    }

    #[gpui::test]
    fn a_line_of_code_in_a_description_is_never_broken(cx: &mut TestAppContext) {
        let (_, mut cx) = with_the_code(cx);
        cx.simulate_resize(size(px(900.), px(600.)));
        cx.simulate_keystrokes("cmd-] cmd-] cmd-shift-d i");
        cx.run_until_parked();
        let middle = cx
            .debug_bounds("the-overview")
            .expect("it is open")
            .center();
        let drawn = |cx: &mut VisualTestContext, what: &str| {
            (0..60).find_map(|nth| {
                let name: &'static str = format!("overview-description-{nth}-{what}").leak();
                cx.debug_bounds(name)
            })
        };
        let scroll = |cx: &mut VisualTestContext, x: f32, y: f32, at| {
            cx.simulate_event(gpui::ScrollEvent {
                position: at,
                delta: gpui::ScrollDelta::Pixels(point(px(x), px(y))),
                ..Default::default()
            });
            cx.run_until_parked();
        };
        let mut steps = 0..60;
        while drawn(&mut cx, "code").is_none_or(|it| it.bottom() > px(560.)) {
            steps.next().expect("the code comes in sight");
            scroll(&mut cx, 0., -60., middle);
        }
        let room = drawn(&mut cx, "code").expect("the code");
        let lines = drawn(&mut cx, "lines").expect("its lines");
        assert!(lines.size.width > room.size.width, "{lines:?} in {room:?}");

        scroll(&mut cx, -40., 0., room.center());
        let aside = drawn(&mut cx, "lines").expect("its lines");
        assert_eq!(aside.left(), lines.left() - px(40.));
        assert_eq!(aside.top(), lines.top());
        // The wheel over it scrolls the overview all the same.
        scroll(&mut cx, 0., -20., room.center());
        let further = drawn(&mut cx, "lines").expect("its lines");
        assert_eq!(further.top(), lines.top() - px(20.));
        assert_eq!(further.left(), aside.left());
    }

    /// The list of the stamps in the window, opened by its button.
    fn with_the_list(cx: &mut TestAppContext) -> (Entity<HqWindow>, VisualTestContext) {
        let (hq, mut cx) = with_the_code(cx);
        let button = cx.debug_bounds("stamps").expect("the button is drawn");
        click(&mut cx, button.center(), 1);
        cx.run_until_parked();
        assert!(cx.debug_bounds("the-stamps").is_some(), "the list is open");
        (hq, cx)
    }

    fn stamps_in(
        hq: &Entity<HqWindow>,
        cx: &mut VisualTestContext,
    ) -> komrade_hq_change::StampsView {
        cx.run_until_parked();
        cx.update(|_, cx| hq.read(cx).hq.view().stamps.clone())
    }

    #[gpui::test]
    fn the_strip_of_a_review_is_under_the_code_and_takes_its_verdict_and_my_words(
        cx: &mut TestAppContext,
    ) {
        use komrade_hq_change::FinishingStage;

        let (hq, mut cx) = with_the_code(cx);
        let strip = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|_, cx| hq.read(cx).hq.view().finishing)
        };
        let focus = |cx: &mut VisualTestContext| cx.update(|_, cx| hq.read(cx).hq.focus());
        let button = cx.debug_bounds("review").expect("it is in the head");
        click(&mut cx, button.center(), 1);
        assert!(strip(&mut cx).is_some());
        assert_eq!(focus(&mut cx), Focus::Tab);
        let drawn = cx.debug_bounds("finishing").expect("the strip is drawn");
        let line = cx.debug_bounds("numbers:1").expect("the code is drawn");
        assert!(line.bottom() < drawn.top());
        assert!(drawn.bottom() <= px(900.));

        let words = cx.debug_bounds("words-of-the-review").expect("drawn");
        let letter = cx.debug_bounds("letter:A").expect("it is drawn");
        assert_eq!(letter.left(), words.left(), "they are in line");

        cx.simulate_keystrokes("r");
        assert_eq!(focus(&mut cx), Focus::TextInPlace);
        let while_i_write = cx.debug_bounds("finishing").expect("it is drawn");
        assert_eq!(while_i_write, drawn, "the strip does not jump");
        cx.simulate_input("The name first");
        let written = strip(&mut cx).expect("it is open").words;
        assert_eq!(written.as_str(), "The name first");
        cx.simulate_keystrokes("escape");
        assert_eq!(focus(&mut cx), Focus::Tab);
        cx.simulate_keystrokes("escape");
        assert_eq!(strip(&mut cx), None);
        assert!(cx.debug_bounds("finishing").is_none());

        cx.simulate_keystrokes("shift-r c");
        cx.simulate_input(", please");
        let written = strip(&mut cx).expect("it is open").words;
        assert_eq!(written.as_str(), "The name first, please");
        // The press takes the keys from the words, and the click finishes all the same.
        let finish = cx.debug_bounds("finish-the-review").expect("it is drawn");
        click(&mut cx, finish.center(), 1);
        assert_eq!(strip(&mut cx), None, "it is kept");
        assert_eq!(focus(&mut cx), Focus::Tab);
        assert_eq!(stamps_in(&hq, &mut cx).not_sent, 0, "they went along");
        cx.simulate_keystrokes("shift-r");
        let again = strip(&mut cx).expect("it opens for the next one");
        assert_eq!(again.words.as_str(), "");
        let to_choose = FinishingStage::Choosing {
            chosen: None,
            refused: None,
        };
        assert_eq!(again.stage, to_choose);
    }

    #[gpui::test]
    fn the_list_of_the_stamps_has_the_keys_until_i_go_to_the_code_of_a_row(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = with_the_list(cx);
        let at = |cx: &mut VisualTestContext| {
            let list = stamps_in(&hq, cx).list;
            list.and_then(|list| list.at)
        };
        let row_before = cx.update(|_, cx| hq.read(cx).hq.view().inbox.open.clone());
        assert_eq!(at(&mut cx), Some(0));
        // J goes through the inbox elsewhere.
        cx.simulate_keystrokes("j down");
        assert_eq!(at(&mut cx), Some(1));
        let row = cx.update(|_, cx| hq.read(cx).hq.view().inbox.open.clone());
        assert_eq!(row, row_before);

        cx.simulate_keystrokes("enter");
        assert_eq!(stamps_in(&hq, &mut cx).list, None);
        let selection = files_in(&hq, &mut cx).selection.expect("its code");
        assert_eq!(selection.rows(), 17..18, "the second one of the file");
        let focus = cx.update(|_, cx| hq.read(cx).hq.focus());
        assert_eq!(focus, Focus::Tab);
    }

    #[gpui::test]
    fn the_right_button_on_a_row_of_the_list_changes_its_stamp_and_leaves_the_list_open(
        cx: &mut TestAppContext,
    ) {
        use komrade_hq_change::{ListRow, RowStands, words};

        let (hq, mut cx) = with_the_list(cx);
        let rows = |cx: &mut VisualTestContext| {
            let list = stamps_in(&hq, cx).list.expect("the list is open");
            let rows = list.rows.into_iter().filter_map(|row| match row {
                ListRow::Stamp(row) => Some((row.number, words::kind(row.kind).0, row.stands)),
                ListRow::Change(_) | ListRow::Resolved { .. } => None,
            });
            rows.collect::<Vec<_>>()
        };
        let row = |cx: &mut VisualTestContext, number: u32| {
            let name: &'static str = format!("stamp:{number}").leak();
            cx.debug_bounds(name).expect("the row is drawn").center()
        };
        let before = rows(&mut cx);
        let not_sent = before.iter().find(|it| it.2 == RowStands::NotSent);
        let (number, ..) = *not_sent.expect("one was not sent");
        let letter = |cx: &mut VisualTestContext| {
            let rows = rows(cx);
            rows.iter().find(|it| it.0 == number).expect("it stays").1
        };

        let at = row(&mut cx, number);
        right_button(&mut cx, at, (0., 40.), LetGo::Now);
        assert_eq!(letter(&mut cx), "B");
        right_button(&mut cx, at, (0., 0.), LetGo::Now);
        the_ring_is_drawn(&mut cx);
        assert!(cx.debug_bounds("ring").is_some());
        cx.simulate_keystrokes("m");
        assert_eq!(letter(&mut cx), "M");
        assert!(cx.debug_bounds("ring").is_none());
        right_button(&mut cx, at, (0., 0.), LetGo::Now);
        cx.simulate_keystrokes("escape");
        assert_eq!(stamps_in(&hq, &mut cx).ring, None);
        assert_eq!(rows(&mut cx).len(), before.len(), "the list is there still");

        let sent = before.iter().find(|it| it.2 == RowStands::Sent);
        let sent = row(&mut cx, sent.expect("one was sent").0);
        let now = rows(&mut cx);
        right_button(&mut cx, sent, (0., 40.), LetGo::Now);
        right_button(&mut cx, sent, (0., 0.), LetGo::Now);
        assert_eq!(stamps_in(&hq, &mut cx).ring, None);
        assert_eq!(rows(&mut cx), now);
    }

    #[gpui::test]
    fn a_click_next_to_the_list_closes_it_and_one_in_it_goes_to_the_code_in_another_file(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = with_the_list(cx);
        let list = cx.debug_bounds("the-stamps").expect("it is drawn");
        click(&mut cx, point(list.left() - px(40.), list.center().y), 1);
        assert_eq!(stamps_in(&hq, &mut cx).list, None);
        assert_eq!(files_in(&hq, &mut cx).selection, None, "and does no more");

        let button = cx.debug_bounds("stamps").expect("the button is drawn");
        click(&mut cx, button.center(), 1);
        cx.run_until_parked();
        let row = cx.debug_bounds("stamp:4").expect("Rename is in the list");
        click(&mut cx, row.center(), 1);
        assert_eq!(stamps_in(&hq, &mut cx).list, None);
        let files = files_in(&hq, &mut cx);
        let shown = files.code.file().expect("one file");
        assert_eq!(shown.head.path.as_str(), "gadgets_api/src/revision.rs");
        assert!(files.selection.is_some());
    }

    #[gpui::test]
    fn i_write_my_words_in_a_row_of_the_list_and_send_them_all(cx: &mut TestAppContext) {
        let (hq, mut cx) = with_the_list(cx);
        cx.simulate_keystrokes("c");
        cx.run_until_parked();
        let field = cx.debug_bounds("my-words-in-the-list");
        let field = field.expect("the field is in the row");
        assert!(field.size.height > px(16.));
        cx.simulate_input("which one");
        cx.simulate_keystrokes("enter");
        assert!(cx.debug_bounds("my-words-in-the-list").is_none());
        let list = stamps_in(&hq, &mut cx).list.expect("the list stays");
        let komrade_hq_change::ListRow::Stamp(row) = &list.rows[0] else {
            panic!("a stamp");
        };
        let words = row.words.as_ref().map(|words| words.as_str());
        assert_eq!(words, Some("which one"));

        assert!(cx.debug_bounds("not-sent:Cargo.toml").is_some());
        cx.simulate_keystrokes("shift-t");
        assert_eq!(stamps_in(&hq, &mut cx).not_sent, 0);
        assert!(cx.debug_bounds("not-sent:Cargo.toml").is_none());
        assert!(cx.debug_bounds("stamps-not-sent").is_none());
    }

    #[gpui::test]
    fn the_button_of_a_toast_goes_to_the_stamp_that_could_not_be_read_from_another_workspace(
        cx: &mut TestAppContext,
    ) {
        let feed = Feed::FixturesSending(SendingScene::NotRead);
        let (hq, mut cx) = window_over(feed, KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        cx.simulate_keystrokes("cmd-shift-d");
        cx.run_until_parked();
        let open = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| hq.read(cx).hq.view().inbox.open.clone())
        };
        let sent_from = open(&mut cx);
        let run = |command: Command, cx: &mut VisualTestContext| {
            cx.update(|window, cx| hq.update(cx, |hq, cx| hq.command(command, window, cx)));
            cx.run_until_parked();
        };
        run(
            Command::Change(komrade_hq_change::ChangeCommand::Send),
            &mut cx,
        );
        assert_eq!(stamps_in(&hq, &mut cx).list, None);
        run(Command::Inbox(InboxCommand::NextWorkspace), &mut cx);
        assert_ne!(open(&mut cx), sent_from);
        run(
            Command::Shell(ShellCommand::Show(Screen::WalkieTalkie)),
            &mut cx,
        );

        let toast = cx.update(|_, cx| hq.read(cx).hq.view().toasts[0].id);
        let press = ShellCommand::Toast {
            id: toast,
            command: ToastCommand::Press,
        };
        run(Command::Shell(press), &mut cx);
        assert_eq!(open(&mut cx), sent_from);
        assert!(cx.debug_bounds("the-stamps").is_some(), "the list is open");
        let list = stamps_in(&hq, &mut cx).list.expect("it is open");
        let at = list.at.expect("I am at it");
        let komrade_hq_change::ListRow::Stamp(row) = &list.rows[at] else {
            panic!("a stamp");
        };
        assert_eq!(row.stands, komrade_hq_change::RowStands::HoldsUp);
        let (focus, toasts) = cx.update(|_, cx| {
            let hq = &hq.read(cx).hq;
            (hq.focus(), hq.view().toasts.len())
        });
        assert_eq!((focus, toasts), (Focus::Tab, 0));
    }

    #[gpui::test]
    fn i_pick_a_session_of_the_workspace_for_the_stamps(cx: &mut TestAppContext) {
        use komrade_hq_change::Picked;

        let (hq, mut cx) = window_over(Feed::FixturesOfThreeSessions, KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        cx.simulate_keystrokes("cmd-shift-d");
        cx.run_until_parked();
        let button = cx.debug_bounds("stamps").expect("the button is drawn");
        click(&mut cx, button.center(), 1);
        cx.run_until_parked();
        let codex = cx.debug_bounds("to:codex").expect("it is under the list");
        click(&mut cx, codex.center(), 1);
        let list = stamps_in(&hq, &mut cx).list.expect("the list stays");
        let mut picked = list.sessions.iter().filter(|(_, it)| *it == Picked::Yes);
        assert_eq!(
            picked.next().map(|(it, _)| &it.id),
            Some(&fixtures::codex())
        );
    }

    #[gpui::test]
    fn a_click_asks_again_for_what_is_resolved(cx: &mut TestAppContext) {
        let (hq, mut cx) = with_the_list(cx);
        let before = stamps_in(&hq, &mut cx).not_sent;
        let line = cx.debug_bounds("resolved").expect("the folded line");
        click(&mut cx, line.center(), 1);
        cx.run_until_parked();
        let again = cx.debug_bounds("again:9").expect("it is under the line");
        click(&mut cx, again.center(), 1);
        let now = stamps_in(&hq, &mut cx);
        assert_eq!(now.not_sent, before + 1);
        assert!(now.list.is_some());
    }

    #[gpui::test]
    fn a_click_on_the_word_of_a_stamp_or_on_its_letter_selects_what_it_is_on(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = with_the_code(cx);
        let selected = |cx: &mut VisualTestContext| files_in(&hq, cx).selection;
        // Why? on the version, and words of mine on a line below it.
        let word = cx.debug_bounds("word:1").expect("it is drawn");
        click(&mut cx, word.center(), 1);
        let part = selected(&mut cx).expect("the version");
        assert_eq!((part.rows(), part.is_empty()), (11..12, false));

        let letter = cx.debug_bounds("letter:2").expect("it is drawn");
        click(&mut cx, letter.center(), 1);
        let line = selected(&mut cx).expect("the line");
        assert_eq!((line.rows(), line.is_empty()), (17..18, true));
    }

    #[gpui::test]
    fn an_answer_opens_under_its_line_and_the_code_goes_on_below_it(cx: &mut TestAppContext) {
        use komrade_hq_change::ChangeCommand;

        let (hq, mut cx) = with_the_code(cx);
        let path = komrade_hq_shell::FilePath::new("gadgets_api/src/revision.rs");
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let command = Command::Change(ChangeCommand::SelectFile { path });
                hq.command(command, window, cx);
            });
        });
        cx.run_until_parked();
        let row = |cx: &mut VisualTestContext, row: usize| {
            cx.debug_bounds(format!("numbers:{row}").leak())
                .expect("the line is drawn")
        };
        let is_open = |cx: &mut VisualTestContext| files_in(&hq, cx).answer.is_some();
        let word = |cx: &mut VisualTestContext| {
            let word = cx.debug_bounds("answered:6").expect("it was answered");
            word.center()
        };

        let at = word(&mut cx);
        click(&mut cx, at, 1);
        let files = files_in(&hq, &mut cx);
        let under = files.answer.as_ref().expect("it is open").under.row;
        let line = row(&mut cx, under);
        let answer = cx.debug_bounds("the-answer").expect("it is drawn");
        assert_eq!(answer.top(), line.bottom());
        let rows = answer.size.height / line.size.height;
        assert_eq!(rows, rows.round(), "the code goes on at a whole row");
        let said = cx.debug_bounds("said:20").expect("it is in it");
        assert!(said.top() > answer.top() && said.bottom() < answer.bottom());
        let below = row(&mut cx, under + 1);
        assert_eq!(below.top(), answer.bottom());

        // A click on the answer is none on the code, and one below it is on the line that I see there.
        let before = files.selection;
        click(&mut cx, said.center(), 1);
        assert_eq!(files_in(&hq, &mut cx).selection, before);
        click(&mut cx, below.center(), 1);
        let marked = files_in(&hq, &mut cx).selection.map(|it| it.rows());
        assert_eq!(marked, Some(under + 1..under + 2));
        assert!(is_open(&mut cx));

        // `esc` ends that mark first.
        cx.simulate_keystrokes("escape");
        assert!(is_open(&mut cx));
        cx.simulate_keystrokes("escape");
        assert!(!is_open(&mut cx));
        assert!(cx.debug_bounds("the-answer").is_none());
        assert_eq!(row(&mut cx, under), line, "nothing above it moved");
        assert_eq!(row(&mut cx, under + 1).top(), line.bottom());

        let at = row(&mut cx, under);
        click(&mut cx, at.center(), 1);
        cx.simulate_keystrokes("enter");
        assert!(is_open(&mut cx));
    }

    #[gpui::test]
    fn a_selection_goes_on_over_an_open_answer_and_ends_there(cx: &mut TestAppContext) {
        use komrade_hq_change::{ChangeCommand, Gesture};

        let (hq, mut cx) = with_the_code(cx);
        let path = komrade_hq_shell::FilePath::new("gadgets_api/src/revision.rs");
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let command = Command::Change(ChangeCommand::SelectFile { path });
                hq.command(command, window, cx);
            });
        });
        cx.run_until_parked();
        let word = cx.debug_bounds("answered:6").expect("it was answered");
        click(&mut cx, word.center(), 1);
        let files = files_in(&hq, &mut cx);
        let under = files.answer.as_ref().expect("it is open").under.row;
        let selected = |cx: &mut VisualTestContext| {
            let selection = files_in(&hq, cx).selection.expect("code is selected");
            (selection.rows(), selection.gesture())
        };
        let (left, no_keys) = (MouseButton::Left, gpui::Modifiers::default());
        for (from, rows) in [
            (under - 1, under - 1..under + 1),
            (under + 2, under..under + 3),
        ] {
            let numbers = cx.debug_bounds(format!("numbers:{from}").leak());
            let numbers = numbers.expect("the line is drawn");
            let in_the_code = point(numbers.right() + px(60.), numbers.center().y);
            let answer = cx.debug_bounds("the-answer").expect("it is drawn");
            cx.simulate_mouse_down(in_the_code, left, no_keys);
            cx.run_until_parked();
            cx.simulate_mouse_move(answer.center(), left, no_keys);
            cx.run_until_parked();
            assert_eq!(selected(&mut cx), (rows.clone(), Gesture::Dragging));
            cx.simulate_mouse_up(answer.center(), left, no_keys);
            cx.run_until_parked();
            assert_eq!(selected(&mut cx), (rows, Gesture::Done));
        }
    }

    #[gpui::test]
    fn an_answer_that_opens_at_the_end_of_what_i_see_comes_in_sight(cx: &mut TestAppContext) {
        use komrade_hq_change::ChangeCommand;

        let (hq, mut cx) = with_the_code(cx);
        let path = komrade_hq_shell::FilePath::new("gadgets_api/src/revision.rs");
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let command = Command::Change(ChangeCommand::SelectFile { path });
                hq.command(command, window, cx);
            });
        });
        cx.run_until_parked();
        let last = {
            let files = files_in(&hq, &mut cx);
            let mut stamps = files.stamps.iter();
            let stamp = stamps.find(|it| it.number == 6).expect("it is there");
            stamp.place.new.expect("new lines")
        };
        let word = cx.debug_bounds("answered:6").expect("it is drawn");
        // The window ends a little below the lines of the stamp.
        let height = word.bottom() + word.size.height * (last.count + 1) as f32;
        cx.simulate_resize(size(px(1440.), height));
        cx.run_until_parked();
        let word = cx.debug_bounds("answered:6").expect("it is still in sight");
        click(&mut cx, word.center(), 1);
        cx.run_until_parked();
        let answer = cx.debug_bounds("the-answer").expect("it is drawn");
        assert!(answer.bottom() <= height, "{answer:?} is within {height:?}");
    }

    #[gpui::test]
    fn a_key_is_found_by_what_it_types_on_another_keyboard(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        let list = |cx: &mut VisualTestContext| cx.update(|_, cx| hq.read(cx).hq.view().list);
        // `\` as gpui has it on a French keyboard, and on a German one.
        cx.simulate_keystrokes("alt-/->\\");
        assert_eq!(list(&mut cx), Panel::Hidden);
        cx.simulate_keystrokes("alt-/->\\");
        assert_eq!(list(&mut cx), Panel::Shown);

        // `⌘]` and `⌘[` on a German one.
        let open = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| hq.read(cx).hq.view().inbox.open.clone())
        };
        let first = open(&mut cx);
        cx.simulate_keystrokes("alt-cmd-6->]");
        assert_ne!(open(&mut cx), first);
        cx.simulate_keystrokes("alt-cmd-5->[");
        assert_eq!(open(&mut cx), first);
    }

    #[gpui::test]
    fn nothing_that_i_do_over_fixtures_is_kept(cx: &mut TestAppContext) {
        let directory = tempfile::tempdir().expect("a directory");
        let kept = KeptIn::Files {
            settings: directory.path().join("hq.toml"),
            recently_opened: directory.path().join("recently.toml"),
            in_front: directory.path().join("in-front.toml"),
        };
        let (hq, mut cx) = window_over(Feed::Fixtures, kept, cx);
        cx.simulate_keystrokes("cmd-k");
        cx.simulate_input("links");
        cx.simulate_keystrokes("enter cmd-shift-d alt-a");
        let scope = cx.update(|_, cx| hq.read(cx).hq.settings().change.scope);
        assert_eq!(scope, komrade_hq_change::DiffScope::AllFiles);
        let written = std::fs::read_dir(directory.path()).expect("it is read");
        assert_eq!(written.count(), 0);
    }

    #[gpui::test]
    fn the_code_gets_the_room_of_a_list_that_is_hidden(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        let columns = |cx: &mut VisualTestContext| cx.update(|_, cx| hq.read(cx).columns);
        let before = columns(&mut cx);
        cx.simulate_keystrokes("\\");
        assert!(columns(&mut cx) > before);
        cx.simulate_keystrokes("\\");
        assert_eq!(columns(&mut cx), before);
    }

    #[test]
    fn what_is_kept_is_read_back_and_a_file_that_cannot_be_read_is_left_out() {
        let directory = tempfile::tempdir().expect("a directory");
        let kept = KeptIn::Files {
            settings: directory.path().join("config/hq.toml"),
            recently_opened: directory.path().join("data/recently.toml"),
            in_front: directory.path().join("data/in-front.toml"),
        };
        assert_eq!(kept.recently_opened(), RecentlyOpened::default());
        let recently = RecentlyOpened::read("workspaces = [\"main\"]").expect("it reads");
        kept.keep_recently_opened(&recently);
        assert_eq!(kept.recently_opened(), recently);

        assert_eq!(kept.in_front(), LeftInFront::default());
        let text = "[[workspaces]]\nworkspace = \"platform/main\"\nat = \"changes\"\nshown = []";
        let left = LeftInFront::read(text).expect("it reads");
        kept.keep_in_front(left.clone());
        assert_eq!(kept.in_front(), left);
        // Another window kept that, and this one keeps its own next to it.
        let mine = LeftInFront::read(&text.replace("main", "fix")).expect("it reads");
        kept.keep_in_front(mine.clone());
        assert_eq!(kept.in_front(), left.with(mine));
        let files = std::fs::read_dir(directory.path().join("data")).expect("it is there");
        assert_eq!(files.count(), 2, "no other file is left there");

        let mut settings = Settings::default();
        settings.change.file_tree = FileTree::Hidden;
        kept.keep(settings.clone());
        assert_eq!(kept.settings(), settings);

        let file = directory.path().join("data/recently.toml");
        std::fs::write(file, "workspaces = 3").expect("it is written");
        assert_eq!(kept.recently_opened(), RecentlyOpened::default());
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
                assert!(hq.inbox.has_the_keys(window, cx));
            });
        });

        let wait = WARNING_SHOWN_FOR.to_std().expect("a duration");
        // The window wakes for one thing at a time: for the terminal of the session, and for the workspace that counts
        // as opened, before the warning.
        for _ in 0..5 {
            cx.executor().advance_clock(wait);
            cx.run_until_parked();
        }
        cx.update(|_, cx| assert_eq!(hq.read(cx).hq.view().toasts, []));
    }

    /// The inbox of the fixtures with a workspace that it did not have, `gadgets/new`, in the group that is listed
    /// first. It is the newest, and has no agent.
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
        new.full_title = Some("gadgets/new".to_owned());
        new.adoption = None;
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
            filter: komrade_hq_inbox::Filter::All,
        };
        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                hq.command(Command::Inbox(all), window, cx);
                // The newest comes first, but for a workspace whose agent is at work or asks me something.
                let now = Utc::now();
                let no_agents = Input::SessionsRefused(Refusal::NotServed);
                hq.arrive(no_agents, now, window, cx);
                let asked_elsewhere = Input::Mail(fixtures::mail_at(now));
                hq.arrive(asked_elsewhere, now, window, cx);
            });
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
    fn a_workspace_that_i_make_is_selected_and_in_sight_below_one_with_an_agent_at_work(
        cx: &mut TestAppContext,
    ) {
        let feed = Feed::FixturesCreating(fixtures::Creating::Unanswered);
        let (hq, mut cx) = window_over(feed, KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(1200.), px(300.)));
        cx.run_until_parked();
        let new = RowId::new("worktree:/work/new");
        let is_in_sight = |hq: &HqWindow| {
            let in_sight = hq.inbox.in_sight(hq.hq.view().inbox);
            in_sight.tiles().iter().any(|(id, _)| *id == new)
        };
        let arrive = |input: Input, cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                hq.update(cx, |hq, cx| {
                    hq.arrive(input, Utc::now(), window, cx);
                    is_in_sight(hq)
                })
            })
        };
        let by_another = arrive(with_a_new_tile(Utc::now()), &mut cx);
        assert!(!by_another, "one that I did not make stays below");
        arrive(Input::Review(fixtures::snapshot_at(Utc::now())), &mut cx);

        cx.simulate_keystrokes("n");
        cx.simulate_input("new");
        cx.run_until_parked();
        let effects = cx.update(|_, cx| {
            hq.update(cx, |hq, _| {
                let create = Command::Start(StartCommand::Create);
                hq.hq.handle(Input::Command(create), Utc::now())
            })
        });
        let question = effects.iter().find_map(|effect| match effect {
            Effect::StartWorkspace { question, .. } => Some(*question),
            _ => None,
        });
        let outcome = Outcome::Made {
            workspace: "gadgets/new".parse().expect("an address"),
            session: None,
        };
        let question = question.expect("a workspace is made");
        arrive(Input::WorkStarted { question, outcome }, &mut cx);
        cx.run_until_parked();

        assert!(arrive(with_a_new_tile(Utc::now()), &mut cx));
        cx.update(|_, cx| {
            let inbox = hq.read(cx).hq.view().inbox;
            let tiles: Vec<_> = inbox.groups.iter().flat_map(|it| it.tiles()).collect();
            let selected = tiles.iter().position(|tile| tile.selected);
            let selected = selected.expect("a tile is selected");
            assert_eq!(tiles[selected].id, new);
            assert!(selected > 0, "the agent at work comes first");
        });
    }

    #[gpui::test]
    fn the_line_i_am_at_in_the_palette_stays_in_sight_when_one_comes_above_it(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.simulate_keystrokes("cmd-k");
        let at = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let hq = hq.read(cx);
                let palette = hq.hq.view().palette.expect("it is open");
                assert!(hq.palette.has_the_selected_in_sight(palette));
                (palette.at.expect("a line"), palette.lines.len())
            })
        };
        let (_, lines) = at(&mut cx);
        cx.simulate_keystrokes(&vec!["down"; lines].join(" "));
        let (last, _) = at(&mut cx);
        assert_eq!(last, lines - 1);

        cx.update(|window, cx| {
            hq.update(cx, |hq, cx| {
                let now = Utc::now();
                hq.arrive(with_a_new_tile(now), now, window, cx);
            });
        });
        cx.run_until_parked();
        assert!(at(&mut cx).0 > last);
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

    /// Longer than a session is in front before it is attached to.
    const ATTACHES_IN: Duration = Duration::from_secs(1);

    /// The row that the cursor of the terminal that I am at is in, as text.
    fn row_of_the_cursor(hq: &Entity<HqWindow>, cx: &mut VisualTestContext) -> String {
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shown = hq.read(cx).hq.view().terminals.mine();
            let shown = shown.expect("I am at a session");
            let row = shown.screen.cursor_at.row;
            shown.screen.rows[row].text()
        })
    }

    #[gpui::test]
    fn what_i_type_goes_into_the_session_that_has_the_keys(cx: &mut TestAppContext) {
        let (hq, mut cx) = window(cx);
        cx.executor().advance_clock(ATTACHES_IN);
        cx.run_until_parked();
        cx.simulate_keystrokes("t");
        let inbox =
            |cx: &mut VisualTestContext| cx.update(|_, cx| hq.read(cx).hq.view().inbox.clone());
        let before = inbox(&mut cx);

        // They are commands of the list elsewhere, and a tab would take the keys away.
        cx.simulate_input("j/");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("x");
        assert_eq!(row_of_the_cursor(&hq, &mut cx), "> j/    x");
        assert_eq!(inbox(&mut cx), before);

        cx.simulate_keystrokes("enter");
        cx.simulate_input("y");
        assert_eq!(row_of_the_cursor(&hq, &mut cx), "y");

        cx.simulate_keystrokes("cmd-=");
        let zoom = cx.update(|_, cx| hq.read(cx).hq.settings().terminal_zoom);
        assert_eq!(zoom.percent(), 110);

        cx.simulate_keystrokes("cmd-l j");
        assert_ne!(inbox(&mut cx), before, "a key is a command again");
    }

    #[gpui::test]
    fn the_key_that_brings_me_into_a_session_types_nothing_there_while_i_hold_it(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        cx.executor().advance_clock(ATTACHES_IN);
        cx.run_until_parked();

        hold(&hq, "enter", &mut cx);
        cx.update(|_, cx| assert_eq!(hq.read(cx).hq.focus(), Focus::Session));
        cx.simulate_input("y");
        assert_eq!(row_of_the_cursor(&hq, &mut cx), "> y");

        cx.simulate_keystrokes("cmd-l t");
        let text = "t".to_owned();
        let typed = TerminalInput::Typed { text };
        cx.update(|_, cx| {
            hq.update(cx, |hq, _| {
                hq.is_held = || true;
                assert!(hq.is_left_over(&typed), "I still hold the key");
                hq.is_held = || false;
                assert!(!hq.is_left_over(&typed), "I pressed it again");
                hq.is_held = || true;
                assert!(!hq.is_left_over(&typed), "it went down in the session");
                hq.is_held = || false;
            });
        });
    }

    #[gpui::test]
    fn a_click_in_another_pane_brings_the_keys_there_and_each_session_has_its_own_room(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window_over(Feed::FixturesOfThreeSessions, KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        cx.simulate_keystrokes("t cmd-shift-right");
        cx.run_until_parked();
        cx.executor().advance_clock(ATTACHES_IN);
        cx.run_until_parked();
        let at = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                let hq = hq.read(cx);
                let view = hq.hq.view();
                let front = view.tabs.mine().and_then(|it| it.front());
                (
                    front.map(|it| it.name.to_owned()),
                    view.focus,
                    hq.terminal.has_the_keys(window),
                )
            })
        };
        let in_a_session = |name: &str| (Some(name.to_owned()), Focus::Session, true);
        let moved = at(&mut cx);
        let name = moved.0.clone().expect("a session is in front");
        assert_eq!(moved, in_a_session(&name));

        // The list, and then two panes that share the room.
        let click = |x, cx: &mut VisualTestContext| {
            cx.simulate_click(point(px(x), px(400.)), gpui::Modifiers::default());
        };
        click(400., &mut cx);
        assert_eq!(at(&mut cx), in_a_session("codex"));
        cx.simulate_input("left");
        assert!(row_of_the_cursor(&hq, &mut cx).ends_with("left"));
        click(1100., &mut cx);
        assert_eq!(at(&mut cx), in_a_session(&name));
        assert!(!row_of_the_cursor(&hq, &mut cx).contains("left"));

        let rooms = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let terminals = hq.read(cx).hq.view().terminals.in_sight.iter();
                let rooms = terminals.map(|it| it.room.expect("it was drawn").columns());
                rooms.collect::<Vec<_>>()
            })
        };
        let both = rooms(&mut cx);
        assert_eq!(both.len(), 2);
        cx.simulate_keystrokes("cmd-shift-left");
        cx.run_until_parked();
        let alone = rooms(&mut cx);
        assert_eq!(alone.len(), 1);
        assert!(alone[0] >= both[0] + both[1], "{alone:?} and {both:?}");
    }

    /// The name of each tab, by pane.
    fn tabs_by_pane(hq: &Entity<HqWindow>, cx: &mut VisualTestContext) -> Vec<Vec<String>> {
        cx.run_until_parked();
        cx.update(|_, cx| {
            let view = hq.read(cx).hq.view();
            let panes = view.tabs.panes.iter().map(|pane| {
                let names = pane.tabs.iter().map(|it| it.name.to_owned());
                names.collect()
            });
            panes.collect()
        })
    }

    #[gpui::test]
    fn a_tab_is_dragged_to_an_edge_and_the_line_that_makes_is_dragged_too(cx: &mut TestAppContext) {
        let (hq, mut cx) = window_over(Feed::FixturesOfThreeSessions, KeptIn::Nowhere, cx);
        cx.simulate_resize(size(px(1440.), px(900.)));
        cx.run_until_parked();
        let before = tabs_by_pane(&hq, &mut cx);
        let bounds = |name: &str, cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                hq.read(cx)
                    .hand
                    .bounds_of(name, &hq.read(cx).hq.view().tabs)
            })
        };
        let codex = bounds("codex", &mut cx).center();
        let no_keys = gpui::Modifiers::default();
        let left = MouseButton::Left;
        let is_dragged = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|_, cx| hq.read(cx).hq.view().tabs.dragged.is_some())
        };

        let front = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|_, cx| {
                let view = hq.read(cx).hq.view();
                let mut tabs = view.tabs.panes.iter().flat_map(|pane| &pane.tabs);
                tabs.find(|it| it.in_front).map(|it| it.name.to_owned())
            })
        };

        // A press that hardly moves is a click.
        assert_ne!(front(&mut cx).as_deref(), Some("codex"));
        cx.simulate_mouse_down(codex, left, no_keys);
        cx.simulate_mouse_move(codex + point(px(3.), px(3.)), left, no_keys);
        assert!(!is_dragged(&mut cx));
        cx.simulate_mouse_up(codex, left, no_keys);
        assert_eq!(front(&mut cx).as_deref(), Some("codex"));

        let at_the_right = point(px(1100.), px(450.));
        cx.simulate_mouse_down(codex, left, no_keys);
        cx.simulate_mouse_move(at_the_right, left, no_keys);
        assert!(is_dragged(&mut cx));
        // I typed in the session last, and it does not hear of the esc that I still hold.
        cx.simulate_input("y");
        cx.simulate_keystrokes("escape");
        assert!(!is_dragged(&mut cx));
        let text = "\u{1b}".to_owned();
        let typed = TerminalInput::Typed { text };
        cx.update(|_, cx| {
            hq.update(cx, |hq, _| {
                assert_eq!(hq.hq.focus(), Focus::Session);
                hq.is_held = || true;
                assert!(hq.is_left_over(&typed));
                hq.is_held = || false;
                assert!(!hq.is_left_over(&typed), "I pressed it again");
            });
        });
        cx.simulate_mouse_up(at_the_right, left, no_keys);
        assert_eq!(tabs_by_pane(&hq, &mut cx), before);

        // Back where it was, it stays, and that is no click on it either.
        let first = bounds(&before[0][0], &mut cx).center();
        click(&mut cx, first, 1);
        let in_front = front(&mut cx);
        cx.simulate_mouse_down(codex, left, no_keys);
        cx.simulate_mouse_move(at_the_right, left, no_keys);
        cx.simulate_mouse_move(codex, left, no_keys);
        cx.simulate_mouse_up(codex, left, no_keys);
        assert_eq!(front(&mut cx), in_front);
        assert_ne!(in_front.as_deref(), Some("codex"));

        cx.simulate_mouse_down(codex, left, no_keys);
        cx.simulate_mouse_move(at_the_right, left, no_keys);
        // As it comes up with ⌃ down.
        cx.simulate_mouse_up(at_the_right, MouseButton::Right, no_keys);
        assert!(!is_dragged(&mut cx));
        let after = tabs_by_pane(&hq, &mut cx);
        assert_eq!(after.len(), 2);
        assert_eq!(after[1], ["codex"]);

        let widths = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|_, cx| {
                let view = hq.read(cx).hq.view();
                let widths = view.tabs.panes.iter().map(|pane| pane.place.width);
                widths.collect::<Vec<_>>()
            })
        };
        let halves = widths(&mut cx);
        let line = cx.debug_bounds("line").expect("it is drawn").center();
        let there = line - point(px(60.), px(0.));
        cx.simulate_mouse_down(line, left, no_keys);
        cx.simulate_mouse_move(there, left, no_keys);
        cx.simulate_mouse_up(there, left, no_keys);
        let dragged = widths(&mut cx);
        assert_eq!(dragged[0] + dragged[1], halves[0] + halves[1]);
        assert!((59..=61).contains(&(halves[0] - dragged[0])), "{dragged:?}");
        assert_eq!(tabs_by_pane(&hq, &mut cx), after);

        click(&mut cx, there, 1);
        click(&mut cx, there, 2);
        assert_eq!(widths(&mut cx), halves);
    }

    #[gpui::test]
    fn a_click_in_the_terminal_gives_it_the_keys_and_one_beside_it_leaves_them_there(
        cx: &mut TestAppContext,
    ) {
        let (hq, mut cx) = window(cx);
        let keys = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                let hq = hq.read(cx);
                (hq.hq.focus(), hq.terminal.has_the_keys(window))
            })
        };
        let width = cx.update(|window, _| f32::from(window.viewport_size().width));
        let (in_the_terminal, in_the_files) = (point(px(500.), px(300.)), width - 20.);
        let click = |at, cx: &mut VisualTestContext| {
            cx.simulate_click(at, gpui::Modifiers::default());
        };
        assert_eq!(keys(&mut cx), (Focus::Commands, false));
        click(in_the_terminal, &mut cx);
        assert_eq!(keys(&mut cx), (Focus::Session, true));
        click(point(px(in_the_files), px(20.)), &mut cx);
        assert_eq!(keys(&mut cx), (Focus::Session, true));
        cx.simulate_keystrokes("cmd-l");
        assert_eq!(keys(&mut cx), (Focus::Commands, false));
    }
}
