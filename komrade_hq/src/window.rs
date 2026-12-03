//! The window: it holds the state, hands it what happens, and draws what it shows.

use std::path::{Path, PathBuf};

use chrono::{FixedOffset, Local, Offset, Utc};
use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, KeyDownEvent, OperatingSystem,
    Render, ScrollHandle, ScrollStrategy, Subscription, Task, UniformListScrollHandle, Window, div,
    font, prelude::*, px, relative,
};
use gpui_component::input::{InputEvent, InputState};
use komrade_hq_state::{ChangeView, Command, Focus, Hq, Input, TreeRow, View, fixtures};
use komrade_review_client::Timestamp;

use crate::code::Painted;
use crate::follow::{Arrived, Effects};
use crate::parts;
use crate::theme::Theme;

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
}

/// The one window of the app.
pub struct HqWindow {
    hq: Hq,
    /// The socket of the daemon whose review the window follows, or none over fixtures.
    socket: Option<PathBuf>,
    /// Where the effects of the state go. A window over fixtures has nobody to ask.
    effects: Option<Effects>,
    search: Entity<InputState>,
    focus: FocusHandle,
    rows: ScrollHandle,
    files: ScrollHandle,
    code: UniformListScrollHandle,
    /// The diff that is drawn, with the colours of its syntax, for as long as the state shows that diff.
    painted: Option<Painted>,
    /// The row and the file whose diff the code shows.
    reading: Option<(String, String)>,
    /// How many columns of its font the code has room for, as the state was last told.
    columns: Option<u32>,
    _subscriptions: Vec<Subscription>,
    _inputs: Option<Task<()>>,
}

