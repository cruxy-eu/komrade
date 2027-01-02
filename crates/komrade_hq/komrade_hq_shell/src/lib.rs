//! What every feature of komrade HQ shares, and the state that belongs to none of them.
//!
//! `docs/specs/domains/hq.md` describes the app. A feature of it, such as the inbox, is a crate that holds its own
//! state and its own view. This crate is what stands between them: it knows no feature.
//! A feature names the words of this crate to state its commands with their keys and what the palette offers of it, and the app,
//! `komrade_hq`, hands the [`Shell`] what happens to the window and to its streams.
//!
//! | Type | Is |
//! |---|---|
//! | [`Shell`] | The state of one window that no feature owns: which screen is in front, where the keys are, and how each stream stands. |
//! | [`ShellInput`], [`ShellEffect`] | What reaches that state, and what the app does for it. |
//! | [`ShellCommand`], [`COMMANDS`] | What I do that no feature runs, such as a refresh, with its names and its keys. |
//! | [`Over`], [`Panel`] | What is open over the window, the palette, the menu of a session, the list of every key or the one of the factories, and whether a part of the window is drawn. |
//! | [`Refreshing`], [`REFRESH_SHOWN_FOR`], [`REFRESH_WITHOUT_FORGE_SHOWN_FOR`] | Whether a refresh that I asked for waits for the sources, and how long it shows so at most, also when it asks no forge. |
//! | [`Tab`], [`TabCommand`], [`TabsEvent`], [`TabsView`] | A tab of the main area, what I do with the tabs, what that tells the features, and the panes with their tabs as they are drawn. |
//! | [`PaneId`], [`Way`], [`Room`], [`PaneView`], [`PanePlace`] | What names a pane, where I go from one, how large the main area is, and a pane with its place in it. |
//! | [`LayoutMessage`], [`LayoutRequest`], [`LayoutAnswer`], [`Loading`] | What the daemon says of how the tabs of each workspace are laid out, what I change in it, what comes of that, and whether the main area waits for the first word of it. |
//! | [`InFront`] | The tabs that I left in front in a workspace, which this window alone remembers. |
//! | [`OpenWorkspace`] | What the main area is about, with the sessions that have a tab there. |
//! | [`SessionMenu`], [`MenuCommand`], [`SessionMenuView`] | The menu of the session in front, which asks before it ends it, what I do in it, and how it is drawn. |
//! | [`NewSession`], [`SessionStart`], [`StartAnswer`] | What a session that I start from its workspace runs, such a session until it is answered, and what came of it. |
//! | [`Area`] | The part of the window that the keys are in. |
//! | [`Screen`] | A screen of the app: a workspace, or a place that is about none. |
//! | [`UnreadCounts`] | Which head of a change counts as unread, which the streams of review are followed with. |
//! | [`SelectedBy`] | Whether I selected a row or the selection came to it by itself. |
//! | [`Within`] | Which projects a list is about, by the switch of factories. |
//! | [`Attention`] | Whether I look at the window: what is behind another one is not read. |
//! | [`Stream`], [`Connection`], [`Refusal`] | A live stream that the app follows, the inbox, the sessions, the fleet, the layouts, my mailbox or a change that the window looks at, how it stands, and why it did not open. |
//! | [`RowId`], [`ChangeRef`], [`PullRequestRef`], [`FilePath`], [`ShownWorktree`], [`WorkspaceLayout`] | What names a row, a change, a pull request, a file of a change and a worktree, and how the worktrees of a workspace are in its directory, for whatever one feature tells another. |
//! | [`Focus`] | Where the keys go. |
//! | [`Named`], [`Group`] | A command of a feature with its name, its keys and when it can be done: the table that its keys, the palette and the list of every key are made of. |
//! | [`command_for`], [`offered`], [`key_lines`] | What a key runs in such a table, what the palette offers of it, and its lines in the list of every key. |
//! | [`Binding`], [`bound_to`] | One key that works in a field alone, and the command a key runs there. |
//! | [`History`], [`Step`], [`AnswerStep`], [`Undo`] | What I set in the window and can take back, one step of it, an answer that did not leave yet, and what an undo does. |
//! | [`Palette`], [`Page`], [`Offer`], [`PaletteView`] | The command palette, what it is open on, one line that a feature offers, and what the window shows of it. |
//! | [`Toast`], [`ShownToast`] | What the window says for a while in a card over it, and one that is shown. |
//! | [`by_path`], [`by_number`] | The order of paths and of names, in which `0.9` comes before `0.19`. |
//! | [`Zoom`] | How large the text of a tab is drawn. |
//! | [`Clock`], [`Zone`] | What time it is, and the zone in which the window writes a moment: every view that says one is handed it. |
//! | [`words`] | What the window says of a stream, and how it writes a moment. |
//!
//! ```
//! use komrade_hq_shell::{Connection, Shell, ShellEffect, ShellInput, Stream};
//!
//! let now = "2026-01-01T09:00:00Z".parse().expect("a moment");
//! let mut shell = Shell::new();
//! let effects = shell.handle(ShellInput::WindowOpened, now);
//!
//! let streams = [
//!     Stream::Inbox,
//!     Stream::Sessions,
//!     Stream::Fleet,
//!     Stream::Layouts,
//!     Stream::Mail,
//!     Stream::Questions,
//! ];
//! assert_eq!(effects, streams.map(ShellEffect::Follow));
//! assert_eq!(shell.connection(&Stream::Inbox), Connection::Connecting);
//! ```

