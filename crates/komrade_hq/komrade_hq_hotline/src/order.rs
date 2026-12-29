//! The order in which I answer.

use std::cmp::Ordering;

use crate::item::{Decided, Item, Standing};
use crate::state::RowView;

/// The headings, in the order in which they stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// What I can decide on its row.
    DecideHere,
    CloserLook,
    /// Nobody waits for my answer any more.
    WentOnWithoutMe,
    /// It came while I was there, and stands in its own group the next time.
    JustCame,
}

impl Group {
    pub(crate) fn of(item: &Item, decided: Decided) -> Self {
        match (item, decided) {
            (Item::WentOn(_), _) => Self::WentOnWithoutMe,
            (Item::Message(_) | Item::Permission(_), Decided::OnTheRow) => Self::DecideHere,
            (Item::Message(_) | Item::Permission(_), Decided::Closer(_)) => Self::CloserLook,
        }
    }
}

pub(crate) fn compare(one: &RowView, other: &RowView) -> Ordering {
    let weighs = |row: &RowView| {
        let holds_nothing_up = !row.item.holds_something_up();
        (
            row.group,
            rank(row.standing),
            holds_nothing_up,
            row.item.since(),
        )
    };
    let by_weight = weighs(one).cmp(&weighs(other));
    by_weight.then_with(|| one.item.id().compare(&other.item.id()))
}

fn rank(standing: Standing) -> u8 {
    match standing {
        Standing::StandsStill { .. } => 0,
        Standing::WorksOn => 1,
        Standing::NotKnown => 2,
    }
}
