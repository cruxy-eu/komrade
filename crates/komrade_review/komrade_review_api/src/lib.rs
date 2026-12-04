//! What review says over the control plane, as types of its own.
//!
//! `docs/specs/architecture/control-plane.md` describes [review on the control plane](Review):
//! its operations, each with its answer and its error, the [inbox](Inbox) as its live state,
//! and each [change](Change) as a subject with a live state of its own.
//! These types share nothing with the logic behind them, in `komrade_review`:
//! `komrade_review_server` maps between the two, so a change inside review never changes what travels by accident.
//!
//! | Type | Is |
//! |---|---|
//! | [`Review`] | The feature, as the types that travel for it. |
//! | [`ReviewOperation`] | Every operation of review, as one value. |
//! | [`Refresh`], [`RefreshError`] | The operation `refresh`, and why it failed. |
//! | [`Inbox`], [`InboxChange`] | The live state, and what its sources or one group of it are now. |
//! | [`Row`], [`Attachment`] | A row of the inbox, and what can be attached to one. A row needs nothing attached. |
//! | [`Change`], [`ChangeName`] | One change, as a subject that a client follows while it looks at it, and what names it. |
//! | [`ChangeContent`], [`ContentChange`] | The live state of a change, and what one part of it is now. |
//!
//! ```
//! use komrade_control_api::OperationRequest;
//! use komrade_review_api::Refresh;
//!
//! let refresh = Refresh { repository: Some("github.com/acme/widgets".parse()?) };
//! assert_eq!(
//!     serde_json::to_value(OperationRequest::new(&refresh))?,
//!     serde_json::json!({ "operation": "refresh", "repository": "github.com/acme/widgets" }),
//! );
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod change;
mod inbox;
mod operation;

pub use change::{Change, ChangeContent, ChangeName, ChangeSummary, ContentChange, StackPlace};

pub use inbox::{
    Attachment, Checks, Concern, ForgeError, Group, Inbox, InboxChange, PullRequest, Row, Source,
    SourceStatus, Timestamp,
};
pub use operation::{Refresh, RefreshError, Review, ReviewOperation};
