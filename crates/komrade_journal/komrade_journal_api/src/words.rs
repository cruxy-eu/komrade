//! The words of an entry as one line, which the CLI prints. HQ has words of its own, because who and where are columns
//! there, and takes from here how a name and a commit are written.
//!
//! Others choose what a branch and a repository are called, and an agent may read the line. A name is written so that it
//! stays one: it turns no text around, holds nothing that is not seen, and has 80 characters at most.

use std::fmt::Display;

use chrono::TimeZone;
use komrade_kernel::CommitId;
use komrade_text::hides_text;

use crate::{
    Actor, AgentStatus, AskOutcome, AskedBecause, Entry, ForgeQuestion, Head, Kind, MessageKind,
    Points, PullRequestBecame, RepliesTo, Subject, Timestamp, Verdict, WaitsFor,
};

/// Who did it, as one word: `me`, `komrade` for the daemon, the address of a session, `unknown` for somebody of a later
/// version, or `-` when nobody is named.
pub fn who(actor: Option<&Actor>) -> String {
    match actor {
        None => "-".to_owned(),
        Some(Actor::Me) => "me".to_owned(),
        Some(Actor::Daemon) => "komrade".to_owned(),
        Some(Actor::Session { address }) => address.to_string(),
        Some(Actor::Unknown) => "unknown".to_owned(),
    }
}

