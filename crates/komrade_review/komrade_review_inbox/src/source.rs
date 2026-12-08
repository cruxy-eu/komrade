//! What the inbox needs from outside: a source of rows, as a contract that the edge fills and runs.

use crate::row::RowsStated;

/// A source of rows: something that has rows to show, as the sessions of a machine have.
///
/// It is a stream: the edge follows [`next`](Self::next), and never asks it for a value.
/// It hands over the whole of what it has each time, with the moment that is as of,
/// so what makes it say something, and how often, is its own matter.
///
/// The inbox runs none of it: the edge awaits it, hands review the [branches](RowsStated::branches)
/// of what it states, and then the inbox the rows.
pub trait RowSource: Send + Sync {
    /// The rows as they are now, the first time, and after that the next time the source has something to say.
    fn next(&self) -> impl Future<Output = RowsStated> + Send;
}
