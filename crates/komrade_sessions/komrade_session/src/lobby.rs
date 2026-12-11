//! The lobby, where komrade sends me when it ends the session I am in, and
//! what its status line says. The moment is handed in.

use std::path::PathBuf;

use chrono::{DateTime, FixedOffset, Timelike};

use crate::terminal::TerminalName;

/// The terminal komrade sends me to when it ends the session I am in:
/// it runs `command` (the session picker) in `cwd`, and ends when the
/// command does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lobby {
    pub command: String,
    pub cwd: PathBuf,
}

impl Lobby {
    /// The lobby's name. A worktree's session is named after its directory,
    /// with its project in front, so only a directory of this name outside
    /// every project would give one the same.
    pub fn name() -> TerminalName {
        TerminalName::new("komrade-lobby")
    }
}

/// The part of the day a moment falls in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shift {
    /// 05:00 to 12:00.
    Morning,
    /// 12:00 to 17:00.
    Afternoon,
    /// 17:00 to 22:00.
    Evening,
    /// 22:00 to 05:00.
    Night,
}

impl Shift {
    pub fn at(now: DateTime<FixedOffset>) -> Self {
        match now.hour() {
            5..=11 => Self::Morning,
            12..=16 => Self::Afternoon,
            17..=21 => Self::Evening,
            _ => Self::Night,
        }
    }

    /// The masthead of the lobby during this shift.
    pub fn banner(self) -> &'static str {
        match self {
            Self::Morning => "☀ ═══ KOMRADE · MORNING SHIFT ═══",
            Self::Afternoon => "⚒ ═══ KOMRADE · AFTERNOON SHIFT ═══",
            Self::Evening => "☭ ═══ KOMRADE · EVENING SHIFT ═══",
            Self::Night => "☾ ═══ KOMRADE · NIGHT SHIFT ═══",
        }
    }
}

/// What the lobby's status line says after a removal, line by line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bulletin {
    pub lines: Vec<String>,
}

impl Bulletin {
    const LIQUIDATIONS: [&str; 5] = [
        "Komrade, the session `{}` has been liquidated. ☭",
        "The session `{}` has fulfilled its quota and is retired with honour.",
        "`{}` is sent to the archives, Komrade. Its worktree returns to the people.",
        "Komrade, `{}` is dissolved by decree of the committee.",
        "The branch `{}` has served the revolution. Its tmux session is no more.",
    ];

    const SLOGANS: [&str; 7] = [
        "Fewer lines, more output!",
        "Every test green, every branch merged!",
        "A clean worktree is a happy worktree!",
        "Workers of all crates, compile!",
        "No warning left behind!",
        "The five-year plan ships in five sprints!",
        "From each worktree according to its branch!",
    ];

    /// The bulletin for the removal of `removed` at `now`, when
    /// `started_today` of the sessions still in the registry were started
    /// on the day of `now`.
    pub fn of_removal(
        removed: &TerminalName,
        now: DateTime<FixedOffset>,
        started_today: usize,
    ) -> Self {
        let message = Self::LIQUIDATIONS[Self::pick(now.timestamp(), Self::LIQUIDATIONS.len())]
            .replace("{}", removed.as_str());
        let slogan = Self::slogan_of_the_day(now);
        Self {
            lines: vec![
                format!("{}  {message}", Shift::at(now).banner()),
                format!(
                    "Slogan of the day: {slogan}  │  Sessions started today still standing: {started_today}"
                ),
            ],
        }
    }

    /// The same all day, so the whole day works to one slogan.
    pub fn slogan_of_the_day(now: DateTime<FixedOffset>) -> &'static str {
        let day = now
            .date_naive()
            .signed_duration_since(chrono::NaiveDate::MIN);
        Self::SLOGANS[Self::pick(day.num_days(), Self::SLOGANS.len())]
    }

    fn pick(seed: i64, of: usize) -> usize {
        // `of` is a list's length, never zero.
        seed.rem_euclid(of as i64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(moment: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(moment).unwrap()
    }

    #[test]
    fn the_shift_follows_the_hour_where_the_user_is() {
        assert_eq!(Shift::at(at("2026-12-10T05:00:00+01:00")), Shift::Morning);
        assert_eq!(Shift::at(at("2026-12-10T11:59:59+01:00")), Shift::Morning);
        assert_eq!(Shift::at(at("2026-12-10T12:00:00+01:00")), Shift::Afternoon);
        assert_eq!(Shift::at(at("2026-12-10T17:00:00+01:00")), Shift::Evening);
        assert_eq!(Shift::at(at("2026-12-10T22:00:00+01:00")), Shift::Night);
        assert_eq!(Shift::at(at("2026-12-10T04:59:59+01:00")), Shift::Night);
        // 23:30 UTC is already the next morning in Tokyo.
        assert_eq!(Shift::at(at("2026-12-11T08:30:00+09:00")), Shift::Morning);
    }

    #[test]
    fn the_slogan_stays_the_same_all_day_and_changes_with_the_day() {
        let morning = Bulletin::slogan_of_the_day(at("2026-12-10T00:00:00+01:00"));
        let night = Bulletin::slogan_of_the_day(at("2026-12-10T23:59:59+01:00"));
        let tomorrow = Bulletin::slogan_of_the_day(at("2026-12-11T00:00:00+01:00"));

        assert_eq!(morning, night);
        assert_ne!(morning, tomorrow);
    }

    #[test]
    fn every_slogan_comes_round_in_a_week() {
        let week: std::collections::HashSet<_> = (10..17)
            .map(|day| Bulletin::slogan_of_the_day(at(&format!("2026-12-{day}T12:00:00+01:00"))))
            .collect();

        assert_eq!(week.len(), Bulletin::SLOGANS.len());
    }

    #[test]
    fn the_bulletin_names_the_session_the_shift_the_slogan_and_the_day_s_count() {
        let now = at("2026-12-10T09:15:00+01:00");

        let bulletin = Bulletin::of_removal(&TerminalName::new("gmq/fix-foo"), now, 3);

        assert_eq!(bulletin.lines.len(), 2);
        assert!(bulletin.lines[0].starts_with("☀ ═══ KOMRADE · MORNING SHIFT ═══  "));
        assert!(bulletin.lines[0].contains("`gmq/fix-foo`"));
        assert_eq!(
            bulletin.lines[1],
            format!(
                "Slogan of the day: {}  │  Sessions started today still standing: 3",
                Bulletin::slogan_of_the_day(now)
            )
        );
    }

    #[test]
    fn the_message_varies_with_the_moment() {
        let messages: std::collections::HashSet<_> = (0..5)
            .map(|second| {
                let now = at(&format!("2026-12-10T09:15:0{second}+01:00"));
                Bulletin::of_removal(&TerminalName::new("gmq/fix-foo"), now, 0).lines[0].clone()
            })
            .collect();

        assert_eq!(messages.len(), Bulletin::LIQUIDATIONS.len());
    }

    #[test]
    fn komrade_is_spelled_with_a_k() {
        for line in Bulletin::LIQUIDATIONS.iter().chain(&Bulletin::SLOGANS) {
            assert!(!line.to_lowercase().contains("comrade"), "{line}");
        }
    }
}
