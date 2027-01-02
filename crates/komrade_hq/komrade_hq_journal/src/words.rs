//! What the window says of the journal, in words.
//!
//! The CLI writes an entry as one line, with `komrade_journal_api::words`. Here who did it and where have columns of their
//! own, so what happened is said without either.

use komrade_hq_shell::{Clock, Connection, Timestamp, Zone, words};
use komrade_journal_api::words::{name, short};
use komrade_journal_api::{
    Actor, AgentStatus, Entry, Head, Keeping, Kind, MessageKind, PullRequestBecame, RepliesTo,
    Subject, Verdict, WaitsFor,
};
use komrade_kernel::{Address, WorkspaceAddress};

use crate::conversation::Begins;
use crate::filter::{Choice, Column, Filter, Shown, Topic, Within};
use crate::forge;
use crate::lines::Line;
use crate::state::{Kept, Older, OpenView};
use crate::ways::Way;

/// What a picture says of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Done,
    Failed,
    /// An agent waits for my answer.
    Waits,
    Blocked,
    Session,
    Message,
    Workspace,
    Branch,
    PullRequest,
    Merged,
    Review,
    Forge,
    Daemon,
    Unknown,
}

/// What happened, as its row says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Says {
    pub sign: Sign,
    pub what: String,
    /// The branch that it is about.
    pub branch: Option<String>,
    /// The pull request that it is about: `#108`.
    pub pull_request: Option<String>,
}

/// Who did it, as a row says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    Me,
    Named(String),
    NotSaid,
}

/// Where it happened: `gadgets/` and `store`, a workspace, or the repository of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub within: String,
    pub name: String,
}

/// One field of an entry that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub label: &'static str,
    pub says: String,
    pub is: Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    Words,
    /// A name or an ID, which is written as code is.
    Name,
}

pub fn who(actor: Option<&Actor>) -> Who {
    match actor {
        None => Who::NotSaid,
        Some(Actor::Me) => Who::Me,
        Some(Actor::Daemon) => Who::Named("komrade".to_owned()),
        Some(Actor::Session { address }) => Who::Named(address.session.to_string()),
        Some(Actor::Unknown) => Who::Named("unknown".to_owned()),
    }
}

/// The word for who did it in a line: `You`, a name, or `–`.
pub fn who_in_a_row(who: &Who) -> &str {
    match who {
        Who::Me => "You",
        Who::Named(name) => name,
        Who::NotSaid => "–",
    }
}

/// The workspace that an entry is about. That of a message is the one of its sender, or of its recipient when the sender
/// has none.
pub fn workspace_of(entry: &Entry) -> Option<&WorkspaceAddress> {
    match entry.subject.as_ref()? {
        Subject::Workspace { address } => Some(address),
        Subject::Session { address, .. } => address.as_ref().map(|it| &it.workspace),
        Subject::Message { .. } => match (&entry.actor, &entry.kind) {
            (Some(Actor::Session { address }), _) => Some(&address.workspace),
            (_, Kind::MessageSent { to, .. } | Kind::MessageHandedOver { to }) => match to {
                Address::Name { .. } => None,
                Address::Workspace { workspace } | Address::Session { workspace, .. } => {
                    Some(workspace)
                }
            },
            _ => None,
        },
        Subject::Forge { .. } | Subject::Change { .. } | Subject::Unknown => None,
    }
}

pub fn place(entry: &Entry) -> Option<Place> {
    let (within, called) = match (workspace_of(entry), &entry.subject) {
        (Some(workspace), _) => {
            let folders = workspace.folders.iter().map(ToString::to_string);
            let within: Vec<String> = [workspace.project.to_string()]
                .into_iter()
                .chain(folders)
                .collect();
            (within.join("/"), workspace.name.to_string())
        }
        (None, Some(Subject::Change { repository, .. })) => {
            (name(repository.owner()), name(repository.name()))
        }
        (None, _) => return None,
    };
    Some(Place {
        within: format!("{within}/"),
        name: called,
    })
}