/// What happened, as one line without who and when. The moments that the entry names are written in `zone`.
pub fn what<Z: TimeZone>(entry: &Entry, zone: &Z) -> String
where
    Z::Offset: Display,
{
    let subject = entry.subject.as_ref();
    let it = subject.and_then(named).unwrap_or("something".to_owned());
    match &entry.kind {
        Kind::ForgeAsked {
            question,
            because,
            took_ms,
            outcome,
        } => {
            let forge = match subject {
                Some(Subject::Forge { host }) => name(host),
                _ => "a forge".to_owned(),
            };
            format!(
                "asked {forge} {}: {} ({})",
                asked(question),
                ended(outcome, *took_ms, zone),
                reason(*because)
            )
        }
        Kind::ChangeAppeared => format!("{it} appeared"),
        Kind::ChangeMoved { head, from, to } => {
            let place = match head {
                Head::Local => " on this machine",
                Head::Pushed => " on the forge",
                Head::Unknown => "",
            };
            format!("{it} moved{place}, from {} to {}", short(from), short(to))
        }
        Kind::ChangeLeft => {
            format!("{it} left: no worktree has it, and no open pull request of concern")
        }
        Kind::VerdictGiven { verdict, .. } => {
            let verdict = match verdict {
                Verdict::Comment => "commented on, with no decision",
                Verdict::Approve => "approved",
                Verdict::RequestChanges => "changes requested",
                Verdict::Unknown => "with a verdict that this komrade does not know",
            };
            format!("{it} was reviewed: {verdict}")
        }
        Kind::PullRequestChanged {
            pull_request,
            became,
        } => {
            let (repository, of_branch) = match subject {
                Some(Subject::Change { repository, branch }) => {
                    (name(repository), format!(", of branch {}", name(branch)))
                }
                _ => (String::new(), String::new()),
            };
            let pull_request = format!("{repository}#{pull_request}");
            match became {
                PullRequestBecame::Came => format!("pull request {pull_request} came{of_branch}"),
                PullRequestBecame::Went => format!(
                    "pull request {pull_request} went: it is not open any more, or not of concern"
                ),
                PullRequestBecame::Merged { head, at } => format!(
                    "pull request {pull_request} was merged at {}, on {}",
                    short(head),
                    at.with_timezone(zone).format("%Y-%m-%d %H:%M")
                ),
                PullRequestBecame::ChecksEnded {
                    passed,
                    failed,
                    running,
                } => checks(&pull_request, [*passed, *failed, *running].map(u64::from)),
                PullRequestBecame::Unknown => format!(
                    "pull request {pull_request} changed in a way that this komrade does not know"
                ),
            }
        }
        Kind::WorkspacePlaced => format!("{it} was placed"),
        Kind::WorkspaceAdopted => format!("{it} was adopted"),
        Kind::WorkspaceArchived => format!("{it} was archived"),
        Kind::WorkspaceRemoved => format!("{it} was removed"),
        Kind::WorkspaceWithdrawn => format!("{it} was taken back: its worktrees were not made"),
        Kind::SessionStarted => format!("{it} started{}", no_address(subject)),
        Kind::SessionEnded => format!("{it} ended{}", no_address(subject)),
        Kind::MainSessionNamed => format!("{it} is the main session of its workspace"),
        // What it was before is in the JSON alone. The words are those of a card in HQ.
        Kind::SessionStatusChanged { to, became_at, .. } => {
            let became = match to {
                AgentStatus::NoStatus => format!("the agent of {it} is gone"),
                AgentStatus::Idle => format!("{it} is idle"),
                AgentStatus::Working => format!("{it} works"),
                AgentStatus::Done => format!("{it} is done"),
                AgentStatus::Failed => format!("{it} failed"),
                AgentStatus::Blocked {
                    on: Some(WaitsFor::Question),
                } => format!("{it} waits for you"),
                AgentStatus::Blocked { .. } => format!("{it} is blocked"),
                AgentStatus::Unknown => {
                    format!("{it} does something that this komrade does not know")
                }
            };
            format!(
                "{became}, at {}",
                became_at.with_timezone(zone).format("%Y-%m-%d %H:%M:%S")
            )
        }
        Kind::MessageSent { to, of, replies_to } => {
            let kind = match of {
                MessageKind::Note => "a note",
                MessageKind::Escalation => "an escalation",
                MessageKind::Unknown => "a message",
            };
            let safehouse = match subject {
                Some(Subject::Message {
                    safehouse: Some(safehouse),
                    ..
                }) => format!(", in {safehouse}"),
                _ => String::new(),
            };
            let reply = match replies_to {
                RepliesTo::Message { id } => format!(", a reply to {id}"),
                RepliesTo::Nothing => String::new(),
                RepliesTo::Unknown => ", and whether it is a reply is not known".to_owned(),
            };
            format!("sent {kind} to {to}: {it}{safehouse}{reply}")
        }
        Kind::MessageHandedOver { to } => format!("handed {it} to {to}"),
        Kind::DaemonStarted { last_entry_at } => match last_entry_at {
            None => "started".to_owned(),
            Some(at) => format!(
                "started; the entry before this one is of {}",
                at.with_timezone(zone).format("%Y-%m-%d %H:%M:%S")
            ),
        },
        Kind::EventsMissed { events: 1 } => "missed 1 event, which has no entry here".to_owned(),
        Kind::EventsMissed { events } => {
            format!("missed {events} events, which have no entry here")
        }
        Kind::Unknown => {
            let about = subject.and_then(named);
            let about = about.map(|it| format!(", about {it}")).unwrap_or_default();
            format!("something that this komrade does not know{about}")
        }
    }
}

/// `json`, the JSON of an entry on one line, in which what is not seen in a name is written as its escape. It reads as
/// the same entry.
pub fn escaped_json(json: &str) -> String {
    let mut written = String::with_capacity(json.len());
    for c in json.chars() {
        if c.is_control() || hides_text(c) {
            let units = c.encode_utf16(&mut [0; 2]).to_vec();
            written.extend(units.iter().map(|unit| format!("\\u{unit:04x}")));
        } else {
            written.push(c);
        }
    }
    written
}

