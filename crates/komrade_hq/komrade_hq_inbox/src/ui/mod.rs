//! The view of the inbox, drawn with gpui: the list with its search and its sources.
//!
//! It draws what [`InboxView`] shows and decides nothing: a click and a key run a command of the inbox, through
//! the [`Run`] that the app hands in.

mod list;
mod mail;
mod question;
mod tiles;

use std::path::Path;
use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{
    AnyElement, App, AppContext, Entity, Focusable, IntoElement, Pixels, ScrollHandle, Size, Window,
};
use gpui_component::input::{InputEvent, InputState};
use komrade_hq_shell::{Area, Connection, Focus, Timestamp};
use komrade_hq_theme::Theme;

use crate::ending::{QuestionView, Toward};
use crate::state::InboxCommand;
use crate::view::InboxView;

pub use list::{WIDTH, notice};
pub use question::WIDTH as QUESTION_WIDTH;
pub use tiles::{BeforeACommand, InSight};

/// What a click or a key of the view does: it runs a command of the inbox.
pub type Run = Rc<dyn Fn(InboxCommand, &mut Window, &mut App)>;

/// What the list is told that the inbox does not hold: how its stream stands, where the keys are, and what time
/// it is.
#[derive(Debug, Clone, Copy)]
pub struct Around<'a> {
    pub connection: Connection,
    /// When the stream was last known to be live.
    pub as_of: Option<Timestamp>,
    /// How the stream of the sessions stands, and when it was last known to be live.
    pub sessions: Connection,
    pub sessions_as_of: Option<Timestamp>,
    /// Where the daemon listens whose review the window follows, or none over fixtures.
    pub socket: Option<&'a Path>,
    pub focus: Focus,
    /// The part of the window that the keys are in.
    pub keys: Area,
    pub now: Timestamp,
    /// The zone in which the window writes a moment.
    pub zone: FixedOffset,
}

/// What the view of the inbox holds between two frames: its search field, and how far its list is scrolled.
pub struct InboxPane {
    search: Entity<InputState>,
    rows: ScrollHandle,
    /// What the question whether a workspace ends says above its answers.
    question: ScrollHandle,
}

impl InboxPane {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            search: cx.new(|cx| InputState::new(window, cx).placeholder("Search")),
            rows: ScrollHandle::new(),
            question: ScrollHandle::new(),
        }
    }

    /// The question `view`, which fits `within`.
    pub fn question(
        &self,
        view: &QuestionView,
        within: Size<Pixels>,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        question::question(view, &self.question, within, theme, run)
    }

    pub fn scroll_the_question(&self, toward: Toward) {
        question::scroll(&self.question, toward);
    }

    /// The search field. What happens to it is told to whoever subscribes, and [`InboxPane::command_of`] says what that
    /// means.
    pub fn field(&self) -> &Entity<InputState> {
        &self.search
    }

    /// The command that something that happened to the search field runs, while the inbox shows `view` and the keys are
    /// at `focus`.
    pub fn command_of(
        &self,
        event: &InputEvent,
        view: &InboxView,
        focus: Focus,
        cx: &App,
    ) -> Option<InboxCommand> {
        match (event, focus) {
            (InputEvent::Change, _) => {
                let query = self.search.read(cx).value().to_string();
                let held = view.search.as_ref().map(|search| search.query.as_str());
                (held.unwrap_or_default() != query).then_some(InboxCommand::Search { query })
            }
            (InputEvent::Focus, Focus::Commands) => Some(InboxCommand::OpenSearch),
            (InputEvent::Blur, Focus::Text) => Some(InboxCommand::KeepSearch),
            (InputEvent::Focus | InputEvent::Blur | InputEvent::PressEnter { .. }, _) => None,
        }
    }

    /// Whether the search field has the keys.
    pub fn has_the_keys(&self, window: &Window, cx: &App) -> bool {
        self.search.focus_handle(cx).is_focused(window)
    }

    /// Puts the keys in the search field.
    pub fn take_the_keys(&self, window: &mut Window, cx: &mut App) {
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
    }

    /// What decides how the list is scrolled after a command, while it shows `view`.
    pub fn before_a_command(&self, view: &InboxView) -> BeforeACommand {
        BeforeACommand::of(&self.rows, view)
    }

    /// Scrolls the list to the line that the keys are at when a command moved them there or made the list another one.
    /// It stays where it is otherwise, so what I fold does not move.
    pub fn scroll_after(&self, before: &BeforeACommand, view: &InboxView) {
        tiles::scroll_after(&self.rows, before, view);
    }

    /// Puts the words of the search of `view` in its field.
    pub fn show(&self, view: &InboxView, window: &mut Window, cx: &mut App) {
        let query = view.search.as_ref().map(|search| search.query.as_str());
        let query = query.unwrap_or_default();
        if self.search.read(cx).value().as_ref() != query {
            let query = query.to_owned();
            self.search
                .update(cx, |search, cx| search.set_value(query, window, cx));
        }
    }

    /// What is in sight of the list, which shows `view`.
    pub fn in_sight(&self, view: &InboxView) -> InSight {
        tiles::what_is_in_sight(&self.rows, view)
    }

    /// Keeps what was in sight where it was, now that the list shows `view`: a tile does not move under my mouse
    /// because the ones above it changed. At the top of the list, it stays at the top.
    pub fn keep_in_sight(&self, before: &InSight, view: &InboxView) {
        tiles::keep_in_sight(&self.rows, before, view);
    }

    /// Scrolls the list to the line that the keys are at.
    pub fn show_the_selected(&self, view: &InboxView) {
        tiles::show_the_selected(&self.rows, view);
    }

    /// The list, `width` wide, with `top` as its head, which is the window's.
    pub fn list(
        &self,
        top: AnyElement,
        view: &InboxView,
        around: Around<'_>,
        width: f32,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        list::list(self, top, view, around, width, theme, run)
    }
}