pub fn says(entry: &Entry, clock: Clock) -> Says {
    said(entry, &|at| clock.moment(at))
}

/// What the row of an entry says, as what its words are looked for in. No moment is in it, because those are written by a
/// clock.
pub(crate) fn line(entry: &Entry) -> String {
    let says = said(entry, &|_| String::new());
    let who = match who(entry.actor.as_ref()) {
        Who::NotSaid => None,
        who => Some(who_in_a_row(&who).to_owned()),
    };
    let place = place(entry).map(|it| it.within + &it.name);
    let parts = [who, Some(says.what), says.branch, says.pull_request, place];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

fn said(entry: &Entry, moment: &dyn Fn(Timestamp) -> String) -> Says {
    let branch = match &entry.subject {
        Some(Subject::Change { branch, .. }) => Some(name(branch)),
        _ => None,
    };
    let of_a_branch = |what: &str| Says {
        sign: Sign::Branch,
        what: what.to_owned(),
        branch: branch.clone(),
        pull_request: None,
    };
    let plain = |sign: Sign, what: String| Says {
        sign,
        what,
        branch: None,
        pull_request: None,
    };
    // Nobody is named in its own column, so the sentence is about what it happened to.
    let done = |sign: Sign, by_somebody: String, by_nobody: String| {
        let what = match entry.actor {
            Some(_) => by_somebody,
            None => by_nobody,
        };
        plain(sign, what)
    };
    let on_the_workspace = |did: &str, was: &str| {
        let by_somebody = format!("{did} the workspace");
        done(Sign::Workspace, by_somebody, format!("Workspace was {was}"))
    };
    let session = session_of(entry);
    match &entry.kind {
        Kind::ForgeAsked { .. } => {
            let forge = match &entry.subject {
                Some(Subject::Forge { host }) => name(host),
                _ => "a forge".to_owned(),
            };
            plain(Sign::Forge, format!("Asked {forge}"))
        }
        Kind::ChangeAppeared => of_a_branch("Branch appeared"),
        Kind::ChangeMoved { head, .. } => of_a_branch(match head {
            Head::Local => "Branch moved on this machine",
            Head::Pushed => "Branch moved on the forge",
            Head::Unknown => "Branch moved",
        }),
        Kind::ChangeLeft => of_a_branch("Branch left"),
        Kind::VerdictGiven { verdict, .. } => Says {
            sign: Sign::Review,
            ..of_a_branch(match verdict {
                Verdict::Comment => "Commented on the change",
                Verdict::Approve => "Approved the change",
                Verdict::RequestChanges => "Requested changes",
                Verdict::Unknown => "Reviewed the change",
            })
        },
        Kind::PullRequestChanged {
            pull_request,
            became,
        } => {
            let (sign, what) = pull_request_became(became);
            Says {
                pull_request: Some(format!("#{pull_request}")),
                ..plain(sign, what)
            }
        }
        Kind::WorkspacePlaced => on_the_workspace("Placed", "placed"),
        Kind::WorkspaceAdopted => on_the_workspace("Adopted", "adopted"),
        Kind::WorkspaceArchived => on_the_workspace("Archived", "archived"),
        Kind::WorkspaceRemoved => on_the_workspace("Removed", "removed"),
        Kind::WorkspaceWithdrawn => on_the_workspace("Took back", "taken back"),
        Kind::SessionStarted => done(
            Sign::Session,
            format!("Started {session}"),
            format!("{} started", upper(&session)),
        ),
        Kind::SessionEnded => done(
            Sign::Session,
            format!("Ended {session}"),
            format!("{} ended", upper(&session)),
        ),
        Kind::MainSessionNamed => done(
            Sign::Session,
            format!("Made {session} the main session"),
            format!("{} became the main session", upper(&session)),
        ),
        Kind::SessionStatusChanged { to, .. } => {
            let (sign, what) = became(*to);
            done(sign, upper(&what), format!("{} {what}", upper(&session)))
        }
        Kind::MessageSent { to, of, .. } => {
            let what = format!("Sent {} to {}", message_kind(*of), recipient(to));
            plain(Sign::Message, what)
        }
        Kind::MessageHandedOver { to } => plain(
            Sign::Message,
            format!("Handed a message to {}", recipient(to)),
        ),
        Kind::DaemonStarted { last_entry_at } => plain(
            Sign::Daemon,
            match last_entry_at {
                None => "Started".to_owned(),
                Some(at) => format!("Started. Nothing was recorded since {}", moment(*at)),
            },
        ),
        Kind::EventsMissed { events: 1 } => plain(
            Sign::Daemon,
            "Missed 1 event, which has no entry".to_owned(),
        ),
        Kind::EventsMissed { events } => plain(
            Sign::Daemon,
            format!("Missed {events} events, which have no entry"),
        ),
        Kind::Unknown => plain(
            Sign::Unknown,
            "Something that this app does not know".to_owned(),
        ),
    }
}

fn pull_request_became(became: &PullRequestBecame) -> (Sign, String) {
    let (sign, what) = match became {
        PullRequestBecame::Came => (Sign::PullRequest, "Pull request came"),
        PullRequestBecame::Went => (Sign::PullRequest, "Pull request went"),
        PullRequestBecame::Merged { .. } => (Sign::Merged, "Pull request was merged"),
        PullRequestBecame::ChecksEnded {
            passed,
            failed,
            running,
        } => {
            let all = u64::from(*passed) + u64::from(*failed) + u64::from(*running);
            let (sign, went, count) = match (failed, running) {
                (0, 0) => (Sign::Done, "passed", passed),
                (0, _) => (Sign::PullRequest, "passed", passed),
                (failed, _) => (Sign::Failed, "failed", failed),
            };
            let still = match running {
                0 => String::new(),
                running => format!(", with {running} still running"),
            };
            return (sign, format!("Checks {went}: {count} of {all}{still}"));
        }
        PullRequestBecame::Unknown => (Sign::PullRequest, "Pull request changed"),
    };
    (sign, what.to_owned())
}

/// What the agent of a session does now, as what follows its name.
fn became(status: AgentStatus) -> (Sign, String) {
    let (sign, what) = match status {
        AgentStatus::NoStatus => (Sign::Session, "has no agent any more"),
        AgentStatus::Idle => (Sign::Session, "is idle"),
        AgentStatus::Working => (Sign::Session, "works"),
        AgentStatus::Done => (Sign::Done, "is done"),
        AgentStatus::Failed => (Sign::Failed, "failed"),
        AgentStatus::Blocked {
            on: Some(WaitsFor::Question),
        } => (Sign::Waits, "waits for you"),
        AgentStatus::Blocked { on } => {
            let on = on.and_then(waits_for);
            let on = on.map(|it| format!(": {it}")).unwrap_or_default();
            return (Sign::Blocked, format!("is blocked{on}"));
        }
        AgentStatus::Unknown => (Sign::Session, "does something that this app does not know"),
    };
    (sign, what.to_owned())
}

fn waits_for(what: WaitsFor) -> Option<&'static str> {
    match what {
        WaitsFor::Permission => Some("a permission"),
        WaitsFor::Question => Some("a question"),
        WaitsFor::Login => Some("a login"),
        WaitsFor::Unknown => None,
    }
}