impl HqWindow {
    pub(crate) fn new(feed: Feed, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search the inbox"));
        let subscriptions = vec![
            cx.subscribe_in(&search, window, Self::search_changed),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.take(Input::WindowActivated, Utc::now(), cx);
                }
            }),
            cx.observe_window_bounds(window, Self::measure),
        ];
        let mut this = Self {
            hq: Hq::new(),
            socket: None,
            effects: None,
            search,
            focus: cx.focus_handle(),
            rows: ScrollHandle::new(),
            files: ScrollHandle::new(),
            code: UniformListScrollHandle::new(),
            painted: None,
            reading: None,
            columns: None,
            _subscriptions: subscriptions,
            _inputs: None,
        };
        match feed {
            Feed::Fixtures => {
                this.take(Input::Review(fixtures::snapshot()), Utc::now(), cx);
                for (row, files) in fixtures::files() {
                    this.take(Input::Files { row, files }, Utc::now(), cx);
                }
            }
            Feed::Review {
                socket,
                effects,
                mut inputs,
            } => {
                this.socket = Some(socket);
                this.effects = Some(effects);
                this._inputs = Some(cx.spawn(async move |this, cx| {
                    while let Some((input, at)) = inputs.next().await {
                        let taken = this.update(cx, |this, cx| this.take(input, at, cx));
                        if taken.is_err() {
                            return;
                        }
                    }
                }));
                this.take(Input::WindowOpened, Utc::now(), cx);
            }
        }
        this.measure(window, cx);
        window.focus(&this.focus, cx);
        this
    }

    /// The socket of the daemon whose review the window follows, or none over fixtures.
    pub(crate) fn socket(&self) -> Option<&Path> {
        self.socket.as_deref()
    }

    pub(crate) fn search(&self) -> &Entity<InputState> {
        &self.search
    }

    pub(crate) fn rows(&self) -> &ScrollHandle {
        &self.rows
    }

    pub(crate) fn files(&self) -> &ScrollHandle {
        &self.files
    }

    pub(crate) fn code(&self) -> &UniformListScrollHandle {
        &self.code
    }

    /// Tells the state how many columns of its font the code has room for, when that is another number than it
    /// was last told.
    fn measure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = Theme::of(cx);
        let text = cx.text_system();
        let mono = text.resolve_font(&font(theme.mono.clone()));
        let Ok(column) = text.em_advance(mono, theme.code_size) else {
            return;
        };
        let beside = px(parts::INBOX_WIDTH + parts::FILES_WIDTH);
        let room = (window.viewport_size().width - beside).max(px(0.));
        // A part of a column shows no character, and a window is nowhere near `u32::MAX` columns wide.
        let columns = (room / column).floor() as u32;
        if self.columns != Some(columns) {
            self.columns = Some(columns);
            self.take(Input::CodeResized { columns }, Utc::now(), cx);
        }
    }

    /// Hands one input to the state, and does what it asks.
    fn take(&mut self, input: Input, at: Timestamp, cx: &mut Context<Self>) {
        let effects = self.hq.handle(input, at);
        if let Some(run) = &self.effects {
            effects.into_iter().for_each(|effect| run.run(effect));
        }
        cx.notify();
    }

    /// Runs a command, and puts the focus, the search field and the list where the state has them.
    pub(crate) fn command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take(Input::Command(command), Utc::now(), cx);
        let view = self.hq.view();
        self.show_the_search(&view, window, cx);
        self.show_the_selection(&view);
        self.show_the_file(&view);
    }

    /// Runs the command of `key`, when it has one now. Returns whether it had one.
    pub(crate) fn key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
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

    fn search_changed(
        &mut self,
        search: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let searching = self.hq.focus() == Focus::Search;
        match event {
            InputEvent::Change => {
                let query = search.read(cx).value().to_string();
                let held = self.hq.view().inbox.search.map(|search| search.query);
                if held.unwrap_or_default() != query {
                    self.command(Command::Search { query }, window, cx);
                }
            }
            InputEvent::Focus if !searching => self.command(Command::OpenSearch, window, cx),
            InputEvent::Blur if searching => self.command(Command::KeepSearch, window, cx),
            InputEvent::Focus | InputEvent::Blur | InputEvent::PressEnter { .. } => {}
        }
    }

    /// Puts the keys and the text of the search field where the state has them.
    fn show_the_search(&mut self, view: &View, window: &mut Window, cx: &mut Context<Self>) {
        let query = view
            .inbox
            .search
            .as_ref()
            .map(|search| search.query.clone())
            .unwrap_or_default();
        if self.search.read(cx).value().as_ref() != query.as_str() {
            self.search
                .update(cx, |search, cx| search.set_value(query, window, cx));
        }
        let in_the_field = self.search.focus_handle(cx).is_focused(window);
        match self.hq.focus() {
            Focus::Search if !in_the_field => {
                self.search
                    .update(cx, |search, cx| search.focus(window, cx));
            }
            Focus::Inbox if in_the_field || !self.focus.is_focused(window) => {
                window.focus(&self.focus, cx);
            }
            Focus::Search | Focus::Inbox => {}
        }
    }

    /// When I am at another file than before, scrolls the file tree so that it is in sight, and shows its code
    /// from the top.
    fn show_the_file(&mut self, view: &View) {
        let reading = reading(view);
        if self.reading == reading {
            return;
        }
        self.reading = reading;
        self.code.scroll_to_item(0, ScrollStrategy::Top);
        let ChangeView::Files(files) = &view.change else {
            return;
        };
        let at = files
            .tree
            .iter()
            .position(|row| matches!(row, TreeRow::File(file) if file.selected));
        if let Some(at) = at {
            self.files.scroll_to_item(at);
        }
    }

    /// The diff that the state shows, painted. It is painted once for as long as the state shows it.
    fn paint(&mut self, view: &View, theme: &Theme) {
        let diff = match &view.change {
            ChangeView::Files(files) => files.diff.as_ref(),
            ChangeView::NoSelection
            | ChangeView::NoPullRequest
            | ChangeView::Waiting
            | ChangeView::Unreadable => None,
        };
        let painted = self.painted.take().zip(diff);
        self.painted = match painted {
            Some((painted, diff)) if painted.is_of(diff) => Some(painted),
            _ => diff.map(|diff| Painted::of(diff, theme)),
        };
    }

    /// Scrolls the list so that the selected row is in sight.
    fn show_the_selection(&self, view: &View) {
        let mut at = 0;
        for group in &view.inbox.groups {
            at += usize::from(group.title.is_some());
            for row in &group.rows {
                if row.selected {
                    self.rows.scroll_to_item(at);
                    return;
                }
                at += 1;
            }
        }
    }
}

/// The selected row and the file I am at in it, when the window shows the diff of one.
fn reading(view: &View) -> Option<(String, String)> {
    let ChangeView::Files(files) = &view.change else {
        return None;
    };
    let rows = view.inbox.groups.iter().flat_map(|group| &group.rows);
    let row = rows.into_iter().find(|row| row.selected)?;
    Some((row.id.clone(), files.diff.as_ref()?.path.clone()))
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

impl Render for HqWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = self.hq.view();
        let theme = Theme::of(cx).clone();
        let now = Utc::now();
        let zone = zone();
        self.paint(&view, &theme);
        div()
            .id("hq")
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
            .child(parts::titlebar(&view, self.socket.is_none(), &theme))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(parts::inbox(self, &view, &theme, now, zone, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(parts::strip(view.strip.as_ref(), &theme))
                            .child(parts::change(
                                self,
                                &view,
                                self.painted.as_ref(),
                                &theme,
                                cx,
                            ))
                            .child(parts::hints(&view.hints, &theme)),
                    ),
            )
    }
}
