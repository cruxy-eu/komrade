//! The diff of a change as plain functions over text.
//!
//! `docs/specs/domains/reviewing.md` describes the diff. A [`Patch`] is text in the unified format, as git writes it,
//! read once into its [files](FilePatch), their [hunks](Hunk) and their [lines](Line).
//! A hunk is [laid out](Hunk::laid_out) as one column or as two: the [rows](Row) a screen draws.
//! An [`Anchor`] is the code that a thread was written on, and says [where that is](Anchor::placed_in) in the file as it
//! is now.
//! [`NewSince`] is what is new in a diff since the one I looked at last, and a [`PatchHash`] says whether the patch of a
//! file is still the one that I viewed.
//!
//! The crate holds no state, and does not know whether git or a forge wrote a patch.
//!
//! ```
//! use komrade_review_diff::{Layout, LineKind, Patch};
//!
//! let patch: Patch = "\
//! diff --git a/src/greeting.rs b/src/greeting.rs
//! --- a/src/greeting.rs
//! +++ b/src/greeting.rs
//! @@ -1,3 +1,3 @@
//!  fn greeting() -> &'static str {
//! -    \"hello\"
//! +    \"good morning\"
//!  }
//! "
//! .parse()
//! .expect("a patch");
//!
//! let file = &patch.files()[0];
//! assert_eq!(file.path(), "src/greeting.rs");
//! assert_eq!((file.added(), file.removed()), (1, 1));
//!
//! let side_by_side = file.hunks()[0].laid_out(Layout::Split);
//! let replaced = &side_by_side[1];
//! assert_eq!(replaced.old.map(|cell| cell.kind), Some(LineKind::Removed));
//! assert_eq!(replaced.new.map(|cell| cell.text), Some("    \"good morning\""));
//! ```

mod anchor;
mod layout;
mod matched;
mod patch;
mod patch_hash;
mod path;
mod place;
mod since;

pub use anchor::{
    Anchor, AnchorError, AnchorParts, AnchoredLines, AtBase, Clue, Columns, FileSides, Placed,
    Sided, Span, Stood,
};
pub use layout::{Cell, Layout, Row};
pub use patch::{
    FilePatch, FileStatus, Hunk, Line, LineKind, LineRange, NotTheFile, OnlySide, Patch, PatchError,
};
pub use patch_hash::{PatchHash, PatchHashError};
pub use since::{FileSince, NewLines, NewSince};