fn session_of(entry: &Entry) -> String {
    match &entry.subject {
        Some(Subject::Session {
            address: Some(address),
            ..
        }) => address.session.to_string(),
        _ => "a session".to_owned(),
    }
}

fn message_kind(of: MessageKind) -> &'static str {
    match of {
        MessageKind::Note => "a note",
        MessageKind::Escalation => "an escalation",
        MessageKind::Unknown => "a message",
    }
}

fn recipient(to: &Address) -> String {
    match to {
        Address::Name { name } => name.to_string(),
        Address::Workspace { workspace } => workspace.to_string(),
        Address::Session { session, .. } => session.to_string(),
    }
}

fn upper(text: &str) -> String {
    with_first(text, char::to_ascii_uppercase)
}

fn with_first(text: &str, to: impl Fn(&char) -> char) -> String {
    let mut rest = text.chars();
    let first = rest.next().map(|it| to(&it));
    first.into_iter().chain(rest).collect()
}

/// What stands over an entry that is open: `builder sent a note to resume`.
pub fn title(entry: &Entry, clock: Clock) -> String {
    let what = says(entry, clock).what;
    match who(entry.actor.as_ref()) {
        Who::NotSaid => what,
        who => {
            let what = with_first(&what, char::to_ascii_lowercase);
            format!("{} {what}", who_in_a_row(&who))
        }
    }
}

