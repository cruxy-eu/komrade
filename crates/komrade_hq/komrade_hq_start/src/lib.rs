//! Starting work, as a feature of komrade HQ: the dialog that makes a workspace.
//!
//! `docs/specs/domains/hq.md` describes it. [`StartState`] holds what I filled in, what the daemon proposes for it, and
//! what came of making it. It decides nothing of workspaces: what my words are, what a workspace will be called and
//! whether it is there already is what the daemon says.
//!
//! | Type | Is |
//! |---|---|
//! | [`StartState`] | The state of the dialog: [`StartState::handle`] takes a [`StartInput`] and returns [`StartEvent`]s. |
//! | [`StartCommand`], [`KEYS`], [`repeats`] | What I do in the dialog, its keys, and which of them go on while I hold them. |
//! | [`StartView`] | What the window shows of it, as plain values. |
//! | [`Places`] | The factories that a workspace can be made in, with their repositories and folders. |
//! | [`Question`] | What names a question to the daemon, so that a late answer is not taken for a new one. |
//! | [`NoAnswer`] | Why a question has none, and whether asking again may do. |
//! | [`Outcome`] | What came of making a workspace and its first session. |
//! | [`FirstSession`], [`SessionRuns`] | Who starts in a new workspace, and what that session runs. |
//! | [`StartPreferences`] | What the next dialog starts with. The app keeps it. |
//!
//! # IO
//!
//! Without the feature `ui` this crate is sans-IO. The feature adds the module `ui`, which draws with gpui.

pub mod fixtures;
mod keys;
mod menu;
mod places;
mod preferences;
mod state;
mod view;
mod words;

#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;

pub use keys::{KEYS, repeats};
pub use menu::MenuOf;
pub use places::{FactoryPlace, Places};
pub use preferences::{FirstSession, SessionRuns, StartPreferences, WorkPlace};
pub use state::{
    Field, NoAnswer, Outcome, Question, StartCommand, StartEvent, StartInput, StartState,
};
pub use view::{
    AdvancedView, BaseView, ButtonView, CommandView, FormView, HalfWayView, MadeView, MenuLine,
    MenuView, NoFactoryView, RepositoryView, ResultLine, ResultsView, StartView, Symbol,
};
