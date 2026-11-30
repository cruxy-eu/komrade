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
