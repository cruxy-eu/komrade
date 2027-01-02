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
    /// So much was left then. It is not known when the budget is full again, and it may have been since.
    LeftThen {
        remaining: u32,
        limit: u32,
        at: Timestamp,
    },
    /// The budget was full then, and nobody asked since. What was left before holds no longer, and somebody else may have
    /// used some of it.
    WasFull {
        at: Timestamp,
    },
    /// It answers nothing until then, whatever is left.
    Refused {
        until: Timestamp,
    },
}

impl Meter {
    /// The forges that said what is left or that refuse now, by the names of their hosts.
    pub fn of_each(tail: &Tail, now: Timestamp) -> Vec<Self> {
        let meters = with_a_say(tail).into_iter().filter_map(|host| {
            let stands = Stands::at(host, tail, now)?;
            let host = host.clone();
            Some(Self { host, stands })
        });
        meters.collect()
    }
}

/// The forges that said what is left or that refused, by the names of their hosts. It is asked for each time the head is
/// drawn, so it does not go through the entries.
fn with_a_say(tail: &Tail) -> Vec<&ForgeHost> {
    let budgets = tail.budgets.iter().map(|it| &it.host);
    each(budgets.chain(tail.refusals.iter().map(|it| &it.host)))
}

/// The forges that the journal knows of, by the names of their hosts.
pub(crate) fn forges(tail: &Tail) -> Vec<&ForgeHost> {
    let asked = tail.entries.iter().filter_map(asked_of);
    each(with_a_say(tail).into_iter().chain(asked))
}

fn each<'a>(hosts: impl Iterator<Item = &'a ForgeHost>) -> Vec<&'a ForgeHost> {
    let mut hosts: Vec<&ForgeHost> = hosts.collect();
    hosts.sort_unstable();
    hosts.dedup();
    hosts
}

/// How much a meter says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Length {
    Whole,
    /// Without how much there is in all, for when several stand next to each other.
    Short,
}

/// A budget is full again an hour after it was begun, so what was left is not true for longer.
const HOLDS_FOR: TimeDelta = TimeDelta::hours(1);

impl Stands {
    /// What the meter says: what matters of it, and the rest of the sentence.
    pub fn says(self, length: Length, clock: Clock) -> (String, String) {
        match self {
            Self::Refused { until } => (
                format!("refused until {}", moment(until, clock)),
                String::new(),
            ),
            Self::WasFull { at } => (format!("was full at {}", moment(at, clock)), String::new()),
            Self::Left { remaining, limit } => {
                let rest = match length {
                    Length::Whole => format!("of {} left", number(limit.into())),
                    Length::Short => "left".to_owned(),
                };
                (number(remaining.into()), rest)
            }
            Self::LeftThen { remaining, at, .. } => (
                number(remaining.into()),
                format!("left at {}", moment(at, clock)),
            ),
        }
    }

    fn at(host: &ForgeHost, tail: &Tail, now: Timestamp) -> Option<Self> {
        let refusal = tail.refusals.iter().find(|it| it.host == *host);
        if let Some(refusal) = refusal.filter(|it| it.until > now) {
            return Some(Self::Refused {
                until: refusal.until,
            });
        }
        let budget = budget_of(host, tail)?;
        let (remaining, limit) = (budget.remaining, budget.limit);
        Some(match FullAgain::of(budget, now) {
            Some(FullAgain::Was(at)) => Self::WasFull { at },
            None if now - budget.said_at > HOLDS_FOR => Self::LeftThen {
                remaining,
                limit,
                at: budget.said_at,
            },
            Some(FullAgain::At(_)) | None => Self::Left { remaining, limit },
        })
    }

    /// How much of the meter is filled, from 0 to 1. Nothing is while the forge refuses.
    pub fn filled(self) -> f32 {
        match self {
            Self::Refused { .. }
            | Self::Left { limit: 0, .. }
            | Self::LeftThen { limit: 0, .. } => 0.,
            Self::WasFull { .. } => 1.,
            #[expect(clippy::cast_precision_loss, reason = "it is drawn")]
            Self::Left { remaining, limit }
            | Self::LeftThen {
                remaining, limit, ..
            } => (remaining as f32 / limit as f32).min(1.),
        }
    }
}

/// When a budget is full again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullAgain {
    At(Timestamp),
    /// The moment is over, and the forge was not asked since.
    Was(Timestamp),
}

