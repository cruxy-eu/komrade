//! The view of the inbox, drawn with gpui: the list with its search and its sources, and the strip of the
//! selected row.
//!
//! It draws what [`InboxView`] shows and decides nothing: a click and a key run a command of the inbox, through
//! the [`Run`] that the app hands in.

mod list;
mod strip;

use std::path::Path;
use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{AnyElement, App, AppContext, Entity, Focusable, IntoElement, ScrollHandle, Window};
use gpui_component::input::{InputEvent, InputState};
use komrade_hq_shell::{Connection, Focus, Timestamp};
use komrade_hq_theme::Theme;

use crate::state::InboxCommand;
use crate::view::{InboxView, LineView};

pub use list::WIDTH;
pub use strip::strip;

/// What a click or a key of the view does: it runs a command of the inbox.
pub type Run = Rc<dyn Fn(InboxCommand, &mut Window, &mut App)>;

/// What the list is told that the inbox does not hold: how its stream stands, where the keys are, and what time
/// it is.
#[derive(Debug, Clone, Copy)]
pub struct Around<'a> {
    pub connection: Connection,
    /// When the stream last said something.
    pub as_of: Option<Timestamp>,
    /// Where the daemon listens whose review the window follows, or none over fixtures.
    pub socket: Option<&'a Path>,
    pub focus: Focus,
    pub now: Timestamp,
    /// The zone in which the window writes a moment.
    pub zone: FixedOffset,
}

/// What the view of the inbox holds between two frames: its search field, and how far its list is scrolled.
pub struct InboxPane {
    search: Entity<InputState>,
    rows: ScrollHandle,
}

impl InboxPane {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            search: cx.new(|cx| InputState::new(window, cx).placeholder("Search the inbox")),
            rows: ScrollHandle::new(),
        }
    }

    /// The search field. What happens to it is told to whoever subscribes, and [`InboxPane::command_of`] says
    /// what that means.
    pub fn search_field(&self) -> &Entity<InputState> {
        &self.search
    }

    /// The command that something that happened to the search field runs, while the inbox shows `view` and the
    /// keys are at `focus`.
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

    /// Whether the keys are in the search field.
    pub fn has_the_keys(&self, window: &Window, cx: &App) -> bool {
        self.search.focus_handle(cx).is_focused(window)
    }

    /// Puts the keys in the search field.
    pub fn take_the_keys(&self, window: &mut Window, cx: &mut App) {
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
    }

    /// Puts the text of the search field and the list where `view` has them: the words of the search in the
    /// field, and the selected row in sight.
    pub fn show(&self, view: &InboxView, window: &mut Window, cx: &mut App) {
        let query = view.search.as_ref().map(|search| search.query.as_str());
        let query = query.unwrap_or_default();
        if self.search.read(cx).value().as_ref() != query {
            let query = query.to_owned();
            self.search
                .update(cx, |search, cx| search.set_value(query, window, cx));
        }
        let mut at = 0;
        for group in &view.groups {
            at += usize::from(group.title.is_some());
            for line in &group.lines {
                if matches!(line, LineView::Row(row) if row.selected) {
                    self.rows.scroll_to_item(at);
                    return;
                }
                at += 1;
            }
        }
    }

    /// The inbox as a narrow list, with its search and where it was learned from.
    /// The list. `more_options` are the lines of Display options that the other features add, which the app
    /// hands in: they are drawn after the inbox's own while the menu is open.
    pub fn list(
        &self,
        view: &InboxView,
        around: Around<'_>,
        more_options: Vec<AnyElement>,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        list::list(self, view, around, more_options, theme, run)
    }
}
