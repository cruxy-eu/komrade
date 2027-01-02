//! What the journal says of one forge: what is left there, and what it was asked.

use chrono::TimeDelta;
use komrade_hq_shell::{Clock, Timestamp, Zone};
use komrade_journal_api::words::name;
use komrade_journal_api::{
    AskOutcome, AskedBecause, Budget, Entry, ForgeQuestion, Kind, Points, Subject, Tail,
};
use komrade_kernel::ForgeHost;

use crate::words;

/// What the head of the journal says of a forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meter {
    pub host: ForgeHost,
    pub stands: Stands,
}

/// How I stand with a forge now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    Left {
        remaining: u32,
        limit: u32,
    },
    /// It answers nothing until then.
    Refused {
        until: Timestamp,
    },
}

impl Meter {
    /// The forges that said what is left or that refuse now, by the names of their hosts.
    pub fn of_each(tail: &Tail, now: Timestamp) -> Vec<Self> {
        let mut hosts: Vec<&ForgeHost> = tail.budgets.iter().map(|it| &it.host).collect();
        hosts.extend(tail.entries.iter().filter_map(asked_of));
        hosts.sort_unstable();
        hosts.dedup();
        let meters = hosts.into_iter().filter_map(|host| {
            let stands = Stands::at(host, tail, now)?;
            let host = host.clone();
            Some(Self { host, stands })
        });
        meters.collect()
    }
}

impl Stands {
    fn at(host: &ForgeHost, tail: &Tail, now: Timestamp) -> Option<Self> {
        let mut asked = tail.entries.iter().rev();
        let last = asked.find(|it| asked_of(it) == Some(host));
        if let Some(until) = last.and_then(refused_until).filter(|until| *until > now) {
            return Some(Self::Refused { until });
        }
        let budget = budget_of(host, tail)?;
        let remaining = match FullAgain::of(budget, now) {
            FullAgain::At(_) => budget.remaining,
            FullAgain::Already => budget.limit,
        };
        Some(Self::Left {
            remaining,
            limit: budget.limit,
        })
    }

    /// How much of the meter is filled, from 0 to 1. Nothing is while the forge refuses.
    pub fn filled(self) -> f32 {
        match self {
            Self::Refused { .. } | Self::Left { limit: 0, .. } => 0.,
            #[expect(clippy::cast_precision_loss, reason = "it is drawn")]
            Self::Left { remaining, limit } => (remaining as f32 / limit as f32).min(1.),
        }
    }
}

/// When a budget is full again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullAgain {
    At(Timestamp),
    /// The moment is over, and the forge was not asked since.
    Already,
}

impl FullAgain {
    fn of(budget: &Budget, now: Timestamp) -> Self {
        match budget.resets_at > now {
            true => Self::At(budget.resets_at),
            false => Self::Already,
        }
    }
}

/// What a forge was asked lately, in all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lately {
    pub since: Since,
    pub calls: usize,
    /// What they cost, when the forge said it of one of them at least.
    pub points: Option<u64>,
    /// Missing when the forge never said what is left.
    pub full_again: Option<FullAgain>,
}

/// From when on the questions are counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    AnHourAgo,
    /// The daemon sends no entry from before this moment, which is less than an hour ago.
    TheOldestEntry(Timestamp),
}

impl Lately {
    pub fn at(host: &ForgeHost, tail: &Tail, now: Timestamp) -> Self {
        let an_hour_ago = now - TimeDelta::hours(1);
        let oldest = tail.entries.front().filter(|it| it.number.get() > 1);
        let asked = tail.entries.iter().filter(|it| it.at > an_hour_ago);
        let asked: Vec<&Entry> = asked.filter(|it| asked_of(it) == Some(host)).collect();
        let costs = asked.iter().filter_map(|it| points_of(it));
        let costs: Vec<u64> = costs.map(|it| it.cost.into()).collect();
        Self {
            since: match oldest.filter(|it| it.at > an_hour_ago) {
                Some(oldest) => Since::TheOldestEntry(oldest.at),
                None => Since::AnHourAgo,
            },
            calls: asked.len(),
            points: (!costs.is_empty()).then(|| costs.iter().sum()),
            full_again: budget_of(host, tail).map(|it| FullAgain::of(it, now)),
        }
    }