/// Everything that is known of an entry, but for what [its title](title) says.
pub fn fields(open: &OpenView, clock: Clock) -> Vec<Field> {
    let entry = &open.entry;
    let words = |label, says: String| Field {
        label,
        says,
        is: Text::Words,
    };
    let named = |label, says: String| Field {
        label,
        says,
        is: Text::Name,
    };
    let to_the_second = |at| {
        let day = match day(at, clock.now, clock.zone) {
            Line::Day { day, .. } => format!("{day}, "),
            Line::Entry(_) => String::new(),
        };
        format!("{day}{}", time(at, clock.zone))
    };
    let mut fields = vec![
        words("When", to_the_second(entry.at)),
        match &entry.actor {
            None => words("Who", "The entry does not say".to_owned()),
            Some(Actor::Me) => words("Who", "You".to_owned()),
            Some(Actor::Daemon) => words("Who", "komrade, by itself".to_owned()),
            Some(Actor::Session { address }) => named("Who", address.to_string()),
            Some(Actor::Unknown) => words("Who", "Somebody that this app does not know".to_owned()),
        },
    ];
    if let Some(workspace) = workspace_of(entry) {
        fields.push(named("Where", workspace.to_string()));
    }
    match &entry.subject {
        Some(Subject::Change { repository, branch }) => {
            fields.push(named("Repository", name(repository)));
            fields.push(named("Branch", name(branch)));
        }
        Some(Subject::Session { id, .. }) => fields.push(named("Session", name(id.as_str()))),
        Some(Subject::Message { id, safehouse }) => {
            fields.push(named("Message", id.to_string()));
            fields.extend(
                safehouse
                    .iter()
                    .map(|it| named("Safehouse", it.to_string())),
            );
        }
        Some(Subject::Forge { .. } | Subject::Workspace { .. } | Subject::Unknown) | None => {}
    }
    match &entry.kind {
        Kind::ChangeMoved { from, to, .. } => {
            fields.push(named("From", short(from).to_owned()));
            fields.push(named("To", short(to).to_owned()));
        }
        Kind::VerdictGiven { review, .. } => fields.push(words("Review", format!("#{review}"))),
        Kind::PullRequestChanged {
            pull_request,
            became,
        } => {
            fields.push(words("Pull request", format!("#{pull_request}")));
            match became {
                PullRequestBecame::Merged { head, at } => {
                    fields.push(words("Merged at", to_the_second(*at)));
                    fields.push(named("Merged", short(head).to_owned()));
                }
                PullRequestBecame::ChecksEnded {
                    passed,
                    failed,
                    running,
                } => {
                    let counts = [(passed, "passed"), (failed, "failed"), (running, "running")];
                    let some = counts.into_iter().filter(|(count, _)| **count > 0);
                    let some: Vec<String> =
                        some.map(|(count, is)| format!("{count} {is}")).collect();
                    fields.push(words("Checks", some.join(", ")));
                }
                PullRequestBecame::Came | PullRequestBecame::Went | PullRequestBecame::Unknown => {}
            }
        }
        Kind::SessionStatusChanged {
            from, became_at, ..
        } => {
            fields.push(words("Before", format!("It {}", became(*from).1)));
            fields.push(words("Since", to_the_second(*became_at)));
        }
        Kind::MessageSent { to, replies_to, .. } => {
            fields.push(named("To", to.to_string()));
            match replies_to {
                RepliesTo::Message { id } => fields.push(named("Replies to", id.to_string())),
                RepliesTo::Nothing => {}
                RepliesTo::Unknown => fields.push(words("Replies to", "Not known".to_owned())),
            }
        }
        Kind::MessageHandedOver { to } => fields.push(named("To", to.to_string())),
        Kind::DaemonStarted {
            last_entry_at: Some(at),
        } => fields.push(words("Nothing from", to_the_second(*at))),
        Kind::ForgeAsked { .. } => {
            let of_the_question = forge::fields(entry, clock).into_iter();
            fields.extend(of_the_question.map(|(label, says)| words(label, says)));
        }
        Kind::ChangeAppeared
        | Kind::ChangeLeft
        | Kind::WorkspacePlaced
        | Kind::WorkspaceAdopted
        | Kind::WorkspaceArchived
        | Kind::WorkspaceRemoved
        | Kind::WorkspaceWithdrawn
        | Kind::SessionStarted
        | Kind::SessionEnded
        | Kind::MainSessionNamed
        | Kind::DaemonStarted {
            last_entry_at: None,
        }
        | Kind::EventsMissed { .. }
        | Kind::Unknown => {}
    }
    fields.push(match &open.kept {
        Kept::As(id) => named("Entry", id.to_string()),
        Kept::PerhapsNot => words(
            "Entry",
            format!("{}, which may not be kept yet", entry.number),
        ),
        Kept::NotKnown => words("Entry", entry.number.to_string()),
    });
    fields
}

