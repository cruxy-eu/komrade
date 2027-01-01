use komrade_hq_shell::{Timestamp, Zone};
use komrade_journal_api::Entry;

use crate::words;

/// One line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// The day of the entries under it, with its date when `day` does not say that.
    Day { day: String, date: Option<String> },
    /// The entry at this place among those that are listed.
    Entry(usize),
}

/// `entries` in their order, with the day over the first one of each.
pub fn lines(entries: &[Entry], now: Timestamp, zone: Zone) -> Vec<Line> {
    let mut lines = Vec::with_capacity(entries.len());
    let mut day_before = None;
    for (at, entry) in entries.iter().enumerate() {
        let day = zone.at(entry.at).date_naive();
        if day_before.replace(day) != Some(day) {
            lines.push(words::day(entry.at, now, zone));
        }
        lines.push(Line::Entry(at));
    }
    lines
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;

    use super::*;
    use crate::fixtures::entries_at;

    #[test]
    fn each_day_stands_once_over_its_entries_in_the_zone_of_the_window() {
        let now: Timestamp = "2026-12-29T14:02:30Z".parse().unwrap();
        let utc = Zone::new(|_| FixedOffset::east_opt(0).unwrap());
        let mut entries = entries_at(now);
        entries.truncate(3);
        entries[1].at = "2026-12-28T23:30:00Z".parse().unwrap();
        entries[2].at = "2026-12-20T10:00:00Z".parse().unwrap();
        let day = |day: &str, date: Option<&str>| Line::Day {
            day: day.to_owned(),
            date: date.map(str::to_owned),
        };

        let expected = [
            day("Today", Some("Tuesday 29 December")),
            Line::Entry(0),
            day("Yesterday", Some("Monday 28 December")),
            Line::Entry(1),
            day("Sunday 20 December", None),
            Line::Entry(2),
        ];
        assert_eq!(lines(&entries, now, utc), expected);

        let an_hour_east = Zone::new(|_| FixedOffset::east_opt(3600).unwrap());
        assert_eq!(
            lines(&entries, now, an_hour_east)[1..3],
            [Line::Entry(0), Line::Entry(1)]
        );
    }
}
