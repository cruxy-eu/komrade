//! What a row of komrade HQ changes: the files of the change it names as a tree, and the diff of the file I am at.
//!
//! `docs/specs/domains/hq.md` describes the app, and this crate is one feature of it, whole: its state, and the
//! view that draws that state.
//! [`ChangeState`] is told which row to show and what the stream of each change says, takes what I did among its
//! files, and answers with what happened that the rest of the app may care about: its [`ChangeEvent`]s.
//! It names no other feature: the app tells it the row that the inbox has selected, and the change that row names.
//! What the window shows of it now is its [`ChangeView`].
//!
//! | Type | Is |
//! |---|---|
//! | [`ChangeState`] | What one window holds of the changes of its rows, each by its `ChangeRef`. |
//! | [`ChangeInput`], [`ChangeCommand`] | What reaches it: the row to show, a message of the stream of a change, the width of the code, and what I did. |
//! | [`ChangeMessage`] | A message of the stream of one change, in the wire types of `komrade_review_api`. |
//! | [`Subject`] | The row whose change is shown, as the rest of the app names it: none, one that names no branch, or one that names a change. |
//! | [`ChangeEvent`] | What happened in it: I came to another file, I read a change, I chose other options. |
//! | [`ChangeView`] | What the window shows: the files as a tree, and what the code shows ([`Code`]): the diff of the file I am at, laid out, or every file one after the other ([`AllFiles`]); or why there are no files to show. |
//! | [`SideView`], [`Listing`], [`SideNote`] | The files at the side: every file of the worktrees of the row, or only the ones that changed. A [`FilesMessage`] says which there are. |
//! | [`TreeView`], [`TreeRow`], [`FolderView`], [`FolderPath`] | The file tree: its folders nested by the parts of their paths, a folder that holds one folder alone as one row with it, and the rows that no collapsed folder holds. |
//! | [`ChangeOptions`], [`FileTree`], [`DiffScope`] | How I want the files shown: with the file tree or without, one file or every file. The app keeps them. |
//! | [`AllFiles`], [`AllFilesRow`], [`Part`], [`Jump`] | Every file one after the other as rows of one height: which file and which part of it each row is, and where the code scrolls to. A file is laid out when it comes in sight. |
//! | [`GENERATED`], [`is_generated`] | Which files a tool wrote, by their path: their diff starts collapsed. |
//! | [`HIGHLIGHTED_UP_TO_LINES`] | How long a diff may be and still get the colours of its syntax. |
//! | [`Selection`], [`CodePoint`], [`Side`], [`Press`], [`Gesture`] | What I selected of the code: from one row and column to another, on one side, and the text it holds, which [`ChangeEvent::Copied`] carries. [`bytes`] and [`column`] go between the columns of a line and its bytes. |
//! | [`UnseenLines`], [`DiffStyle`] | The lines of a file that are new since my last look, and how I want a diff laid out. |
//! | [`COMMANDS`] | The commands of the change by their names, with their keys and when each can be done. |
//! | [`words`] | What the view says in words. |
//! | [`overview`] | What a forge says of a pull request in full, and where I am in it: its state, its commands and its words. |
//! | [`prose`] | What somebody wrote in Markdown, as blocks to draw. |
//! | [`fixtures`] | What changes hold, to show without a daemon. |
//! | `ui` | The view, drawn with gpui, behind the feature `ui`. |
//!
//! ```
//! use komrade_hq_change::{ChangeInput, ChangeState, ChangeView, Subject, fixtures};
//! use komrade_hq_shell::{RowId, SelectedBy};
//!
//! // What review says on the stream of one change: its files at its head, each with its patch.
//! let said = fixtures::changes().remove(0);
//! let row = RowId::new("worktree:/work/acme/gadgets/operations");
//! let mut change = ChangeState::new();
//! change.handle(ChangeInput::Show {
//!     subject: Subject::one(row, said.change.clone()),
//!     by: SelectedBy::Me,
//! });
//! assert_eq!(*change.view(), ChangeView::Waiting);
//!
//! change.handle(ChangeInput::Content {
//!     change: said.change,
//!     message: Box::new(said.message),
//! });
//!
//! let ChangeView::Files(files) = change.view() else {
//!     panic!("the change has files");
//! };
//! assert!(files.count > 0);
//! ```
//!
//! # IO
//!
//! Without the feature `ui` this crate is sans-IO. The feature adds the module `ui`, which draws with gpui.

mod all_files;
mod commands;
mod every;
mod files;
pub mod fixtures;
mod generated;
mod options;
pub mod overview;
pub mod prose;
mod selection;
mod side;
mod state;
mod tree;
mod view;
pub mod words;

#[cfg(all(feature = "ui", target_os = "macos"))]
pub mod ui;

pub use all_files::{AllFiles, AllFilesRow, HEAD_ROWS, Jump, Part, Place, StuckHead};
pub use commands::COMMANDS;
pub use files::{DiffStyle, SPLIT_FROM_COLUMNS, UnseenLines};
pub use generated::{GENERATED, GeneratedPath, is_generated};
pub use options::{ChangeOptions, DiffScope, FileTree};
pub use selection::{CodePoint, Gesture, Press, Selection, Side, bytes, column};
pub use side::{ChangedView, FilesMessage, Listing, SideNote, SideView};
pub use state::{
    ChangeCommand, ChangeEvent, ChangeInput, ChangeMessage, ChangeState, NotRead, Subject,
};
pub use tree::{FolderPath, FolderView, Holds, TreeRow, TreeView, UnchangedFile};
pub use view::{
    About, ChangeHead, ChangePart, ChangeView, ChecksMark, ClickedLine, Code, CodeCell, CodeRow,
    DEFAULT_BRANCHES, DiffKey, DiffView, Extent, FileHead, FileView, FilesView, Fold, Gutter,
    HIGHLIGHTED_UP_TO_LINES, HunkView, InSight, Missing, Syntax,
};

/// The words of a diff that the view is made of: they are `komrade_review_diff`'s.
pub use komrade_review_diff::{FileStatus, Layout, LineKind, LineRange};

/// Why the commits of a change cannot be fetched, as the view says it: it is `komrade_review_api`'s.
pub use komrade_review_api::FetchFailure;