    /// The line over what the forge was asked.
    pub fn says(self, zone: Zone) -> String {
        let calls = counted(self.calls, "call", "calls");
        let since = match self.since {
            Since::AnHourAgo => "in the last hour".to_owned(),
            Since::TheOldestEntry(at) => format!("since {}", short_time(at, zone)),
        };
        let cost = match self.points {
            Some(1) => ", for 1 point".to_owned(),
            Some(points) => format!(", for {} points", number(points)),
            None => String::new(),
        };
        let full = match self.full_again {
            Some(FullAgain::At(at)) => {
                format!(" The budget is full again at {}.", short_time(at, zone))
            }
            Some(FullAgain::Already) => " The budget is full.".to_owned(),
            None => String::new(),
        };
        format!("{calls} {since}{cost}.{full}")
    }
}

/// One question to a forge, as its row says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub time: String,
    pub what: String,
    pub because: &'static str,
    pub ended: Ended,
}

/// How a question ended, in the columns at the right of its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Answered {
        took: String,
        /// Nothing where the forge did not say it.
        cost: String,
        left: String,
    },
    /// It has the room of all three.
    Not(String),
}

impl Asked {
    /// `None` for an entry that is no question to a forge.
    pub fn of(entry: &Entry, clock: Clock) -> Option<Self> {
        let Kind::ForgeAsked {
            question,
            because,
            took_ms,
            outcome,
        } = &entry.kind
        else {
            return None;
        };
        let refused = |until: Timestamp| {
            let until = match clock.zone.days_ago(until, entry.at) {
                0 => short_time(until, clock.zone),
                _ => clock.moment(until),
            };
            Ended::Not(format!("refused until {until}"))
        };
        Some(Self {
            time: words::time(entry.at, clock.zone),
            what: what(question),
            because: why(*because),
            ended: match outcome {
                AskOutcome::Answered { points } => Ended::Answered {
                    took: format!("{} ms", number(*took_ms)),
                    cost: points.map_or_else(String::new, |it| number(it.cost.into())),
                    left: points.map_or_else(String::new, |it| number(it.remaining.into())),
                },
                AskOutcome::NotSignedIn => Ended::Not("not signed in".to_owned()),
                AskOutcome::MustWait { until } => refused(*until),
                AskOutcome::Unreachable { .. } => Ended::Not("no answer of use".to_owned()),
                AskOutcome::Unknown => Ended::Not("not known how it ended".to_owned()),
            },
        })
    }
}

/// The forge that `entry` says was asked.
pub fn asked_of(entry: &Entry) -> Option<&ForgeHost> {
    match (&entry.kind, &entry.subject) {
        (Kind::ForgeAsked { .. }, Some(Subject::Forge { host })) => Some(host),
        _ => None,
    }
}

fn budget_of<'a>(host: &ForgeHost, tail: &'a Tail) -> Option<&'a Budget> {
    tail.budgets.iter().find(|it| it.host == *host)
}

fn outcome_of(entry: &Entry) -> Option<&AskOutcome> {
    match &entry.kind {
        Kind::ForgeAsked { outcome, .. } => Some(outcome),
        _ => None,
    }
}

fn refused_until(entry: &Entry) -> Option<Timestamp> {
    match outcome_of(entry)? {
        AskOutcome::MustWait { until } => Some(*until),
        AskOutcome::Answered { .. }
        | AskOutcome::NotSignedIn
        | AskOutcome::Unreachable { .. }
        | AskOutcome::Unknown => None,
    }
}

fn points_of(entry: &Entry) -> Option<Points> {
    match outcome_of(entry)? {
        AskOutcome::Answered { points } | AskOutcome::Unreachable { points } => *points,
        AskOutcome::NotSignedIn | AskOutcome::MustWait { .. } | AskOutcome::Unknown => None,
    }
}

fn what(question: &ForgeQuestion) -> String {
    let of_repositories = |count: usize| counted(count, "repository", "repositories");
    match question {
        ForgeQuestion::PullRequests => "The open pull requests that concern you".to_owned(),
        ForgeQuestion::Merges { branches } => {
            let branches = counted(*branches, "branch", "branches");
            format!("What was merged from {branches}")
        }
        ForgeQuestion::Number {
            number,
            repositories,
        } => format!("What #{number} is in {}", of_repositories(*repositories)),
        ForgeQuestion::Titles { repositories } => {
            format!("Titles in {}", of_repositories(*repositories))
        }
        ForgeQuestion::Text { number, repository } => {
            format!("The text of {} #{number}", name(repository.name()))
        }
        ForgeQuestion::Content { number, repository } => {
            format!("All of {} #{number}", name(repository.name()))
        }
        ForgeQuestion::Unknown => "Something that this app does not know".to_owned(),
    }
}

