//! The view of the inbox, drawn with gpui: the list with its search and its sources, and the strip of the
//! selected row.
//!
//! It draws what [`InboxView`] shows and decides nothing: a click and a key run a command of the inbox, through
//! the [`Run`] that the app hands in.

mod list;
mod not_adopted;
mod strip;
mod tiles;

use std::path::Path;
use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{
    AnyElement, App, AppContext, Entity, Focusable, IntoElement, Pixels, ScrollHandle, Size, Window,
};
use gpui_component::input::{InputEvent, InputState};
use komrade_hq_shell::{Connection, Focus, Timestamp};
use komrade_hq_theme::Theme;
use komrade_hq_theme::search_menu::SearchMenu;

use crate::state::InboxCommand;
use crate::view::InboxView;

pub use list::WIDTH;
pub use strip::strip;
pub use tiles::{BeforeACommand, InSight};

/// What a click or a key of the view does: it runs a command of the inbox.
pub type Run = Rc<dyn Fn(InboxCommand, &mut Window, &mut App)>;

/// What the list is told that the inbox does not hold: how its stream stands, where the keys are, and what time
/// it is.
#[derive(Debug, Clone, Copy)]
pub struct Around<'a> {
    pub connection: Connection,
    /// When the stream last said something.
    pub as_of: Option<Timestamp>,
    /// How the stream of the sessions stands, and when it last said something.
    pub sessions: Connection,
    pub sessions_as_of: Option<Timestamp>,
    /// Where the daemon listens whose review the window follows, or none over fixtures.
    pub socket: Option<&'a Path>,
    pub focus: Focus,
    pub now: Timestamp,
    /// The zone in which the window writes a moment.
    pub zone: FixedOffset,
    /// How large the window is.
    pub window: Size<Pixels>,
}

/// What the view of the inbox holds between two frames: its search field, how far its list is scrolled, and the
/// menu of the worktrees that are not adopted.
pub struct InboxPane {
    search: Entity<InputState>,
    rows: ScrollHandle,
    menu: SearchMenu,
}

impl InboxPane {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            search: cx.new(|cx| InputState::new(window, cx).placeholder("Search")),
            rows: ScrollHandle::new(),
            menu: SearchMenu::new("Search the worktrees", window, cx),
        }
    }

    /// The search field, and the field of the menu. What happens to one is told to whoever subscribes, and
    /// [`InboxPane::command_of`] says what that means.
    pub fn fields(&self) -> [&Entity<InputState>; 2] {
        [&self.search, self.menu.field()]
    }

    /// The command that something that happened to `field` runs, while the inbox shows `view` and the
    /// keys are at `focus`.
    pub fn command_of(
        &self,
        field: &Entity<InputState>,
        event: &InputEvent,
        view: &InboxView,
        focus: Focus,
        cx: &App,
    ) -> Option<InboxCommand> {
        if field == self.menu.field() {
            let open = view.not_adopted.as_ref()?;
            let query = field.read(cx).value().to_string();
            let is_typed = matches!(event, InputEvent::Change) && open.query != query;
            return is_typed.then_some(InboxCommand::SearchNotAdopted { query });
        }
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

    /// Which field of the inbox has the keys, as the focus that means it. None has them when they are elsewhere.
    pub fn has_the_keys(&self, window: &Window, cx: &App) -> Option<Focus> {
        if self.search.focus_handle(cx).is_focused(window) {
            Some(Focus::Text)
        } else {
            self.menu.has_the_keys(window, cx).then_some(Focus::Menu)
        }
    }

    /// Puts the keys in the field that `focus` means.
    pub fn take_the_keys(&self, focus: Focus, window: &mut Window, cx: &mut App) {
        match focus {
            Focus::Text => self
                .search
                .update(cx, |search, cx| search.focus(window, cx)),
            Focus::Menu => self.menu.take_the_keys(window, cx),
            Focus::Commands => {}
        }
    }

    /// What decides how the list is scrolled after a command, while it shows `view`.
    pub fn before_a_command(&self, view: &InboxView) -> BeforeACommand {
        BeforeACommand::of(&self.rows, view)
    }

    /// Scrolls the list to the line that the keys are at when a command moved them there or made the list another one.
    /// It stays where it is otherwise, so what I fold does not move.
    pub fn scroll_after(&self, before: &BeforeACommand, view: &InboxView) {
        if view.not_adopted.is_none() {
            tiles::scroll_after(&self.rows, before, view);
        }
    }

    /// Puts the words of the search of `view` in its field, and the line of the menu that is open in sight.
    pub fn show(&self, view: &InboxView, window: &mut Window, cx: &mut App) {
        let query = view.search.as_ref().map(|search| search.query.as_str());
        let query = query.unwrap_or_default();
        if self.search.read(cx).value().as_ref() != query {
            let query = query.to_owned();
            self.search
                .update(cx, |search, cx| search.set_value(query, window, cx));
        }
        match &view.not_adopted {
            Some(menu) => {
                self.menu.show(&menu.query, menu.at, window, cx);
                tiles::show_the_line(&self.rows, view, &menu.group);
            }
            None => self.menu.show("", None, window, cx),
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

    /// Scrolls the list to the selected tile. The one under a menu that is open stays where it is.
    pub fn show_the_selected(&self, view: &InboxView) {
        if view.not_adopted.is_none() {
            tiles::show_the_selected(&self.rows, view);
        }
    }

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