/// The day of `at`, as the line over its entries says it.
pub(crate) fn day(at: Timestamp, now: Timestamp, zone: Zone) -> Line {
    let date = zone.at(at).format("%A %-d %B").to_string();
    let day = words::day(at, now, zone, |_| date.clone());
    Line::Day {
        date: (day != date).then_some(date),
        day,
    }
}

pub fn time(at: Timestamp, zone: Zone) -> String {
    zone.at(at).format("%H:%M:%S").to_string()
}

pub fn shown(shown: Shown) -> &'static str {
    match shown {
        Shown::Facts => "Facts",
        Shown::Everything => "Everything",
    }
}

pub fn column(column: Column) -> &'static str {
    match column {
        Column::Who => "Who",
        Column::What => "What",
        Column::Where => "Where",
    }
}

/// The line of the menu of `column` that leaves nothing out.
pub fn any(column: Column) -> &'static str {
    match column {
        Column::Who => "Anyone",
        Column::What => "Anything",
        Column::Where => "Anywhere",
    }
}

pub fn choice(choice: &Choice) -> String {
    match choice {
        Choice::Who(who) => who_in_a_row(who).to_owned(),
        Choice::What(topic) => self::topic(*topic).to_owned(),
        Choice::Where(Within::Project(project)) => project.to_string(),
        Choice::Where(Within::Repository(repository)) => {
            format!("{}/{}", name(repository.owner()), name(repository.name()))
        }
    }
}

pub fn topic(topic: Topic) -> &'static str {
    match topic {
        Topic::Agents => "Agents",
        Topic::Sessions => "Sessions",
        Topic::Messages => "Messages",
        Topic::Workspaces => "Workspaces",
        Topic::Branches => "Branches",
        Topic::PullRequests => "Pull requests",
        Topic::Reviews => "Reviews",
        Topic::Daemon => "The daemon",
        Topic::HandedOver => "Messages handed over",
        Topic::Forges => "Calls to forges",
    }
}