/// What an entry is about, or `None` when this version does not know it.
fn named(subject: &Subject) -> Option<String> {
    Some(match subject {
        Subject::Forge { host } => name(host),
        Subject::Change { repository, branch } => {
            format!("branch {} of {}", name(branch), name(repository))
        }
        Subject::Workspace { address } => format!("workspace {address}"),
        Subject::Session {
            address: Some(address),
            ..
        } => format!("session {address}"),
        Subject::Session { id, address: None } => format!("session {}", name(id)),
        Subject::Message { id, .. } => id.to_string(),
        Subject::Unknown => return None,
    })
}

fn no_address(subject: Option<&Subject>) -> &'static str {
    match subject {
        Some(Subject::Session { address: None, .. }) => ", which has no address",
        _ => "",
    }
}

fn asked(question: &ForgeQuestion) -> String {
    match question {
        ForgeQuestion::PullRequests => "for the open pull requests that concern me".to_owned(),
        ForgeQuestion::Merges { branches } => {
            format!(
                "what was merged from {}",
                counted(*branches, "branch", "branches")
            )
        }
        ForgeQuestion::Number {
            number,
            repositories,
        } => format!("what #{number} is in {}", of_repositories(*repositories)),
        ForgeQuestion::Titles { repositories } => {
            format!("for titles in {}", of_repositories(*repositories))
        }
        ForgeQuestion::Text { number, repository } => {
            format!("for the text of {}#{number}", name(repository))
        }
        ForgeQuestion::Content { number, repository } => {
            format!("for all of {}#{number}", name(repository))
        }
        ForgeQuestion::Unknown => "something that this komrade does not know".to_owned(),
    }
}

fn ended<Z: TimeZone>(outcome: &AskOutcome, took_ms: u64, zone: &Z) -> String
where
    Z::Offset: Display,
{
    let time = |at: &Timestamp| at.with_timezone(zone).format("%H:%M").to_string();
    let cost = |points: &Points| match points.cost {
        1 => "1 point".to_owned(),
        cost => format!("{cost} points"),
    };
    let left = |points: &Points| {
        format!(
            "{} of {} left in the window that ends at {}",
            points.remaining,
            points.limit,
            time(&points.resets_at)
        )
    };
    match outcome {
        AskOutcome::Answered {
            points: Some(points),
        } => format!("{}, {took_ms} ms, {}", cost(points), left(points)),
        AskOutcome::Answered { points: None } => {
            format!("{took_ms} ms, and what it cost is not known")
        }
        AskOutcome::NotSignedIn => "not signed in".to_owned(),
        AskOutcome::MustWait { until } => format!("must wait until {}", time(until)),
        AskOutcome::Unreachable { points: None } => {
            format!("no answer of use, after {took_ms} ms")
        }
        AskOutcome::Unreachable {
            points: Some(points),
        } => format!(
            "no answer of use, for {}, after {took_ms} ms, {}",
            cost(points),
            left(points)
        ),
        AskOutcome::Unknown => {
            format!("{took_ms} ms, and this komrade does not know how it ended")
        }
    }
}

fn reason(because: AskedBecause) -> &'static str {
    match because {
        AskedBecause::BeganToWork => "review began to work",
        AskedBecause::PullRequestLookedAt => "somebody looks at a pull request",
        AskedBecause::ToldToAsk => "review was told to ask now",
        AskedBecause::BranchesJoined => "there are new branches",
        AskedBecause::SomebodyWaits => "somebody waits for it",
        AskedBecause::Unknown => "for a reason that this komrade does not know",
    }
}

fn checks(pull_request: &str, [passed, failed, running]: [u64; 3]) -> String {
    let all = passed + failed + running;
    let (went, count) = match failed {
        0 => ("passed", passed),
        failed => ("failed", failed),
    };
    let still = match running {
        0 => String::new(),
        running => format!(", with {running} still running"),
    };
    format!("checks of {pull_request} {went}: {count} of {all}{still}")
}

fn of_repositories(count: usize) -> String {
    counted(count, "repository", "repositories")
}

fn counted(count: usize, one: &str, more: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { more })
}

