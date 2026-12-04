//! What a row of komrade HQ changes: its files as a tree, and the diff of the file I am at.
//!
//! `docs/specs/domains/hq.md` describes the app, and this crate is one feature of it, whole: its state, and the
//! view that draws that state.
//! [`ChangeState`] is told which row to show and what each row changes, takes what I did among its files, and
//! answers with what happened that the rest of the app may care about: its [`ChangeEvent`]s.
//! It names no other feature: the app tells it the row that the inbox has selected.
//! What the window shows of it now is its [`ChangeView`].
//!
//! | Type | Is |
//! |---|---|
//! | [`ChangeState`] | What one window holds of the changes of its rows. |
//! | [`ChangeInput`], [`ChangeCommand`] | What reaches it: the row to show, what a row changes, the width of the code, and what I did. |
//! | [`Subject`] | The row whose change is shown, as the rest of the app names it. |
//! | [`ChangeEvent`] | What happened in it: I came to another file. |
//! | [`ChangeView`] | What the window shows: the files as a tree, and the diff of the file I am at, laid out. |
//! | [`GENERATED`], [`is_generated`] | Which files a tool wrote, by their path: their diff starts collapsed. |
//! | [`HIGHLIGHTED_UP_TO_LINES`] | How long a diff may be and still get the colours of its syntax. |
//! | [`ChangedFiles`], [`DiffStyle`] | What a row changes, as the state is told, and how I want a diff laid out. |
//! | [`KEYMAP`] | Which key runs which command of the change, and where. |
//! | [`words`] | What the view says in words. |
//! | [`fixtures`] | What pull requests change, to show without a daemon. |
//! | `ui` | The view, drawn with gpui, behind the feature `ui`. |
//!
//! ```
//! use komrade_hq_change::{ChangeInput, ChangeState, ChangeView, ChangedFiles, Subject};
//! use komrade_hq_shell::{PullRequestRef, RowId};
//!
//! let patch = "\
//! diff --git a/src/greeting.rs b/src/greeting.rs
//! --- a/src/greeting.rs
//! +++ b/src/greeting.rs
//! @@ -1 +1 @@
//! -fn hello() {}
//! +fn good_morning() {}
//! ";
//! let row = || RowId::new("worktree:/work/acme/widgets/greeting");
//! let pull_request = PullRequestRef {
//!     repository: "example.com/acme/widgets".parse().expect("a repository"),
//!     number: 7,
//! };
//! let mut change = ChangeState::new();
//! change.handle(ChangeInput::Show(Subject::PullRequest {
//!     row: row(),
//!     pull_request,
//! }));
//! change.handle(ChangeInput::Files {
//!     row: row(),
//!     files: ChangedFiles {
//!         patch: patch.to_owned(),
//!         unseen: Vec::new(),
//!     },
//! });
//!
//! let ChangeView::Files(files) = change.view() else {
//!     panic!("the row has files");
//! };
//! assert_eq!((files.count, files.added, files.removed), (1, 1, 1));
//! ```
//!
//! # IO
//!
//! Without the feature `ui` this crate is sans-IO. The feature adds the module `ui`, which draws with gpui.

mod files;
pub mod fixtures;
mod generated;
mod keymap;
mod state;
mod view;
pub mod words;

#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;

pub use files::{ChangedFiles, DiffStyle, SPLIT_FROM_COLUMNS, UnseenLines};
pub use generated::{GENERATED, GeneratedPath, is_generated};
pub use keymap::KEYMAP;
pub use state::{ChangeCommand, ChangeEvent, ChangeInput, ChangeState, Subject};
pub use view::{
    ChangeView, CodeCell, CodeRow, DiffKey, DiffView, FileView, FilesView, Fold,
    HIGHLIGHTED_UP_TO_LINES, HunkView, Syntax, TreeRow,
};

/// The words of a diff that the view is made of: they are `komrade_review_diff`'s.
pub use komrade_review_diff::{FileStatus, Layout, LineKind, LineRange};
