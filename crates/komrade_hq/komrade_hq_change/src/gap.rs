//! The room that an open answer takes under its line.
//!
//! The rows of the code are as high as each other, and only the ones in sight are drawn. So an open answer takes a number
//! of whole rows, which are drawn and are no rows of the code. Everything else counts the rows of the code alone, and
//! [`DrawnRows`] goes from the one count to the other.

use std::ops::Range;

use crate::all_files::row_at;
use crate::view::InSight;

/// The room under the row `after` of the code: so many drawn rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gap {
    pub after: usize,
    pub rows: usize,
}

/// The rows of the code as they are drawn, with the gap under one of them when there is one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DrawnRows {
    pub gap: Option<Gap>,
}

/// What a drawn row shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drawn {
    /// This row of the code.
    Code(usize),
    /// A part of the gap under this one.
    GapUnder(usize),
}

/// How far down the code is scrolled, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrolled {
    /// As it would be without the gap.
    pub code: f32,
    /// How much of the gap is above the top.
    pub of_the_gap: f32,
}

impl DrawnRows {
    /// How many rows are drawn of a code of `rows` rows.
    pub fn count(self, rows: usize) -> usize {
        rows + self.gap.map_or(0, |gap| gap.rows)
    }

    /// Where the row `row` of the code is drawn.
    pub fn place_of(self, row: usize) -> usize {
        match self.gap {
            Some(gap) if row > gap.after => row + gap.rows,
            Some(_) | None => row,
        }
    }

    /// What the drawn row `at` shows.
    pub fn shows(self, at: usize) -> Drawn {
        match self.gap {
            Some(gap) if at > gap.after + gap.rows => Drawn::Code(at - gap.rows),
            Some(gap) if at > gap.after => Drawn::GapUnder(gap.after),
            Some(_) | None => Drawn::Code(at),
        }
    }

    /// The rows of the code that the drawn rows `rows` show.
    pub fn of_the_code(self, rows: Range<usize>) -> Range<usize> {
        // How many rows of the code are above the drawn row `at`.
        let above = |at: usize| match self.gap {
            Some(gap) if at > gap.after => (at - gap.rows.min(at)).max(gap.after + 1),
            Some(_) | None => at,
        };
        above(rows.start)..above(rows.end)
    }

    /// `scrolled`, which is as the code is drawn, in lines that are `line` high.
    pub fn without_the_gap(self, scrolled: f32, line: f32) -> Scrolled {
        let of_the_gap = self.gap.map_or(0., |gap| {
            let top = line * (gap.after + 1) as f32;
            (scrolled - top).clamp(0., line * gap.rows as f32)
        });
        Scrolled {
            code: scrolled - of_the_gap,
            of_the_gap,
        }
    }

    /// How far the code is scrolled as it is drawn, when it is `scrolled` in lines that are `line` high.
    pub fn with_the_gap(self, scrolled: Scrolled, line: f32) -> f32 {
        let Some(gap) = self.gap else {
            return scrolled.code;
        };
        let top = line * (gap.after + 1) as f32;
        let height = line * gap.rows as f32;
        scrolled.code
            + match scrolled.code {
                code if code < top => 0.,
                code if code > top => height,
                _ => scrolled.of_the_gap.min(height),
            }
    }

    /// The part of the code that is in sight, when `in_sight` is that of the drawn rows.
    pub fn code_in_sight(self, in_sight: InSight, line: f32) -> InSight {
        let end = in_sight.scrolled + in_sight.height;
        let scrolled = self.without_the_gap(in_sight.scrolled, line).code;
        InSight {
            scrolled,
            height: self.without_the_gap(end, line).code - scrolled,
        }
    }

    /// How far the drawn code has to be scrolled down for the row `row` of the code to be in sight, or nothing when it is.
    /// The gap under it is to be in sight too, as far as there is room for both. The first `covered` rows are under a head
    /// that stays at the top.
    pub fn to_see(self, in_sight: InSight, row: usize, line: f32, covered: usize) -> Option<f32> {
        let of_the_row = in_sight.to_see(self.place_of(row), line, covered);
        let Some(gap) = self.gap.filter(|gap| gap.after == row) else {
            return of_the_row;
        };
        let end = line * (row + 1 + gap.rows) as f32;
        let to_its_end = end - in_sight.height;
        let scrolled = of_the_row.unwrap_or(in_sight.scrolled);
        if to_its_end <= scrolled {
            return of_the_row;
        }
        let row_at_the_top = line * row.saturating_sub(covered) as f32;
        let to_both = to_its_end.min(row_at_the_top);
        // The end is out of sight in any case, and the line at the top already.
        (to_both > in_sight.scrolled || of_the_row.is_some()).then_some(to_both)
    }