fn why(because: AskedBecause) -> &'static str {
    match because {
        AskedBecause::BeganToWork => "review began to work",
        AskedBecause::PullRequestLookedAt => "you look at a pull request",
        AskedBecause::ToldToAsk => "review was told to ask now",
        AskedBecause::BranchesJoined => "there are new branches",
        AskedBecause::SomebodyWaits => "somebody waits for it",
        AskedBecause::Unknown => "not known",
    }
}

fn short_time(at: Timestamp, zone: Zone) -> String {
    zone.at(at).format("%H:%M").to_string()
}

fn counted(count: usize, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

/// `4943` as `4 943`, with a space at which no line breaks.
pub fn number(number: u64) -> String {
    let digits = number.to_string();
    let mut grouped = String::with_capacity(digits.len() + 2);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            grouped.push('\u{a0}');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;
    use komrade_journal_api::Keeping;

    use super::*;

    const GITHUB: &str = "github.com";

    fn at(time: &str) -> Timestamp {
        format!("2026-12-29T{time}Z").parse().unwrap()
    }

    fn clock() -> Clock {
        Clock {
            now: at("14:02:30"),
            zone: Zone::new(|_| FixedOffset::east_opt(0).unwrap()),
        }
    }

    fn host(name: &str) -> ForgeHost {
        name.parse().unwrap()
    }

    fn points(cost: u32, remaining: u32) -> Option<Points> {
        Some(Points {
            cost,
            remaining,
            limit: 5000,
            resets_at: at("14:11:00"),
        })
    }

    fn answered(cost: u32, remaining: u32) -> AskOutcome {
        AskOutcome::Answered {
            points: points(cost, remaining),
        }
    }

    fn asked(forge: &str, time: &str, outcome: AskOutcome) -> Entry {
        Entry {
            number: 9.try_into().unwrap(),
            at: at(time),
            actor: None,
            subject: Some(Subject::Forge { host: host(forge) }),
            kind: Kind::ForgeAsked {
                question: ForgeQuestion::Titles { repositories: 2 },
                because: AskedBecause::BranchesJoined,
                took_ms: 1171,
                outcome,
            },
        }
    }

    fn budget(forge: &str, remaining: u32, resets_at: &str) -> Budget {
        Budget {
            host: host(forge),
            said_at: at("13:00:00"),
            remaining,
            limit: 5000,
            resets_at: at(resets_at),
        }
    }

    fn tail(entries: Vec<Entry>, budgets: Vec<Budget>) -> Tail {
        Tail {
            journal: "7f3a9c".parse().unwrap(),
            started: 1.try_into().unwrap(),
            keeping: Keeping::Kept,
            most: 2000,
            entries: entries.into(),
            budgets,
        }
    }

    fn stands(tail: &Tail) -> Vec<(String, Stands)> {
        let meters = Meter::of_each(tail, clock().now).into_iter();
        meters.map(|it| (it.host.to_string(), it.stands)).collect()
    }

    fn left(remaining: u32) -> Stands {
        Stands::Left {
            remaining,
            limit: 5000,
        }
    }

    #[test]
    fn a_meter_says_what_is_left_until_the_budget_is_full_again() {
        let of = |resets_at| stands(&tail(vec![], vec![budget(GITHUB, 4944, resets_at)]));
        assert_eq!(of("14:02:31"), [(GITHUB.to_owned(), left(4944))]);
        assert_eq!(of("14:02:30"), [(GITHUB.to_owned(), left(5000))]);
    }

    #[test]
    fn a_forge_that_refuses_says_until_when_and_then_what_is_left_again() {
        let refused = |until| {
            let until = at(until);
            let refuses = asked(GITHUB, "13:58:00", AskOutcome::MustWait { until });
            tail(vec![refuses], vec![budget(GITHUB, 12, "14:11:00")])
        };
        let until = at("14:05:00");
        assert_eq!(
            stands(&refused("14:05:00")),
            [(GITHUB.to_owned(), Stands::Refused { until })]
        );
        assert_eq!(
            stands(&refused("14:01:00")),
            [(GITHUB.to_owned(), left(12))]
        );

        let mut answers_again = refused("14:05:00");
        let answer = asked(GITHUB, "14:02:00", answered(1, 11));
        answers_again.entries.push_back(answer);
        assert_eq!(stands(&answers_again), [(GITHUB.to_owned(), left(12))]);
    }

    #[test]
    fn each_forge_has_its_own_meter_and_one_that_says_nothing_has_none() {
        let says_nothing = AskOutcome::Answered { points: None };
        let until = at("15:00:00");
        let tail = tail(
            vec![
                asked("codeberg.org", "13:58:00", says_nothing),
                asked("git.acme.org", "13:59:00", AskOutcome::MustWait { until }),
            ],
            vec![budget(GITHUB, 4944, "14:11:00")],
        );
        assert_eq!(
            stands(&tail),
            [
                ("git.acme.org".to_owned(), Stands::Refused { until }),
                (GITHUB.to_owned(), left(4944)),
            ]
        );
    }

    #[test]
    fn a_meter_is_filled_by_what_is_left() {
        let filled = |remaining, limit| Stands::Left { remaining, limit }.filled();
        assert_eq!([filled(0, 4), filled(1, 4), filled(4, 4)], [0., 0.25, 1.]);
        assert_eq!([filled(5, 4), filled(0, 0)], [1., 0.]);
        let until = at("15:00:00");
        assert_eq!(Stands::Refused { until }.filled(), 0.);
    }

    #[test]
    fn the_last_hour_has_what_this_forge_was_asked_and_what_it_cost() {
        let says = |entries, budgets| {
            let lately = Lately::at(&host(GITHUB), &tail(entries, budgets), clock().now);
            lately.says(clock().zone)
        };
        let hour = || {
            vec![
                asked(GITHUB, "13:02:30", answered(900, 4990)),
                asked(GITHUB, "13:02:31", answered(1, 4989)),
                asked("git.acme.org", "13:30:00", answered(7, 1)),
                asked(GITHUB, "13:58:36", answered(1200, 3789)),
            ]
        };
        assert_eq!(
            says(hour(), vec![budget(GITHUB, 3789, "14:11:00")]),
            "2 calls in the last hour, for 1\u{a0}201 points. The budget is full again at 14:11."
        );
        assert_eq!(
            says(vec![], vec![budget(GITHUB, 12, "13:11:00")]),
            "0 calls in the last hour. The budget is full."
        );
        assert_eq!(
            says(hour().split_off(1), vec![]),
            "2 calls since 13:02, for 1\u{a0}201 points."
        );
    }

    #[test]
    fn a_row_says_what_was_asked_why_and_how_it_ended() {
        let row = |outcome| Asked::of(&asked(GITHUB, "13:58:36", outcome), clock()).unwrap();
        let ended = |took: &str, cost: &str, left: &str| Ended::Answered {
            took: took.to_owned(),
            cost: cost.to_owned(),
            left: left.to_owned(),
        };
        assert_eq!(
            row(answered(1, 4944)),
            Asked {
                time: "13:58:36".to_owned(),
                what: "Titles in 2 repositories".to_owned(),
                because: "there are new branches",
                ended: ended("1\u{a0}171 ms", "1", "4\u{a0}944"),
            }
        );
        let silent = AskOutcome::Answered { points: None };
        assert_eq!(row(silent).ended, ended("1\u{a0}171 ms", "", ""));
        let until = |moment: &str| AskOutcome::MustWait {
            until: moment.parse().unwrap(),
        };
        let not = |says: &str| Ended::Not(says.to_owned());
        assert_eq!(
            row(until("2026-12-29T14:11:00Z")).ended,
            not("refused until 14:11")
        );
        assert_eq!(row(AskOutcome::NotSignedIn).ended, not("not signed in"));
        let unreachable = AskOutcome::Unreachable {
            points: points(1, 9),
        };
        assert_eq!(row(unreachable).ended, not("no answer of use"));
    }

    #[test]
    fn a_number_has_its_thousands_apart() {
        let written = [0, 999, 1000, 4943, 1_234_567].map(number);
        let as_read = written.map(|it| it.replace('\u{a0}', " "));
        assert_eq!(as_read, ["0", "999", "1 000", "4 943", "1 234 567"]);
    }
}