pub fn sign_of(topic: Topic) -> Sign {
    match topic {
        Topic::Agents => Sign::Waits,
        Topic::Sessions => Sign::Session,
        Topic::Messages | Topic::HandedOver => Sign::Message,
        Topic::Workspaces => Sign::Workspace,
        Topic::Branches => Sign::Branch,
        Topic::PullRequests => Sign::PullRequest,
        Topic::Reviews => Sign::Review,
        Topic::Daemon => Sign::Daemon,
        Topic::Forges => Sign::Forge,
    }
}

/// What the button of a way says.
pub fn leads(way: Way) -> &'static str {
    match way {
        Way::Safehouse => "Its safehouse",
        Way::Session => "Its session",
        Way::Changes => "Its changes",
        Way::Workspace => "Its workspace",
    }
}

/// What stands over the first line of a conversation.
pub fn begins(begins: Begins) -> Option<&'static str> {
    match begins {
        Begins::Here => None,
        Begins::Before => Some("It began before what is listed here"),
    }
}

/// What the line says that lists what came while I read.
pub fn came(count: usize) -> String {
    format!("{count} new")
}

/// What the last line of the list says of the entries that the daemon did not send.
pub fn older(older: Older, filter: &Filter) -> Option<&'static str> {
    match (older, filter.is_narrowed()) {
        (Older::None, _) => None,
        (Older::NotListed, false) => Some("Older entries are not listed here."),
        // The filter did not leave them out.
        (Older::NotListed, true) => Some("Only the last entries are searched, and no older ones."),
    }
}

/// Why no entry is listed, and what helps, or nothing when nothing does.
pub fn no_entry(
    connection: Connection,
    older: Older,
    filter: &Filter,
) -> (&'static str, &'static str) {
    match connection {
        Connection::Live => {
            let line = match (filter.is_narrowed(), filter.forge(), older) {
                (true, _, _) => "No entry has all of this.",
                (false, Some(_), Older::None) => "This forge was asked nothing yet.",
                (false, Some(_), Older::NotListed) => {
                    "No question to this forge is among the last entries."
                }
                (false, None, Older::None) => "Nothing happened yet, Komrade.",
                (false, None, Older::NotListed) => "No fact is among the last entries.",
            };
            (line, self::older(older, filter).unwrap_or_default())
        }
        Connection::Connecting => ("Reading the journal…", ""),
        Connection::NoDaemon => (
            "No daemon answers.",
            "`komrade daemon install` runs one as a service.",
        ),
        Connection::NotServed | Connection::NotKnown => (
            "The daemon does not serve the journal as this app reads it.",
            "The two are of different versions.",
        ),
        Connection::TooLarge => (
            "The daemon says more of the journal at once than this app takes.",
            "A refresh tries again.",
        ),
    }
}

/// What the place says over entries that may not be current, or nothing while they are.
pub fn notice(connection: Connection, as_of: Option<&str>) -> Option<String> {
    let why = match connection {
        Connection::Live => return None,
        Connection::Connecting => "Connecting to the daemon.",
        Connection::NoDaemon => "The daemon does not answer. What happened since is not shown.",
        Connection::NotServed | Connection::NotKnown => {
            "The daemon does not serve the journal any more. What happened since is not shown."
        }
        Connection::TooLarge => {
            "The daemon says more of the journal at once than this app takes. What happened since is not shown."
        }
    };
    Some(match as_of {
        Some(as_of) => format!("{why} The journal is as of {as_of}."),
        None => why.to_owned(),
    })
}

