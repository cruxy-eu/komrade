//! Features and their operations: what a feature serves, and what a client asks of it, one request at a time.

use std::fmt::Debug;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// A named part that a daemon mounts on its control plane, as the types that travel for it.
///
/// A feature's `api` crate declares it with a type of its own, which holds nothing: `Review`.
/// The client names that type to [follow](crate::StreamMessage) the feature,
/// and each operation names it as the feature that serves it.
pub trait Feature: 'static {
    /// The name of the feature in a path: `review`, as in `/api/review/operations`.
    /// Lowercase letters, digits and `-`.
    const NAME: &'static str;
    /// Every operation of the feature, as one value: what a server reads.
    type Operation: AnyOperation;
    /// The whole live state, as a [snapshot](crate::Snapshot) carries it.
    type State: Debug + Serialize + DeserializeOwned + Send + Sync + 'static;
    /// What one thing of the live state is now, as a [change](crate::Change) carries it.
    type Change: Debug + Serialize + DeserializeOwned + Send + Sync + 'static;
}

/// One request that a client asks of a feature, with what it gets back.
///
/// Each operation is a type of its own, a struct with named fields, and names its feature, its answer and its error.
/// The error holds only what can go wrong with that operation, so a client decides on every variant of it.
/// Operations that fail in the same ways share an error, and an operation that cannot fail has an error without
/// variants.
///
/// An operation travels in an [`OperationRequest`]: its keys, with its [name](Self::NAME) next to them.
/// Its answer travels as the `serde` form of [`Answer`](Self::Answer), and its failure as the form of
/// [`Error`](Self::Error). No operation has a key named `operation`.
pub trait Operation: Serialize {
    /// The feature that serves it.
    type Feature: Feature;
    /// What it is called in a request: `mark-read`.
    const NAME: &'static str;
    /// What the feature answers with when the operation succeeds. An answer of `()` is `null`.
    type Answer: Debug + Serialize + DeserializeOwned;
    /// Why the operation failed. Each variant is a case that a client decides on,
    /// and its `serde` form names the variant with an `error` key.
    type Error: std::error::Error + Serialize + DeserializeOwned;
}

/// Every operation of one feature, as one value: what a server reads before it knows which operation came.
///
/// A feature's `api` crate implements it on an enum with a variant for each operation,
/// tagged by the `operation` key: `#[serde(tag = "operation", rename_all = "kebab-case")]`.
///
/// [`NAMES`](Self::NAMES) repeats the names that `serde` gives the variants, so the crate tests that the two agree:
/// a request of every operation, written as a client writes it, reads as the variant of that operation, and
/// `NAMES` holds the name of every variant and nothing else.
/// The test names each variant in a `match`, so a new variant does not compile until the test sends it.
///
/// ```
/// use std::collections::BTreeSet;
///
/// use komrade_control_api::{AnyOperation, Feature, Operation, OperationRequest};
/// use serde::{Deserialize, Serialize};
///
/// struct Notes;
///
/// impl Feature for Notes {
///     const NAME: &'static str = "notes";
///     type Operation = NoteOperation;
///     type State = Vec<String>;
///     type Change = String;
/// }
///
/// #[derive(Deserialize)]
/// #[serde(tag = "operation", rename_all = "kebab-case")]
/// enum NoteOperation {
///     AddNote(AddNote),
///     ListNotes(ListNotes),
/// }
///
/// impl AnyOperation for NoteOperation {
///     const NAMES: &'static [&'static str] = &[AddNote::NAME, ListNotes::NAME];
/// }
///
/// #[derive(Serialize, Deserialize)]
/// struct AddNote {
///     text: String,
/// }
///
/// impl Operation for AddNote {
///     type Feature = Notes;
///     const NAME: &'static str = "add-note";
///     type Answer = ();
///     type Error = NoteError;
/// }
///
/// #[derive(Serialize, Deserialize)]
/// struct ListNotes {}
///
/// impl Operation for ListNotes {
///     type Feature = Notes;
///     const NAME: &'static str = "list-notes";
///     type Answer = Vec<String>;
///     type Error = NoteError;
/// }
///
/// #[derive(Debug, thiserror::Error, Serialize, Deserialize)]
/// enum NoteError {}
///
/// /// The name of the operation that a variant holds. A new variant does not compile until it is named here.
/// fn name(operation: &NoteOperation) -> &'static str {
///     match operation {
///         NoteOperation::AddNote(_) => AddNote::NAME,
///         NoteOperation::ListNotes(_) => ListNotes::NAME,
///     }
/// }
///
/// /// The name of `operation`, and the body of its request.
/// fn request<O: Operation>(operation: O) -> (&'static str, String) {
///     let body = serde_json::to_string(&OperationRequest::new(&operation)).expect("a request has a form");
///     (O::NAME, body)
/// }
///
/// // In a test of the feature's `api` crate.
/// let every_operation = [request(AddNote { text: "first".to_owned() }), request(ListNotes {})];
/// for (sent, body) in &every_operation {
///     let read: NoteOperation = serde_json::from_str(body).expect("an operation of the feature");
///     assert_eq!(name(&read), *sent);
/// }
/// let sent: BTreeSet<&str> = every_operation.iter().map(|(name, _)| *name).collect();
/// assert_eq!(sent, NoteOperation::NAMES.iter().copied().collect());
/// assert_eq!(sent.len(), NoteOperation::NAMES.len());
/// ```
pub trait AnyOperation: DeserializeOwned + Send + 'static {
    /// The [name](Operation::NAME) of every operation of the feature.
    /// A request that names another operation is one that the feature does not serve.
    const NAMES: &'static [&'static str];
}

/// One request to a feature, as a client sends it: the operation by its name, with its keys next to it.
///
/// With `serde`, it is one map:
/// `{ "operation": "mark-read", "repository": "github.com/cruxy-eu/komrade", "number": 104 }`.
#[derive(Debug, Serialize)]
pub struct OperationRequest<'a, O: Operation> {
    operation: &'static str,
    #[serde(flatten)]
    keys: &'a O,
}

impl<'a, O: Operation> OperationRequest<'a, O> {
    /// The request that asks `operation`.
    pub const fn new(operation: &'a O) -> Self {
        Self {
            operation: O::NAME,
            keys: operation,
        }
    }
}

/// The name of the operation that a request asks, read before the request itself.
///
/// A server reads it first, to tell a request that names an operation the feature does not serve
/// from one that it cannot read. It takes the `operation` key, and leaves every other key.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RequestedOperation {
    pub operation: String,
}