    /// The row of the code that is at the top, or the one that the gap at the top is under.
    pub(crate) fn at_the_top(self, scrolled: f32, line: f32) -> usize {
        match self.shows(row_at(scrolled, line)) {
            Drawn::Code(row) | Drawn::GapUnder(row) => row,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: f32 = 20.;

    /// Three drawn rows under the row 4 of the code.
    const OPEN: DrawnRows = DrawnRows {
        gap: Some(Gap { after: 4, rows: 3 }),
    };

    const CLOSED: DrawnRows = DrawnRows { gap: None };

    #[test]
    fn the_rows_after_the_gap_are_drawn_lower_and_each_is_found_again() {
        assert_eq!(OPEN.count(10), 13);
        let shown: Vec<Drawn> = (3..9).map(|at| OPEN.shows(at)).collect();
        assert_eq!(
            shown,
            [
                Drawn::Code(3),
                Drawn::Code(4),
                Drawn::GapUnder(4),
                Drawn::GapUnder(4),
                Drawn::GapUnder(4),
                Drawn::Code(5),
            ]
        );
        for row in 0..10 {
            assert_eq!(OPEN.shows(OPEN.place_of(row)), Drawn::Code(row));
            assert_eq!(CLOSED.shows(CLOSED.place_of(row)), Drawn::Code(row));
        }
    }

    #[test]
    fn drawn_rows_show_the_rows_of_the_code_that_are_among_them() {
        assert_eq!(OPEN.of_the_code(0..13), 0..10);
        assert_eq!(OPEN.of_the_code(2..6), 2..5);
        assert_eq!(OPEN.of_the_code(6..10), 5..7);
        assert_eq!(OPEN.of_the_code(5..8), 5..5, "the gap alone");
        assert_eq!(CLOSED.of_the_code(5..8), 5..8);
    }

    #[test]
    fn a_scroll_is_the_same_after_it_was_told_without_the_gap() {
        for scrolled in [0., 30., 99., 100., 101., 130., 160., 161., 300.] {
            let without = OPEN.without_the_gap(scrolled, LINE);
            assert_eq!(OPEN.with_the_gap(without, LINE), scrolled);
        }
    }

    #[test]
    fn what_i_look_at_stays_when_an_answer_above_it_opens_or_closes() {
        // The row 7 is at the top.
        let closed = CLOSED.without_the_gap(140., LINE);
        assert_eq!(OPEN.with_the_gap(closed, LINE), 200.);
        let open = OPEN.without_the_gap(200., LINE);
        assert_eq!(CLOSED.with_the_gap(open, LINE), 140.);
        // The row 2 is, and nothing above it changes.
        let closed = CLOSED.without_the_gap(40., LINE);
        assert_eq!(OPEN.with_the_gap(closed, LINE), 40.);
    }

    #[test]
    fn an_answer_that_opens_comes_in_sight_with_its_line() {
        let in_sight = |scrolled, height| InSight { scrolled, height };
        assert_eq!(OPEN.to_see(in_sight(0., 200.), 4, LINE, 0), None);
        // The line is the last one in sight.
        assert_eq!(OPEN.to_see(in_sight(0., 100.), 4, LINE, 0), Some(60.));
        // There is no room for all of it, so the line is at the top.
        assert_eq!(OPEN.to_see(in_sight(0., 60.), 4, LINE, 0), Some(80.));
        assert_eq!(OPEN.to_see(in_sight(80., 60.), 4, LINE, 0), None);
        // A head stays at the top, and does not lie over the line.
        assert_eq!(OPEN.to_see(in_sight(0., 100.), 4, LINE, 2), Some(40.));
        // Another row has no gap under it.
        assert_eq!(OPEN.to_see(in_sight(0., 100.), 1, LINE, 0), None);
        let without = CLOSED.to_see(in_sight(0., 100.), 9, LINE, 0);
        assert_eq!(without, in_sight(0., 100.).to_see(9, LINE, 0));
    }
}
