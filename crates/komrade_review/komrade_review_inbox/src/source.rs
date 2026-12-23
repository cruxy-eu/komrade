//! What the inbox needs from outside: a source of rows, as a contract that the edge fills and runs.

use crate::row::RowsStated;

/// A source of rows: something that has rows to show, as the sessions of a machine have.
///
/// It is a stream: the edge follows [`next`](Self::next), and never asks it for a value.
/// It hands over the whole of what it has each time, with the moment that is as of,
/// so what makes it say something, and how often, is its own matter.
/// It is told when someone [looks](Self::work) and when nobody does any more: what it does to stay current it may
/// save for then. It starts at rest, and states its first set also there.
///
/// The inbox runs none of it: the edge awaits it, hands review the [branches](RowsStated::branches)
/// of what it states, and then the inbox the rows.
pub trait RowSource: Send + Sync {
    /// Someone looks: state what changed meanwhile, and stay as current as can be.
    fn work(&self) -> impl Future<Output = ()> + Send;

    /// Nobody looks: look for nothing until told to work.
    fn rest(&self) -> impl Future<Output = ()> + Send;

    /// Someone asked for what is there now: read all of it again, and rely on nothing that was heard. A set that is
    /// the same need not be stated again.
    fn read_again(&self) -> impl Future<Output = ()> + Send;

    /// The rows as they are now, the first time, and after that the next time the source has something to say.
    fn next(&self) -> impl Future<Output = RowsStated> + Send;
}