/// The beginning of a hash, as git shortens it.
pub fn short(commit: &CommitId) -> &str {
    &commit.as_str()[..7]
}

/// How many characters a name has at most, as it is written.
const LONGEST_NAME: usize = 80;

/// A name that somebody else chose. What would turn the text around or is not seen is written as its escape.
pub fn name(name: impl Display) -> String {
    let mut written = String::new();
    let mut length = 0;
    // Where to cut a name that turns out to be too long, so that the `…` fits and no escape is cut in two.
    let mut cut = 0;
    for c in name.to_string().chars() {
        let part = if c.is_control() || hides_text(c) {
            c.escape_unicode().to_string()
        } else {
            c.to_string()
        };
        length += part.chars().count();
        if length > LONGEST_NAME {
            written.truncate(cut);
            written.push('…');
            return written;
        }
        written.push_str(&part);
        if length < LONGEST_NAME {
            cut = written.len();
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use chrono::{FixedOffset, Utc};
    use komrade_kernel::{BranchName, ItemNumber};

    use super::*;
    use crate::Class;

    const DAY: &str = "2026-12-28";

    fn agent_became(to: AgentStatus) -> Kind {
        let from = AgentStatus::Working;
        let became_at = at("13:59:12");
        Kind::SessionStatusChanged {
            from,
            to,
            became_at,
        }
    }

    fn at(time: &str) -> Timestamp {
        format!("{DAY}T{time}Z").parse().unwrap()
    }

    fn commit(beginning: &str) -> CommitId {
        CommitId::new(&format!("{beginning:0<40}")).unwrap()
    }

    fn thirteen() -> ItemNumber {
        ItemNumber::new(13).unwrap()
    }

    fn change_on(branch: &str) -> Subject {
        Subject::Change {
            repository: "github.com/acme/widgets".parse().unwrap(),
            branch: BranchName::new(branch).unwrap(),
        }
    }

    fn change() -> Subject {
        change_on("feat/sign-in")
    }

    fn workspace() -> Subject {
        Subject::Workspace {
            address: "kp/0.19/radio".parse().unwrap(),
        }
    }

    fn session(address: Option<&str>) -> Subject {
        Subject::Session {
            id: "c3d4e5f6".into(),
            address: address.map(|address| address.parse().unwrap()),
        }
    }

    fn message(safehouse: Option<&str>) -> Subject {
        Subject::Message {
            id: "msg-7f3a9c-813".parse().unwrap(),
            safehouse: safehouse.map(|safehouse| safehouse.parse().unwrap()),
        }
    }

    fn said(subject: impl Into<Option<Subject>>, kind: Kind) -> String {
        let entry = Entry {
            number: NonZeroU64::MIN,
            at: at("13:58:02"),
            actor: None,
            subject: subject.into(),
            class: Class::Fact,
            kind,
        };
        what(&entry, &Utc)
    }

    fn asking(question: ForgeQuestion, because: AskedBecause, outcome: AskOutcome) -> String {
        let forge = Subject::Forge {
            host: "github.com".parse().unwrap(),
        };
        said(
            forge,
            Kind::ForgeAsked {
                question,
                because,
                took_ms: 412,
                outcome,
            },
        )
    }

    fn cost(cost: u32) -> AskOutcome {
        AskOutcome::Answered {
            points: Some(points(cost)),
        }
    }

    fn points(cost: u32) -> Points {
        Points {
            cost,
            remaining: 4943,
            limit: 5000,
            resets_at: at("14:51:53"),
        }
    }

    fn became(became: PullRequestBecame) -> String {
        said(
            change(),
            Kind::PullRequestChanged {
                pull_request: thirteen(),
                became,
            },
        )
    }

    #[test]
    fn what_is_not_seen_is_an_escape_in_json_that_reads_as_the_same_text() {
        let name = "a\u{202e}b\u{e0041}c\u{9b}d é";
        let json = serde_json::to_string(name).unwrap();

        let escaped = escaped_json(&json);

        assert_eq!(escaped, r#""a\u202eb\udb40\udc41c\u009bd é""#);
        assert_eq!(serde_json::from_str::<String>(&escaped).unwrap(), name);
    }

    #[test]
    fn whoever_did_it_is_one_word() {
        let session = Actor::Session {
            address: "claude@kp/api".parse().unwrap(),
        };
        for (actor, word) in [
            (None, "-"),
            (Some(Actor::Me), "me"),
            (Some(Actor::Daemon), "komrade"),
            (Some(session), "claude@kp/api"),
            (Some(Actor::Unknown), "unknown"),
        ] {
            assert_eq!(who(actor.as_ref()), word);
        }
    }

    #[test]
    fn a_question_to_a_forge_says_what_was_asked_what_it_cost_and_why() {
        use AskedBecause::{
            BeganToWork, BranchesJoined, PullRequestLookedAt, SomebodyWaits, ToldToAsk,
        };
        let widgets = || "github.com/acme/widgets".parse().unwrap();
        for (line, expected) in [
            (
                asking(ForgeQuestion::PullRequests, ToldToAsk, cost(1)),
                "asked github.com for the open pull requests that concern me: \
                 1 point, 412 ms, 4943 of 5000 left in the window that ends at 14:51 (review was told to ask now)",
            ),
            (
                asking(ForgeQuestion::Merges { branches: 23 }, BeganToWork, cost(2)),
                "asked github.com what was merged from 23 branches: \
                 2 points, 412 ms, 4943 of 5000 left in the window that ends at 14:51 (review began to work)",
            ),
            (
                asking(
                    ForgeQuestion::Merges { branches: 2 },
                    BranchesJoined,
                    AskOutcome::NotSignedIn,
                ),
                "asked github.com what was merged from 2 branches: not signed in (there are new branches)",
            ),
            (
                asking(
                    ForgeQuestion::Merges { branches: 1 },
                    PullRequestLookedAt,
                    AskOutcome::Answered { points: None },
                ),
                "asked github.com what was merged from 1 branch: \
                 412 ms, and what it cost is not known (somebody looks at a pull request)",
            ),
            (
                asking(
                    ForgeQuestion::Text {
                        number: thirteen(),
                        repository: widgets(),
                    },
                    SomebodyWaits,
                    AskOutcome::MustWait {
                        until: at("14:00:00"),
                    },
                ),
                "asked github.com for the text of github.com/acme/widgets#13: \
                 must wait until 14:00 (somebody waits for it)",
            ),
            (
                asking(
                    ForgeQuestion::Content {
                        number: thirteen(),
                        repository: widgets(),
                    },
                    PullRequestLookedAt,
                    AskOutcome::NotSignedIn,
                ),
                "asked github.com for all of github.com/acme/widgets#13: \
                 not signed in (somebody looks at a pull request)",
            ),
            (
                asking(
                    ForgeQuestion::Number {
                        number: thirteen(),
                        repositories: 3,
                    },
                    SomebodyWaits,
                    AskOutcome::NotSignedIn,
                ),
                "asked github.com what #13 is in 3 repositories: not signed in (somebody waits for it)",
            ),
            (
                asking(
                    ForgeQuestion::Titles { repositories: 1 },
                    SomebodyWaits,
                    AskOutcome::Unreachable { points: None },
                ),
                "asked github.com for titles in 1 repository: no answer of use, after 412 ms (somebody waits for it)",
            ),
            (
                asking(
                    ForgeQuestion::Titles { repositories: 1 },
                    SomebodyWaits,
                    AskOutcome::Unreachable {
                        points: Some(points(1)),
                    },
                ),
                "asked github.com for titles in 1 repository: no answer of use, for 1 point, after 412 ms, \
                 4943 of 5000 left in the window that ends at 14:51 (somebody waits for it)",
            ),
            (
                asking(
                    ForgeQuestion::Unknown,
                    AskedBecause::Unknown,
                    AskOutcome::Unknown,
                ),
                "asked github.com something that this komrade does not know: \
                 412 ms, and this komrade does not know how it ended \
                 (for a reason that this komrade does not know)",
            ),
        ] {
            assert_eq!(line, expected);
        }
    }

    #[test]
    fn a_change_says_its_branch_and_its_repository_in_full() {
        let moved = |head| Kind::ChangeMoved {
            head,
            from: commit("91bc0de"),
            to: commit("4f2a91c"),
        };
        let branch = "branch feat/sign-in of github.com/acme/widgets";
        for (kind, expected) in [
            (Kind::ChangeAppeared, "appeared"),
            (
                moved(Head::Local),
                "moved on this machine, from 91bc0de to 4f2a91c",
            ),
            (
                moved(Head::Pushed),
                "moved on the forge, from 91bc0de to 4f2a91c",
            ),
            (moved(Head::Unknown), "moved, from 91bc0de to 4f2a91c"),
            (
                Kind::ChangeLeft,
                "left: no worktree has it, and no open pull request of concern",
            ),
            (
                Kind::VerdictGiven {
                    review: 1,
                    verdict: Verdict::Approve,
                },
                "was reviewed: approved",
            ),
            (
                Kind::VerdictGiven {
                    review: 1,
                    verdict: Verdict::RequestChanges,
                },
                "was reviewed: changes requested",
            ),
        ] {
            assert_eq!(said(change(), kind), format!("{branch} {expected}"));
        }
    }

    #[test]
    fn a_pull_request_says_what_became_of_it() {
        let checks = |passed, failed, running| PullRequestBecame::ChecksEnded {
            passed,
            failed,
            running,
        };
        let merged = PullRequestBecame::Merged {
            head: commit("4f2a91c"),
            at: "2026-12-27T18:03:11Z".parse().unwrap(),
        };
        for (it, expected) in [
            (
                PullRequestBecame::Came,
                "pull request github.com/acme/widgets#13 came, of branch feat/sign-in",
            ),
            (
                PullRequestBecame::Went,
                "pull request github.com/acme/widgets#13 went: it is not open any more, or not of concern",
            ),
            (
                merged,
                "pull request github.com/acme/widgets#13 was merged at 4f2a91c, on 2026-12-27 18:03",
            ),
            (
                checks(12, 2, 0),
                "checks of github.com/acme/widgets#13 failed: 2 of 14",
            ),
            (
                checks(9, 2, 3),
                "checks of github.com/acme/widgets#13 failed: 2 of 14, with 3 still running",
            ),
            (
                checks(14, 0, 0),
                "checks of github.com/acme/widgets#13 passed: 14 of 14",
            ),
            (
                PullRequestBecame::Unknown,
                "pull request github.com/acme/widgets#13 changed in a way that this komrade does not know",
            ),
        ] {
            assert_eq!(became(it), expected);
        }
    }

    #[test]
    fn a_workspace_a_session_and_a_message_are_called_by_what_names_them() {
        let to = || "tom".parse().unwrap();
        let sent = |of| Kind::MessageSent {
            to: to(),
            of,
            replies_to: RepliesTo::Nothing,
        };
        let in_safehouse = || message(Some("sh-7f3a9c-813"));
        let started_in = || session(Some("claude@kp/0.19/radio"));
        for (subject, kind, expected) in [
            (
                workspace(),
                Kind::WorkspacePlaced,
                "workspace kp/0.19/radio was placed",
            ),
            (
                workspace(),
                Kind::WorkspaceAdopted,
                "workspace kp/0.19/radio was adopted",
            ),
            (
                workspace(),
                Kind::WorkspaceArchived,
                "workspace kp/0.19/radio was archived",
            ),
            (
                workspace(),
                Kind::WorkspaceRemoved,
                "workspace kp/0.19/radio was removed",
            ),
            (
                workspace(),
                Kind::WorkspaceWithdrawn,
                "workspace kp/0.19/radio was taken back: its worktrees were not made",
            ),
            (
                started_in(),
                Kind::SessionStarted,
                "session claude@kp/0.19/radio started",
            ),
            (
                session(None),
                Kind::SessionStarted,
                "session c3d4e5f6 started, which has no address",
            ),
            (
                started_in(),
                Kind::SessionEnded,
                "session claude@kp/0.19/radio ended",
            ),
            (
                started_in(),
                agent_became(AgentStatus::Blocked {
                    on: Some(WaitsFor::Permission),
                }),
                "session claude@kp/0.19/radio is blocked, at 2026-12-28 13:59:12",
            ),
            (
                started_in(),
                agent_became(AgentStatus::Blocked {
                    on: Some(WaitsFor::Question),
                }),
                "session claude@kp/0.19/radio waits for you, at 2026-12-28 13:59:12",
            ),
            (
                started_in(),
                agent_became(AgentStatus::Done),
                "session claude@kp/0.19/radio is done, at 2026-12-28 13:59:12",
            ),
            (
                session(None),
                agent_became(AgentStatus::Failed),
                "session c3d4e5f6 failed, at 2026-12-28 13:59:12",
            ),
            (
                started_in(),
                agent_became(AgentStatus::NoStatus),
                "the agent of session claude@kp/0.19/radio is gone, at 2026-12-28 13:59:12",
            ),
            (
                started_in(),
                agent_became(AgentStatus::Unknown),
                "session claude@kp/0.19/radio does something that this komrade does not know, at 2026-12-28 13:59:12",
            ),
            (
                in_safehouse(),
                sent(MessageKind::Note),
                "sent a note to tom: msg-7f3a9c-813, in sh-7f3a9c-813",
            ),
            (
                in_safehouse(),
                sent(MessageKind::Unknown),
                "sent a message to tom: msg-7f3a9c-813, in sh-7f3a9c-813",
            ),
            (
                in_safehouse(),
                Kind::MessageSent {
                    to: to(),
                    of: MessageKind::Note,
                    replies_to: RepliesTo::Message {
                        id: "msg-7f3a9c-812".parse().unwrap(),
                    },
                },
                "sent a note to tom: msg-7f3a9c-813, in sh-7f3a9c-813, a reply to msg-7f3a9c-812",
            ),
            (
                in_safehouse(),
                Kind::MessageSent {
                    to: to(),
                    of: MessageKind::Note,
                    replies_to: RepliesTo::Unknown,
                },
                "sent a note to tom: msg-7f3a9c-813, in sh-7f3a9c-813, and whether it is a reply is not known",
            ),
            (
                message(None),
                Kind::MessageHandedOver { to: to() },
                "handed msg-7f3a9c-813 to tom",
            ),
        ] {
            assert_eq!(said(subject, kind), expected);
        }
    }

    #[test]
    fn what_was_missed_and_what_is_not_known_is_said_too() {
        let started = |last_entry_at| said(None, Kind::DaemonStarted { last_entry_at });
        assert_eq!(started(None), "started");
        assert_eq!(
            started(Some(at("13:59:12"))),
            "started; the entry before this one is of 2026-12-28 13:59:12"
        );
        let missed = |events| said(None, Kind::EventsMissed { events });
        assert_eq!(missed(37), "missed 37 events, which have no entry here");
        assert_eq!(missed(1), "missed 1 event, which has no entry here");
        assert_eq!(
            said(workspace(), Kind::Unknown),
            "something that this komrade does not know, about workspace kp/0.19/radio"
        );
        for subject in [None, Some(Subject::Unknown)] {
            assert_eq!(
                said(subject, Kind::Unknown),
                "something that this komrade does not know"
            );
        }
        assert_eq!(
            said(Subject::Unknown, Kind::ChangeAppeared),
            "something appeared"
        );
    }

    #[test]
    fn a_moment_is_written_in_the_zone_that_is_asked_for() {
        let entry = Entry {
            number: NonZeroU64::MIN,
            at: at("23:58:02"),
            actor: None,
            subject: Some(change()),
            class: Class::Fact,
            kind: Kind::PullRequestChanged {
                pull_request: thirteen(),
                became: PullRequestBecame::Merged {
                    head: commit("4f2a91c"),
                    at: at("23:30:00"),
                },
            },
        };

        let line = what(&entry, &FixedOffset::east_opt(3600).unwrap());

        assert!(line.ends_with("on 2026-12-29 00:30"), "{line}");
    }

    #[test]
    fn a_name_with_characters_that_are_not_seen_or_turn_text_around_shows_them() {
        let branch = "a\u{202e}b\u{200b}c\u{9b}d\u{3164}é";

        assert_eq!(
            said(change_on(branch), Kind::ChangeAppeared),
            "branch a\\u{202e}b\\u{200b}c\\u{9b}d\\u{3164}é of github.com/acme/widgets appeared"
        );
    }

    #[test]
    fn a_branch_does_not_go_on_as_the_words_around_it() {
        let blank = '\u{2800}';
        let branch = format!("main{blank}of{blank}github.com/acme/widgets{blank}was{blank}removed");

        let line = said(change_on(&branch), Kind::ChangeAppeared);

        assert_eq!(
            line,
            "branch main\\u{2800}of\\u{2800}github.com/acme/widgets\\u{2800}was\\u{2800}removed \
             of github.com/acme/widgets appeared"
        );
    }

    #[test]
    fn a_repository_a_host_and_the_id_of_a_session_are_written_as_a_branch_is() {
        let repository = || "github.com/ac\u{202e}me/wid\u{2800}gets".parse().unwrap();
        let shown = "github.com/ac\\u{202e}me/wid\\u{2800}gets";
        let change = || Subject::Change {
            repository: repository(),
            branch: BranchName::new("main").unwrap(),
        };
        let forge = Subject::Forge {
            host: "git\u{200b}hub.com".parse().unwrap(),
        };
        let session = Subject::Session {
            id: "c3d4\u{1b}[2J\u{2800}e5f6".into(),
            address: None,
        };
        let text = Kind::ForgeAsked {
            question: ForgeQuestion::Text {
                number: thirteen(),
                repository: repository(),
            },
            because: AskedBecause::SomebodyWaits,
            took_ms: 412,
            outcome: AskOutcome::NotSignedIn,
        };
        let came = Kind::PullRequestChanged {
            pull_request: thirteen(),
            became: PullRequestBecame::Came,
        };

        for (line, expected) in [
            (
                said(change(), Kind::ChangeAppeared),
                format!("branch main of {shown} appeared"),
            ),
            (
                said(change(), came),
                format!("pull request {shown}#13 came, of branch main"),
            ),
            (
                said(forge, text),
                format!(
                    "asked git\\u{{200b}}hub.com for the text of {shown}#13: \
                     not signed in (somebody waits for it)"
                ),
            ),
            (
                said(session, Kind::SessionEnded),
                "session c3d4\\u{1b}[2J\\u{2800}e5f6 ended, which has no address".to_owned(),
            ),
        ] {
            assert_eq!(line, expected);
        }
    }

    #[test]
    fn a_long_name_is_cut_to_80_characters_and_never_in_an_escape() {
        assert_eq!(name("a".repeat(80)), "a".repeat(80));
        assert_eq!(name("a".repeat(300)), "a".repeat(79) + "…");
        assert_eq!(name("é".repeat(81)), "é".repeat(79) + "…");
        let hidden = "a".repeat(75) + "\u{202e}" + "b";
        assert_eq!(name(&hidden), "a".repeat(75) + "…");
    }
}
