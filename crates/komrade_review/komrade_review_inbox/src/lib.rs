//! The inbox: one way to show the changes of review, next to my checkouts.
//!
//! It is sans-IO, and it depends on review: review cannot depend on it, so the compiler keeps a row out of review.
//! The [inbox](Inbox) is what a screen is built from, and it is generic: groups of [rows](Row),
//! each with a name, a title and whatever is [attached](Attachment) to it, and the sources with their status.
//! A row of a group, with everything under it, is an item.
//!
//! A [`RowSource`] states rows, in whatever shape it has them: a checkout is mapped to an item by its source.
//! The edge hands review the [branches](RowsStated::branches) of what a source states, and then the
//! [inbox](InboxProjection) the rows. It hands the inbox each [`ReviewEvent`](komrade_review::ReviewEvent) too,
//! in the order review said them, before anyone else gets one.
//! Where a row names a branch, the inbox hangs on it what review knows of that change: its pull request and its
//! stack. A change with a pull request that no checkout has gets an item of its own.
//!
//! | Type | Is |
//! |---|---|
//! | [`InboxProjection`], [`Settled`] | The inbox, kept current over what its sources stated and what review said, and what of it is another one now. |
//! | [`Inbox`], [`Group`], [`Row`], [`Attachment`], [`CheckoutAt`], [`Adoption`] | What the inbox shows. |
//! | [`RowsStated`], [`StatedRow`], [`StatedGroup`] | What a source of rows states. |
//! | [`RowSource`] | The contract of a source of rows. |
//! | [`RowId`], [`GroupId`] | What names a row and a group. |

mod inbox;
mod names;
mod projection;
mod row;
mod source;

pub use inbox::{Group, Inbox, Row};
pub use names::{GroupId, RowId};
pub use projection::{InboxProjection, Settled};
pub use row::{Adoption, Attachment, CheckoutAt, RowsStated, StatedGroup, StatedRow};
pub use source::RowSource;