impl FullAgain {
    /// `None` when it was over before the forge said so: then the clock of the machine is off, and no moment is to be
    /// trusted.
    fn of(budget: &Budget, now: Timestamp) -> Option<Self> {
        let at = budget.resets_at;
        if at < budget.said_at {
            return None;
        }
        Some(match at > now {
            true => Self::At(at),
            false => Self::Was(at),
        })
    }
}

/// What a forge was asked lately, in all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lately {
    pub since: Since,
    pub calls: usize,
    /// What they cost, when the forge said it of one of them at least.
    pub points: Option<u64>,
    /// Missing when it is not known.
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
            full_again: budget_of(host, tail).and_then(|it| FullAgain::of(it, now)),
        }
    }

    /// The line over what the forge was asked.
    pub fn says(self, clock: Clock) -> String {
        let calls = counted(self.calls, "call", "calls");
        let since = match self.since {
            Since::AnHourAgo => "in the last hour".to_owned(),
            Since::TheOldestEntry(at) => format!("since {}", moment(at, clock)),
        };
        let cost = match self.points {
            Some(1) => ", for 1 point".to_owned(),
            Some(points) => format!(", for {} points", number(points)),
            None => String::new(),
        };
        let full = match self.full_again {
            Some(FullAgain::At(at)) => {
                format!(" The budget is full again at {}.", moment(at, clock))
            }
            Some(FullAgain::Was(at)) => {
                format!(" The budget was full at {}.", moment(at, clock))
            }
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

/// What the line of a question says, as what its words are looked for in.
pub(crate) fn line(entry: &Entry) -> Option<String> {
    match &entry.kind {
        Kind::ForgeAsked {
            question, because, ..
        } => Some(format!("{} {}", what(question), why(*because))),
        _ => None,
    }
}

/// What is known of a question to a forge, each with its name.
pub(crate) fn fields(entry: &Entry, clock: Clock) -> Vec<(&'static str, String)> {
    let Some(asked) = Asked::of(entry, clock) else {
        return Vec::new();
    };
    let mut fields = vec![("Asked", asked.what), ("Because", asked.because.to_owned())];
    match asked.ended {
        Ended::Answered { took, .. } => fields.push(("Took", took)),
        Ended::Not(why) => fields.push(("Answer", why)),
    }
    if let Some(points) = points_of(entry) {
        let (left, limit) = (points.remaining.into(), points.limit.into());
        let cost = match points.cost {
            1 => "1 point".to_owned(),
            cost => format!("{} points", number(cost.into())),
        };
        fields.push(("Cost", cost));
        fields.push(("Left", format!("{} of {}", number(left), number(limit))));
        // With a clock that is off it would be a moment before the question.
        if points.resets_at >= entry.at {
            fields.push(("Full again at", clock.moment(points.resets_at)));
        }
    }
    fields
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

/// `at` without its day while that is today.
fn moment(at: Timestamp, clock: Clock) -> String {
    match clock.zone.days_ago(at, clock.now) {
        0 => short_time(at, clock.zone),
        _ => clock.moment(at),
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
    use komrade_journal_api::{Class, Keeping, Refusal};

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
            class: Class::Traffic,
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
            refusals: vec![],
        }
    }

    fn refusal(forge: &str, until: &str) -> Refusal {
        Refusal {
            host: host(forge),
            until: at(until),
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
    fn a_meter_says_less_next_to_another_one() {
        let says = |stands: Stands, length| {
            let (first, rest) = stands.says(length, clock());
            format!("{first} {rest}")
        };
        let whole = "4\u{a0}944 of 5\u{a0}000 left";
        assert_eq!(says(left(4944), Length::Whole), whole);
        assert_eq!(says(left(4944), Length::Short), "4\u{a0}944 left");
        let refused = Stands::Refused {
            until: at("14:11:00"),
        };
        assert_eq!(says(refused, Length::Short).trim(), "refused until 14:11");
    }

    #[test]
    fn an_open_question_says_what_it_cost_or_why_there_is_no_answer() {
        let of = |outcome| {
            let fields = fields(&asked(GITHUB, "14:00:00", outcome), clock()).into_iter();
            let fields = fields.map(|(label, says)| format!("{label}: {says}"));
            fields.collect::<Vec<_>>()
        };
        let full_again = format!("Full again at: {}", clock().moment(at("14:11:00")));
        let question = [
            "Asked: Titles in 2 repositories",
            "Because: there are new branches",
        ];
        let answer = [
            "Took: 1\u{a0}171 ms",
            "Cost: 1 point",
            "Left: 4\u{a0}944 of 5\u{a0}000",
            &full_again,
        ];
        assert_eq!(of(answered(1, 4944)), [&question[..], &answer[..]].concat());
        let refused = of(AskOutcome::MustWait {
            until: at("14:11:00"),
        });
        assert_eq!(refused[2..], ["Answer: refused until 14:11"]);
    }

    #[test]
    fn a_meter_says_what_is_left_and_not_any_more_once_the_budget_was_full_again() {
        let of = |resets_at| stands(&tail(vec![], vec![budget(GITHUB, 4944, resets_at)]));
        assert_eq!(of("14:02:31"), [(GITHUB.to_owned(), left(4944))]);
        let was_full = Stands::WasFull { at: at("14:02:30") };
        assert_eq!(of("14:02:30"), [(GITHUB.to_owned(), was_full)]);
        let (says, rest) = was_full.says(Length::Whole, clock());
        assert_eq!((&*says, &*rest), ("was full at 14:02", ""));
        let yesterday = at("14:02:30") - TimeDelta::days(1);
        let (says, _) = Stands::WasFull { at: yesterday }.says(Length::Whole, clock());
        assert_eq!(says, format!("was full at {}", clock().moment(yesterday)));
    }

    #[test]
    fn no_moment_is_shown_when_the_budget_was_full_before_the_forge_said_so() {
        // It was said at 13:00.
        let tail = tail(vec![], vec![budget(GITHUB, 4944, "12:59:59")]);
        let lately = Lately::at(&host(GITHUB), &tail, clock().now);
        assert_eq!(lately.says(clock()), "0 calls in the last hour.");

        let late = asked(GITHUB, "14:11:01", answered(1, 4944));
        let fields = fields(&late, clock()).into_iter().map(|(label, _)| label);
        let fields: Vec<&str> = fields.collect();
        assert_eq!(fields, ["Asked", "Because", "Took", "Cost", "Left"]);
    }

    #[test]
    fn with_a_clock_that_is_off_what_is_left_says_after_an_hour_when_it_was_said() {
        // It was said at 13:00.
        let tail = tail(vec![], vec![budget(GITHUB, 4944, "12:59:59")]);
        let says = |now| {
            let meters = Meter::of_each(&tail, now);
            let (first, rest) = meters[0].stands.says(Length::Whole, clock());
            format!("{first} {rest}").replace('\u{a0}', " ")
        };
        assert_eq!(says(at("14:00:00")), "4 944 of 5 000 left");
        assert_eq!(says(at("14:00:01")), "4 944 left at 13:00");
    }

    #[test]
    fn a_forge_that_refuses_says_so_first_whatever_is_left() {
        let refused = |until| Tail {
            refusals: vec![refusal(GITHUB, until)],
            ..tail(vec![], vec![budget(GITHUB, 2500, "14:11:00")])
        };
        let until = at("14:05:00");
        assert_eq!(
            stands(&refused("14:05:00")),
            [(GITHUB.to_owned(), Stands::Refused { until })]
        );
        assert_eq!(
            stands(&refused("14:02:30")),
            [(GITHUB.to_owned(), left(2500))]
        );
    }

    #[test]
    fn each_forge_has_its_own_meter_and_one_that_says_nothing_has_none() {
        let says_nothing = AskOutcome::Answered { points: None };
        let until = at("15:00:00");
        let tail = Tail {
            refusals: vec![refusal("git.acme.org", "15:00:00")],
            ..tail(
                vec![asked("codeberg.org", "13:58:00", says_nothing)],
                vec![budget(GITHUB, 4944, "14:11:00")],
            )
        };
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
        assert_eq!(Stands::WasFull { at: until }.filled(), 1.);
    }

    #[test]
    fn the_last_hour_has_what_this_forge_was_asked_and_what_it_cost() {
        let says = |entries, budgets| {
            let lately = Lately::at(&host(GITHUB), &tail(entries, budgets), clock().now);
            lately.says(clock())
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
            "0 calls in the last hour. The budget was full at 13:11."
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