/// What the place says while entries are shown that are not kept.
pub fn not_kept(keeping: &Keeping) -> Option<String> {
    match keeping {
        Keeping::Kept | Keeping::Unknown => None,
        Keeping::NotKept { reason } => Some(format!(
            "What happens now is not kept: {}. It is shown until the daemon stops.",
            reason.trim_end_matches('.')
        )),
    }
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;
    use komrade_kernel::BranchName;

    use super::*;
    use crate::fixtures::entries_at;
    use komrade_journal_api::Class;

    fn clock() -> Clock {
        Clock {
            now: "2026-12-29T14:02:30Z".parse().unwrap(),
            zone: Zone::new(|_| FixedOffset::east_opt(0).unwrap()),
        }
    }

    fn happened(actor: Option<Actor>, subject: Option<Subject>, kind: Kind) -> Entry {
        Entry {
            number: 7.try_into().unwrap(),
            at: clock().now,
            actor,
            subject,
            class: Class::Fact,
            kind,
        }
    }

    fn free_session() -> Option<Subject> {
        Some(Subject::Session {
            id: "a1b2c3d4".into(),
            address: None,
        })
    }

    #[test]
    fn a_row_says_who_did_what_and_where_each_in_its_column() {
        let mut rows = entries_at(clock().now);
        rows.reverse();
        let rows: Vec<String> = rows
            .iter()
            .map(|entry| {
                let Says {
                    what,
                    branch,
                    pull_request,
                    ..
                } = says(entry, clock());
                let place = place(entry).map(|it| it.within + &it.name);
                let who = who(entry.actor.as_ref());
                let who = who_in_a_row(&who).to_owned();
                let cells = [Some(who), Some(what), branch, pull_request, place];
                cells.into_iter().flatten().collect::<Vec<_>>().join(" | ")
            })
            .collect();

        let expected = [
            "You | Placed the workspace | platform/0.19/spike",
            "You | Started claude | platform/0.19/spike",
            "claude | Failed | platform/0.19/spike",
            "komrade | Started. Nothing was recorded since 28 Dec 12:02",
            "komrade | Asked github.com",
            "You | Placed the workspace | platform/0.19/fail-fetch",
            "You | Started claude | platform/0.19/fail-fetch",
            "– | Branch appeared | feature/fetch/fail | acme/gizmos",
            "– | Pull request came | #412 | acme/gizmos",
            "claude | Is blocked: a permission | platform/0.19/fail-fetch",
            "claude | Sent a note to claude | platform/0.19/fail-fetch",
            "komrade | Handed a message to claude | platform/backup-resume",
            "claude | Sent a note to claude | platform/backup-resume",
            "komrade | Handed a message to claude | platform/0.19/fail-fetch",
            "– | Branch moved on the forge | feature/fetch/fail | acme/gizmos",
            "komrade | Asked github.com",
            "– | Checks failed: 2 of 14 | #412 | acme/gizmos",
            "You | Requested changes | feature/fetch/fail | acme/gizmos",
            "You | Sent a note to claude | platform/0.19/fail-fetch",
            "claude | Waits for you | platform/backup-resume",
            "claude | Is done | platform/0.19/fail-fetch",
            "komrade | Asked github.com",
        ];
        assert_eq!(rows, expected);
    }

    #[test]
    fn what_nobody_is_named_for_says_what_it_happened_to() {
        let done = Kind::SessionStatusChanged {
            from: AgentStatus::Working,
            to: AgentStatus::Done,
            became_at: clock().now,
        };
        let entry = happened(None, free_session(), done);
        assert_eq!(says(&entry, clock()).what, "A session is done");
        assert_eq!(title(&entry, clock()), "A session is done");
        let started = happened(None, free_session(), Kind::SessionStarted);
        assert_eq!(says(&started, clock()).what, "A session started");
        let started = happened(Some(Actor::Me), free_session(), Kind::SessionStarted);
        assert_eq!(title(&started, clock()), "You started a session");
    }

    #[test]
    fn a_name_that_turns_the_text_around_is_written_as_its_escape() {
        let subject = Subject::Change {
            repository: "github.com/acme/widgets".parse().unwrap(),
            branch: BranchName::new("feat/\u{202e}x").unwrap(),
        };
        let entry = happened(None, Some(subject), Kind::ChangeAppeared);
        let branch = says(&entry, clock()).branch.unwrap();
        assert!(!branch.contains('\u{202e}'), "{branch}");
    }

    #[test]
    fn an_entry_that_is_open_says_all_that_is_known_of_it() {
        let entries = entries_at(clock().now);
        let of = |number: u64, kept: Kept| {
            let entry = entries.iter().find(|it| it.number.get() == number);
            let open = OpenView {
                entry: entry.unwrap().clone(),
                kept,
                conversation: None,
                ways: Vec::new(),
            };
            let title = title(&open.entry, clock());
            let fields = fields(&open, clock()).into_iter();
            let fields = fields.map(|it| format!("{}: {}", it.label, it.says));
            [title].into_iter().chain(fields).collect::<Vec<_>>()
        };

        let sent = [
            "claude sent a note to claude",
            "When: Today, 12:27:30",
            "Who: claude@platform/0.19/fail-fetch",
            "Where: platform/0.19/fail-fetch",
            "Message: msg-7f3a9c-817",
            "Safehouse: sh-7f3a9c-817",
            "To: claude@platform/backup-resume",
            "Entry: entry-7f3a9c-4771",
        ];
        let kept = Kept::As("entry-7f3a9c-4771".parse().unwrap());
        assert_eq!(of(4771, kept), sent);

        let checks = [
            "Checks failed: 2 of 14",
            "When: Today, 13:21:30",
            "Who: The entry does not say",
            "Repository: example.com/acme/gizmos",
            "Branch: feature/fetch/fail",
            "Pull request: #412",
            "Checks: 12 passed, 2 failed",
            "Entry: 4777, which may not be kept yet",
        ];
        assert_eq!(of(4777, Kept::PerhapsNot), checks);
        let not_known = of(4777, Kept::NotKnown);
        assert_eq!(not_known.last().unwrap(), "Entry: 4777");
    }

    #[test]
    fn a_tail_of_traffic_alone_is_not_said_to_be_nothing() {
        let (nothing, _) = no_entry(Connection::Live, Older::None, &Filter::default());
        assert_eq!(nothing, "Nothing happened yet, Komrade.");
        let of_traffic = no_entry(Connection::Live, Older::NotListed, &Filter::default());
        let expected = (
            "No fact is among the last entries.",
            "Older entries are not listed here.",
        );
        assert_eq!(of_traffic, expected);
        let narrowed = Filter {
            words: "links".to_owned(),
            ..Filter::default()
        };
        let why = |older| no_entry(Connection::Live, older, &narrowed);
        assert_eq!(why(Older::None), ("No entry has all of this.", ""));
        let expected = (
            "No entry has all of this.",
            "Only the last entries are searched, and no older ones.",
        );
        assert_eq!(why(Older::NotListed), expected);
    }

    #[test]
    fn checks_that_still_run_are_said_and_are_no_green() {
        let checks = |passed, failed, running| {
            let became = PullRequestBecame::ChecksEnded {
                passed,
                failed,
                running,
            };
            pull_request_became(&became)
        };
        let says = |sign, what: &str| (sign, what.to_owned());
        assert_eq!(
            checks(14, 0, 0),
            says(Sign::Done, "Checks passed: 14 of 14")
        );
        assert_eq!(
            checks(5, 0, 9),
            says(
                Sign::PullRequest,
                "Checks passed: 5 of 14, with 9 still running"
            )
        );
        assert_eq!(
            checks(9, 2, 3),
            says(Sign::Failed, "Checks failed: 2 of 14, with 3 still running")
        );
    }

    #[test]
    fn entries_that_may_be_old_say_so_and_since_when() {
        assert_eq!(notice(Connection::Live, Some("14:02")), None);
        let old = notice(Connection::NoDaemon, Some("14:02")).unwrap();
        assert!(old.ends_with("The journal is as of 14:02."), "{old}");
    }
}