mod called;
mod clock;
mod commands;
mod history;
mod keymap;
mod layout;
mod menu;
mod names;
mod new_tab;
mod order;
mod palette;
mod panes;
mod shell;
mod tabs;
mod toasts;
pub mod words;
mod zoom;

pub use called::Names;
pub use clock::{Clock, Zone};
pub use commands::{
    Group, KeyLine, Kind, Named, command_for, is_a_first_key, key_lines, offered, repeats,
};
pub use history::{
    AnswerStands, AnswerStep, Goes, History, HistoryConfig, Sends, Sight, Step, StepId,
    StepOutcome, Undo,
};
pub use keymap::{Binding, Focus, bound_to};
pub use layout::{InFront, LayoutAnswer, LayoutMessage, LayoutRequest};
pub use menu::{MenuAt, MenuCommand, MenuLine, MenuLineView, SessionMenu, SessionMenuView};
pub use names::{ChangeRef, FilePath, PullRequestRef, RowId, ShownWorktree, WorkspaceLayout};
pub use new_tab::THIS_WORKSPACE;
pub use order::{by_number, by_path};
pub use palette::{
    Mark, Offer, PALETTE_KEYS, Page, Palette, PaletteCommand, PaletteView, Symbol, Then,
};
pub use panes::{
    Direction, LandsAt, LineId, LineView, PaneId, PanePlace, Pointer, Room, TABS_HEIGHT, TabPlace,
    Way,
};
pub use shell::{
    Area, Attention, COMMANDS, Connection, LOADS_QUIETLY_FOR, NEXT_KEY_WITHIN, Over,
    PANES_BY_ARROW, Panel, REFRESH_SHOWN_FOR, REFRESH_WITHOUT_FORGE_SHOWN_FOR, RESTS_AFTER,
    Refreshing, Refusal, SESSIONS_HOLD_FOR, Screen, SelectedBy, SentBy, Shell, ShellCommand,
    ShellConfig, ShellEffect, ShellInput, Stream, TABS_BY_PLACE, TOLD_FOR, TYPES_ON_WITHIN,
    Timestamp, TypedIn, UnreadCounts, Within,
};
pub use tabs::{
    DragCommand, DraggedTab, EndsWithIt, Failure, Loading, NewSession, OpenWorkspace, PaneView,
    SessionName, SessionStart, StartAnswer, StartId, StartedBy, Tab, TabCommand, TabView,
    TabsEvent, TabsView, WorkspaceKind,
};
pub use toasts::{
    Copied, CopyButton, ShownToast, TOASTS_IN_SIGHT, Toast, ToastButton, ToastCommand, ToastId,
    ToastSubject, ToastTone, WARNING_SHOWN_FOR,
};
pub use zoom::{Zoom, ZoomError};
