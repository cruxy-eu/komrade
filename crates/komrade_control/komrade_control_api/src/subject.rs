//! Subjects: the things of a feature that a client looks at closely, each with a live state of its own.

use std::fmt::Debug;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::Feature;

/// One kind of thing of a feature that a client looks at closely, as the types that travel for it.
///
/// A feature has one live state, which every client follows for as long as it runs: the inbox of review.
/// Next to it, a feature may serve a live state for each subject it names: the content of one change.
/// A client follows the stream of a subject for as long as it looks at that subject, and following is how it says
/// that it looks: no operation says "I opened this", and none says "I closed it".
///
/// A feature's `api` crate declares a kind of subject with a type of its own, which holds nothing: `Change`.
/// The stream of a subject carries the same [messages](crate::StreamMessage) as the stream of its feature,
/// with the [state](Self::State) and the [change](Self::Change) of the subject, and with revisions that count for
/// that one subject alone.
///
/// ```
/// use komrade_control_api::{Feature, Subject};
/// # use komrade_control_api::AnyOperation;
/// use serde::{Deserialize, Serialize};
///
/// # struct Notes;
/// # impl Feature for Notes {
/// #     const NAME: &'static str = "notes";
/// #     type Operation = NoteOperation;
/// #     type State = Vec<String>;
/// #     type Change = String;
/// # }
/// # #[derive(Deserialize)]
/// # enum NoteOperation {}
/// # impl AnyOperation for NoteOperation { const NAMES: &'static [&'static str] = &[]; }
/// #
/// /// One note, which a client has open.
/// struct Note;
///
/// /// What names a note. It travels as the query of the stream: `?name=first`.
/// #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
/// struct NoteName {
///     name: String,
/// }
///
/// impl Subject for Note {
///     type Feature = Notes;
///     const KIND: &'static str = "note";
///     type Name = NoteName;
///     type State = String;
///     type Change = String;
/// }
/// ```
pub trait Subject: 'static {
    /// The feature that serves it.
    type Feature: Feature;
    /// The kind of subject in a path: `change`, as in `/api/review/subjects/change/stream`.
    /// Lowercase letters, digits and `-`.
    const KIND: &'static str;
    /// What names one subject of the kind.
    ///
    /// It travels as the query of the stream's URL, so it is a struct of named fields that each have a text form:
    /// `?repository=github.com%2Facme%2Fwidgets&branch=main`.
    type Name: Debug + Clone + Ord + Serialize + DeserializeOwned + Send + Sync + 'static;
    /// The whole live state of one subject, as a [snapshot](crate::Snapshot) carries it.
    type State: Debug + Serialize + DeserializeOwned + Send + Sync + 'static;
    /// What one thing of that state is now, as a [change](crate::Change) carries it.
    type Change: Debug + Serialize + DeserializeOwned + Send + Sync + 'static;
}

/// The code of the close frame that ends the stream of a subject that its feature does not know.
///
/// It is one of the codes that the WebSocket protocol leaves to an application, so no other close means it.
pub const SUBJECT_NOT_KNOWN: u16 = 4404;
