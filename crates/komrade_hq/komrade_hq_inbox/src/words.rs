//! What the view of the inbox says in words: how current each source is, the checks and the stack of a row,
//! why a pull request concerns me, what is new on an unread row, and the values of Display options.
//!
//! A moment is written in the zone that is handed in: the window knows the zone, and this does not.

use std::path::{Path, PathBuf};

use komrade_hq_shell::words::moment;
use komrade_hq_shell::{
    Connection, Copied, CopyButton, Failure, Timestamp, Toast, ToastButton, ToastSubject,
    ToastTone, UnreadCounts, Zone,
};
use komrade_kernel::WorkspaceAddress;
use komrade_review_api::{ForgeError, Source, SourceStatus};
use komrade_sessions_api::{Agent, AgentState, BlockedOn, TerminalState};
use komrade_workspaces_api::{LeftBehind, NestedWork, SessionThere, ToGiveUp};

use crate::arrange::{ChangedIn, Show};
use crate::asked::{Asked, GITHUB};
use crate::commands::caps_of;
use crate::ending::{Answer, Because, Came, Goes, Held, Stage, WorkspaceEnd};
use crate::signs::Sign;
use crate::state::InboxCommand;
use crate::tiles::Under;
use crate::view::{Empty, LeftOut, NotAdoptedView, SearchView, UnderView};

/// What the window says while a refresh that I asked for waits for `asked`.
pub fn asking(asked: Asked) -> &'static str {
    match asked {
        Asked::GitHub => "Asking GitHub",
        Asked::Others => "Asking…",
    }
}

/// One source of the inbox with how current it is: `GitHub · as of 14:02`.
pub fn source(source: &Source, now: Timestamp, zone: Zone) -> String {
    let title = &source.title;
    let at = |at: &Timestamp| moment(*at, now, zone);
    match &source.status {
        SourceStatus::Waiting => format!("{title} · nothing yet"),
        SourceStatus::Current { at: current } => format!("{title} · as of {}", at(current)),
        SourceStatus::Old { since, error } => {
            let since = at(since);
            match error {
                ForgeError::NotSignedIn if source.id == GITHUB => {
                    format!("{title} · not signed in since {since}: `gh auth login` does it")
                }
                ForgeError::NotSignedIn => format!("{title} · not signed in since {since}"),
                ForgeError::ProgramMissing { program } => format!(
                    "{title} · the daemon has not found `{program}` on its `PATH` since {since}: install it, and sign in \
                     with it"
                ),
                ForgeError::SwitchedOff => format!("{title} · switched off, as of {since}"),
                ForgeError::AskedToWait { until } => {
                    format!("{title} · asked to wait until {}", at(until))
                }
                ForgeError::Unreachable { reason } => {
                    format!("{title} · unreachable since {since}: {reason}")
                }
            }
        }
    }
}

/// Why no tile has a line of a session, or nothing while the stream of the sessions is live. `live_at` is when it was
/// last known to be.
pub fn sessions_missing(
    connection: Connection,
    live_at: Option<Timestamp>,
    now: Timestamp,
    zone: Zone,
) -> Option<String> {
    let why = match (connection, live_at) {
        (Connection::Live, _) => return None,
        (Connection::NotServed | Connection::NotKnown, _) => {
            "this daemon does not serve them".to_owned()
        }
        (Connection::TooLarge, _) => {
            "the daemon says more of them at once than this app takes".to_owned()
        }
        (Connection::Connecting | Connection::NoDaemon, Some(at)) => {
            format!("not heard since {}", moment(at, now, zone))
        }
        (Connection::Connecting, None) => "not heard yet".to_owned(),
        (Connection::NoDaemon, None) => "no daemon answers".to_owned(),
    };
    Some(format!("No sessions shown: {why}"))
}

/// The sessions that no row names: `2 sessions in no workspace: notes, scratch`.
pub fn sessions_in_no_row(terminals: &[String]) -> Option<String> {
    let sessions = match terminals.len() {
        0 => return None,
        1 => "1 session".to_owned(),
        several => format!("{several} sessions"),
    };
    Some(format!(
        "{sessions} in no workspace: {}",
        terminals.join(", ")
    ))
}

/// What a line says of a session: that its directory is gone or out of reach, or else what its agent does, or that its
/// terminal does not run. A plain shell that runs has nothing to say, and neither has an agent that is idle.
pub fn stands(agent: Option<Agent>, state: TerminalState) -> Option<&'static str> {
    let does = agent.and_then(|agent| self::agent(agent.status));
    match state {
        TerminalState::Gone | TerminalState::Unreachable => Some(terminal(state)),
        TerminalState::Live => does,
        TerminalState::Down | TerminalState::Unknown => does.or(Some(terminal(state))),
    }
}

/// What an agent does, or nothing for one that is idle.
pub fn agent(state: AgentState) -> Option<&'static str> {
    match state {
        AgentState::Idle => None,
        AgentState::Working => Some("works"),
        AgentState::Done => Some("done"),
        AgentState::Blocked {
            on: Some(BlockedOn::Question),
        } => Some("waits for you"),
        AgentState::Blocked { .. } => Some("blocked"),
        AgentState::Error => Some("failed"),
    }
}

/// What a sign means. A blocked agent and one that failed have the same one.
pub fn sign(sign: Sign) -> &'static str {
    match sign {
        Sign::Blocked => "blocked",
        Sign::Waits => "waits for you",
        Sign::Failed => "failed",
        Sign::Done => "done",
        Sign::Works => "works",
    }
}

/// How the terminal of a session stands.
pub fn terminal(state: TerminalState) -> &'static str {
    match state {
        TerminalState::Live => "runs",
        TerminalState::Down => "stopped",
        TerminalState::Gone => "directory gone",
        TerminalState::Unreachable => "out of reach",
        TerminalState::Unknown => "not known",
    }
}

/// How long ago `then` was, in one short word: `now`, `2m`, `1h`, `3d`.
pub fn age(then: Timestamp, now: Timestamp) -> String {
    let since = now - then;
    match (since.num_days(), since.num_hours(), since.num_minutes()) {
        (days @ 1.., _, _) => format!("{days}d"),
        (_, hours @ 1.., _) => format!("{hours}h"),
        (_, _, minutes @ 1..) => format!("{minutes}m"),
        _ => "now".to_owned(),
    }
}

/// Whether what a source said is old.
pub fn is_old(source: &Source) -> bool {
    matches!(source.status, SourceStatus::Old { .. })
}

/// How a tile came to be under another: `on login`, `from login`.
pub fn under(under: &UnderView) -> String {
    let how = match under.how {
        Under::StackedOn => "on",
        Under::Below => "under",
        Under::StartedFrom => "from",
    };
    format!("{how} {}", under.of)
}

/// The line of a repository that has no pull request, next to others in its workspace, and what is said of it:
/// `widgets, being added`.
pub(crate) fn repository(name: &str, says: &str) -> String {
    format!("{name}, {says}")
}

/// What is said of a repository that is on its way to its workspace.
pub(crate) const BEING_ADDED: &str = "being added";

/// What is said of a repository that no pull request was ever opened for on the branch of its workspace. No source knows
/// that nothing changed there: it may have commits that are not pushed.
pub const WITHOUT_PULL_REQUEST: &str = "no changes yet";

/// The line of a project that its worktrees are behind that are not adopted: `96 not adopted`, and
/// `96 not adopted · adopting 0.19/fix_retry…` while one of them is.
pub fn not_adopted(line: &NotAdoptedView) -> String {
    let adopting = match line.adopting.as_slice() {
        [] => String::new(),
        [one] => format!(" · adopting {one}…"),
        several => format!(" · adopting {}…", several.len()),
    };
    format!("{} not adopted{adopting}", line.worktrees)
}

/// What is said of `worktree` when it was not adopted, for this `reason`.
pub(crate) fn not_adopted_because(about: ToastSubject, worktree: &str, reason: &str) -> Toast {
    Toast {
        about,
        tone: ToastTone::Failed,
        title: format!("{worktree} was not adopted"),
        reason: reason.to_owned(),
        button: None,
    }
}

/// What is said when nobody knows whether `worktree` was adopted, for this `reason`.
pub(crate) fn may_be_adopted(about: ToastSubject, worktree: &str, reason: &str) -> Toast {
    Toast {
        title: format!("It is not known whether {worktree} was adopted"),
        ..not_adopted_because(about, worktree, reason)
    }
}

/// What is said when `repository` was not added to `workspace`, or when nobody knows whether it was.
pub(crate) fn was_not_added(
    about: ToastSubject,
    repository: &str,
    workspace: &WorkspaceAddress,
    failure: Failure,
) -> Toast {
    let (title, reason) = match failure {
        Failure::NotDone { reason } => {
            (format!("{repository} was not added to {workspace}"), reason)
        }
        Failure::NotKnown { reason } => (
            format!("It is not known whether {repository} was added to {workspace}"),
            reason,
        ),
    };
    Toast {
        about,
        tone: ToastTone::Failed,
        title,
        reason,
        button: None,
    }
}

/// What is said of `worktree` when it was not adopted because its name is taken, with the command to copy that adopts it, at `directory`, under a name I write
/// after it.
pub(crate) fn name_taken(
    about: ToastSubject,
    worktree: &str,
    directory: &str,
    reason: &str,
) -> Toast {
    let button = CopyButton {
        label: "Copy command",
        copies: format!("komrade workspace adopt {} --name ", quoted(directory)),
        what: Copied::Command,
    };
    Toast {
        button: Some(ToastButton::Copies(button)),
        ..not_adopted_because(about, worktree, reason)
    }
}

/// What is said of `worktree` when it was adopted with this `warning`.
pub(crate) fn adopted_with_warning(about: ToastSubject, worktree: &str, warning: &str) -> Toast {
    Toast {
        about,
        tone: ToastTone::Warning,
        title: format!("{worktree} is adopted, with a warning"),
        reason: warning.to_owned(),
        button: None,
    }
}

/// Whether the daemon says now what the sessions do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionsAreSaid {
    Yes,
    No,
}

/// The question whether `workspace` ends, or that it is being ended.
pub(crate) fn asks(workspace: &WorkspaceAddress, stage: &Stage, end: WorkspaceEnd) -> String {
    match (stage, end) {
        (Stage::Asks { .. }, WorkspaceEnd::Archive) => format!("Archive {workspace}?"),
        (Stage::Asks { .. }, WorkspaceEnd::Remove) => format!("Remove {workspace}?"),
        (Stage::Holds(held), WorkspaceEnd::Archive) if held.loses_work() => {
            format!("Archive {workspace}, and lose this?")
        }
        (Stage::Holds(held), WorkspaceEnd::Remove) if held.loses_work() => {
            format!("Remove {workspace}, and lose this?")
        }
        (Stage::Holds(_), WorkspaceEnd::Archive) => format!("Archive {workspace} all the same?"),
        (Stage::Holds(_), WorkspaceEnd::Remove) => format!("Remove {workspace} all the same?"),
        (Stage::Runs, WorkspaceEnd::Archive) => format!("Archiving {workspace}…"),
        (Stage::Runs, WorkspaceEnd::Remove) => format!("Removing {workspace}…"),
    }
}

/// What becomes of a workspace that ends, while the daemon says what its sessions do or not.
pub(crate) fn becomes(stage: &Stage, end: WorkspaceEnd, sessions: SessionsAreSaid) -> Vec<String> {
    let mut says = match (stage, end) {
        (Stage::Runs, _) => return vec!["It goes on when you close this.".to_owned()],
        (Stage::Holds(holding), _) => match holding.because() {
            Because::ItChanged => vec![
                "Something changed since you agreed, so it did not end. Its sessions and some of its worktrees may be \
                 gone already.",
                "What you did not agree to is marked as new, and all of this would go with it.",
            ],
            Because::MoreCame => vec![
                "More came since you agreed, so it did not end. What is new is marked, and all of this would go with it.",
            ],
            Because::ItHolds if holding.loses_work() => {
                vec!["It did not end yet. This would go with it."]
            }
            Because::ItHolds => vec!["It did not end yet."],
        },
        (Stage::Asks { .. }, WorkspaceEnd::Archive) => vec![
            "Its worktrees go, with the files that git ignores. Its branches stay, and komrade keeps its record.",
            "When work would be lost, or an agent works, you are asked about that before anything goes.",
        ],
        (Stage::Asks { .. }, WorkspaceEnd::Remove) => vec![
            "Its worktrees go, with the files that git ignores, and so does its record. Its branches stay, and its \
             name stays taken.",
            "When work would be lost, or an agent works, you are asked about that before anything goes.",
        ],
    };
    if let Stage::Holds(holding) = stage {
        says.extend(holding.unfinished().map(goes_on));
    }
    if sessions == SessionsAreSaid::No {
        says.push("What its sessions do is not known now. They end too.");
    }
    says.into_iter().map(str::to_owned).collect()
}

/// What comes of an `end` that was begun before and is not finished, when I keep the workspace now.
fn goes_on(end: WorkspaceEnd) -> &'static str {
    match end {
        WorkspaceEnd::Archive => {
            "It began to be archived before, and that is not finished. The daemon goes on with it by itself, at \
             the latest at its next start, also when you keep it now, unless work would be lost or an agent works."
        }
        WorkspaceEnd::Remove => {
            "It began to be removed before, and that is not finished. The daemon goes on with it by itself, at \
             the latest at its next start, also when you keep it now, unless work would be lost or an agent works."
        }
    }
}

/// What the line of a session says whose agent may work: nothing was heard of it, or it exited.
pub(crate) const MAY_WORK: &str = "may be working";

/// Who works in the sessions of a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Works {
    /// Claude, in each of them.
    Claude,
    /// Another agent, or one that is not known, in one of them.
    AnAgent,
}

/// In how many sessions `who` works, and in how many an agent may.
pub(crate) fn agents(to_give_up: &ToGiveUp, who: Works) -> Vec<String> {
    let who = match who {
        Works::Claude => "Claude",
        Works::AnAgent => "An agent",
    };
    let sessions = |there: &[SessionThere]| count(there.len(), "session", "sessions");
    let (working, may_work) = (&to_give_up.working, &to_give_up.may_work);
    let works = || format!("{who} is still working in {}.", sessions(working));
    let may = || format!("An agent may be working in {}.", sessions(may_work));
    let works = (!working.is_empty()).then(works);
    works
        .into_iter()
        .chain((!may_work.is_empty()).then(may))
        .collect()
}

/// What the question says over the sessions of the workspace.
#[cfg(all(feature = "ui", target_os = "macos"))]
pub(crate) const SESSIONS_END: &str = "These sessions end, and what runs in them stops";

/// Why a workspace does not end that is the clone at `path` itself.
pub fn is_the_clone(path: &Path) -> String {
    format!(
        "It is the clone {} itself, and every branch would go with it.",
        path.display()
    )
}

/// What `answer` is called, while `holds` paths would be lost.
pub(crate) fn answer(answer: Answer, stage: &Stage, end: WorkspaceEnd, holds: usize) -> String {
    let ends = match end {
        WorkspaceEnd::Archive => "Archive",
        WorkspaceEnd::Remove => "Remove",
    };
    match (answer, stage) {
        (Answer::Close, Stage::Runs) => "Close".to_owned(),
        (Answer::Close, Stage::Asks { .. } | Stage::Holds(_)) => "Keep it".to_owned(),
        (Answer::End, Stage::Holds(_)) if holds > 1 => format!("{ends} and lose all {holds}"),
        (Answer::End, Stage::Holds(_)) if holds == 1 => format!("{ends} and lose this"),
        (Answer::End, Stage::Holds(_)) => format!("{ends} all the same"),
        (Answer::End, Stage::Asks { .. } | Stage::Runs) => ends.to_owned(),
    }
}

/// At how many paths of `holds` something would be lost.
pub(crate) fn lost(holds: &[Held]) -> usize {
    holds.iter().filter(|it| it.goes.is_lost()).count()
}

/// What the question says over `holds`: how many there are, and how many of them are new.
pub(crate) fn loses(holds: &[Held]) -> Option<String> {
    let paths = count(holds.len(), "path", "paths");
    let new = holds.iter().filter(|it| it.came.is_new()).count();
    let (mut lost, mut stays, mut forgotten) = (false, false, false);
    for it in holds {
        match it.goes {
            Goes::Lost => lost = true,
            Goes::Stays => stays = true,
            Goes::Forgotten => forgotten = true,
        }
    }
    // What stays is forgotten too.
    let what = match (lost, stays, forgotten) {
        (true, false, false) => "What would be lost",
        (true, true, false) => "What would be lost, and what stays",
        (true, _, true) => "What would be lost, and what Komrade forgets",
        (false, _, false) => "What stays",
        (false, _, true) => "What Komrade forgets",
    };
    match (holds.len(), new) {
        (0, _) => None,
        (_, 0) => Some(format!("{what}, at {paths}")),
        (_, new) => Some(format!("{what}, at {paths}, {new} new")),
    }
}

/// What marks a path or a session that came since I agreed.
#[cfg(all(feature = "ui", target_os = "macos"))]
pub(crate) const NEW: &str = "new";

/// `1 commit`, `2 commits`.
fn count(many: usize, one: &str, several: &str) -> String {
    match many {
        1 => format!("1 {one}"),
        many => format!("{many} {several}"),
    }
}

/// `2 files not committed · 1 commit on no remote`.
fn work(uncommitted: usize, unpushed: usize, only_tagged: usize) -> String {
    let parts = [
        (uncommitted, "file", "files", "not committed"),
        (unpushed, "commit", "commits", "on no remote"),
        (only_tagged, "commit", "commits", "that only a tag holds"),
    ];
    let parts = parts.into_iter().filter(|(many, ..)| *many > 0);
    let parts: Vec<_> = parts
        .map(|(many, one, several, how)| format!("{} {how}", count(many, one, several)))
        .collect();
    parts.join(" · ")
}

/// `words` with a capital.
fn sentence(words: &str) -> String {
    let mut rest = words.chars();
    let first = rest.next().map(char::to_uppercase);
    first.into_iter().flatten().chain(rest).collect()
}

/// Each path of `to_give_up`, with what would be lost there and when it `came`.
pub(crate) fn held(to_give_up: &ToGiveUp, came: Came) -> Vec<Held> {
    let ToGiveUp {
        work: of_worktrees,
        nested,
        worktrees,
        not_read,
        not_found,
        without_git,
        working: _,
        may_work: _,
    } = to_give_up;
    let held = |path: &Path, what: String| Held {
        path: path.display().to_string(),
        what,
        merged: None,
        goes: Goes::Lost,
        came,
    };
    let of_worktrees = of_worktrees.iter().map(|it| Held {
        merged: it.merged.as_ref().map(|it| sentence(&it.to_string())),
        ..held(&it.path, work(it.uncommitted, it.unpushed, it.only_tagged))
    });
    let nested = nested.iter().map(|it| {
        let what = match &it.work {
            NestedWork::Read {
                uncommitted: 0,
                unpushed: 0,
                only_tagged: 0,
            } => "Another repository, with nothing to lose in it".to_owned(),
            NestedWork::Read {
                uncommitted,
                unpushed,
                only_tagged,
            } => format!(
                "Another repository, with {}",
                work(*uncommitted, *unpushed, *only_tagged)
            ),
            NestedWork::NotRead { not_read } => {
                format!("Another repository, which cannot be read: {not_read}")
            }
            NestedWork::Folder { folder_of } => format!(
                "A folder of the workspace {folder_of}. It is no git repository, so Komrade cannot tell what is in the files"
            ),
        };
        held(&it.path, what)
    });
    let worktrees = worktrees.iter().map(|path| {
        let what = "A worktree that loses its clone: its files stay, and git cannot read them";
        held(path, what.to_owned())
    });
    let not_read = not_read
        .iter()
        .map(|it| held(&it.path, format!("Cannot be read: {}", it.reason)));
    let not_found = not_found.iter().map(|it| {
        let what = format!("Was not found, and is forgotten: {}", it.reason);
        Held {
            goes: Goes::Forgotten,
            ..held(&it.path, what)
        }
    });
    let without_git = without_git.iter().map(|path| Held {
        goes: Goes::Stays,
        ..held(
            path,
            "Its .git is gone, so Komrade cannot tell what is in the files. They stay where they are, and Komrade \
             forgets them"
                .to_owned(),
        )
    });
    of_worktrees
        .chain(nested)
        .chain(worktrees)
        .chain(not_read)
        .chain(not_found)
        .chain(without_git)
        .collect()
}

/// As in "was not removed".
fn done(end: WorkspaceEnd) -> &'static str {
    match end {
        WorkspaceEnd::Archive => "archived",
        WorkspaceEnd::Remove => "removed",
    }
}

/// What is said when `workspace` holds what `to_give_up` names, and the question is closed.
pub(crate) fn holds_back(
    about: ToastSubject,
    workspace: &WorkspaceAddress,
    end: WorkspaceEnd,
    to_give_up: &ToGiveUp,
    unfinished: Option<WorkspaceEnd>,
) -> Toast {
    let holds = match (to_give_up.loses_work(), to_give_up.working.is_empty()) {
        (true, true) => "It holds work that would be lost",
        (true, false) => "It holds work that would be lost, and an agent works in it",
        (false, false) => "An agent works in it",
        (false, true) if to_give_up.without_git.is_empty() => "A worktree in it was not found",
        (false, true) => "The .git of a worktree in it is gone",
    };
    let mut reason = format!("{holds}. Ask for it again to see more.");
    if let Some(unfinished) = unfinished {
        reason = format!("{reason} {}", goes_on(unfinished));
    }
    did_not_end(about, workspace, end, Failure::NotDone { reason })
}

/// What is said when `workspace` did not end, or when nobody knows whether it did.
pub(crate) fn did_not_end(
    about: ToastSubject,
    workspace: &WorkspaceAddress,
    end: WorkspaceEnd,
    failure: Failure,
) -> Toast {
    let done = done(end);
    let (title, reason) = match failure {
        Failure::NotDone { reason } => (format!("{workspace} was not {done}"), reason),
        Failure::NotKnown { reason } => (
            format!("It is not known whether {workspace} was {done}"),
            reason,
        ),
    };
    Toast {
        about,
        tone: ToastTone::Failed,
        title,
        reason,
        button: None,
    }
}

/// What may still be there of a workspace that ended, or nothing.
pub(crate) fn what_stays(
    left: Option<&LeftBehind>,
    nothing_at: &[PathBuf],
    files_at: &[PathBuf],
) -> Option<String> {
    let left = left.map(|left| format!("{} stays: {}.", left.path.display(), left.reason));
    let nothing_at = nothing_at.iter().map(|path| {
        format!(
            "Nothing was found at {}, though it may be somewhere that cannot be read.",
            path.display()
        )
    });
    let files_at = files_at
        .iter()
        .map(|path| format!("The files at {} stay: their .git was gone.", path.display()));
    let says: Vec<String> = left.into_iter().chain(nothing_at).chain(files_at).collect();
    (!says.is_empty()).then(|| says.join(" "))
}

/// What is said when `workspace` ended after I closed the question.
pub(crate) fn ended(about: ToastSubject, workspace: &WorkspaceAddress, end: WorkspaceEnd) -> Toast {
    let reason = match end {
        WorkspaceEnd::Archive => "Its branches stay, and komrade keeps its record.",
        WorkspaceEnd::Remove => "Its branches stay.",
    };
    Toast {
        about,
        tone: ToastTone::Done,
        title: format!("{workspace} is {}", done(end)),
        reason: reason.to_owned(),
        button: None,
    }
}

/// What is said when `workspace` ended, and something of it may still be there.
pub(crate) fn ended_but(
    about: ToastSubject,
    workspace: &WorkspaceAddress,
    end: WorkspaceEnd,
    what_stays: String,
) -> Toast {
    Toast {
        about,
        tone: ToastTone::Warning,
        title: format!("{workspace} is {}, but not all of it went", done(end)),
        reason: what_stays,
        button: None,
    }
}

/// `path` as one word of a shell, in quotes only when it needs them.
fn quoted(path: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "-_./:,@%+=".contains(c);
    if path.chars().all(is_plain) {
        path.to_owned()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// A value of the line "Unread counts" of Display options.
pub fn unread_counts(counts: UnreadCounts) -> &'static str {
    match counts {
        UnreadCounts::Pushed => "What is pushed",
        UnreadCounts::Here => "What is here",
    }
}

/// A value of the line "Show" of Display options.
pub fn show(show: Show) -> &'static str {
    match show {
        Show::Everything => "Everything",
        Show::WithPullRequest => "Only with a pull request",
    }
}

/// How many commits are new since I read a change, beside its dot.
pub fn new_commits(new: u32) -> String {
    format!("{new} new")
}

/// How many stamps on a change an agent answered.
pub fn answered(count: u32) -> String {
    format!("{count} answered")
}

/// A value of the line "Changed in" of Display options.
pub fn changed_in(changed_in: ChangedIn) -> &'static str {
    match changed_in {
        ChangedIn::LastDay => "The last day",
        ChangedIn::LastWeek => "The last week",
        ChangedIn::LastMonth => "The last month",
        ChangedIn::AnyTime => "Any time",
    }
}

/// Why nothing is listed, while there is `search` or none.
pub fn empty(empty: Empty, search: Option<&SearchView>) -> String {
    let is_searching = search.is_some_and(|search| !search.query.trim().is_empty());
    let said = match empty {
        _ if is_searching => "Nothing has these words.",
        Empty::NoProject | Empty::NoRows => NO_WORKSPACE,
        Empty::NoneAdopted => return none_adopted(),
        Empty::NothingHere => "No workspace is here.",
        Empty::NoneKept => "Display options leave everything out.",
        Empty::NothingNeedsMe => "Nothing needs you, Komrade.",
    };
    said.to_owned()
}

const NO_WORKSPACE: &str = "No workspace is known.";

fn none_adopted() -> String {
    format!(
        "No workspace yet. {} lists the worktrees that are not adopted, for you to choose from, and {} starts a new one.",
        caps_of(&InboxCommand::OpenNotAdoptedHere),
        caps_of(&InboxCommand::StartWork)
    )
}

/// What stands in the place of a list that has no project, while it names `sources`, and the line below that.
pub fn no_project(sources: &[Source]) -> (&'static str, String) {
    match of_rows(sources) {
        OfRows::Current => (
            "No project yet",
            format!(
                "A project is a directory whose worktrees are listed here. {} has the commands that declare one, to copy.",
                caps_of(&InboxCommand::StartWork)
            ),
        ),
        OfRows::None | OfRows::NotCurrent => ("No workspace is known", why_no_row(sources)),
    }
}

/// What stands below that no workspace is known, while the list names `sources`. A forge is never why: it knows of none.
pub fn why_no_row(sources: &[Source]) -> String {
    match of_rows(sources) {
        OfRows::None => String::new(),
        OfRows::Current => format!("Press {} to start one.", caps_of(&InboxCommand::StartWork)),
        OfRows::NotCurrent => "The sources below say why.".to_owned(),
    }
}

/// What is known of the sources that state rows, which a forge does not.
enum OfRows {
    None,
    Current,
    NotCurrent,
}

fn of_rows(sources: &[Source]) -> OfRows {
    let mut of_rows = sources.iter().filter(|it| !it.is_forge()).peekable();
    if of_rows.peek().is_none() {
        return OfRows::None;
    }
    match of_rows.all(is_current) {
        true => OfRows::Current,
        false => OfRows::NotCurrent,
    }
}

fn is_current(source: &Source) -> bool {
    matches!(source.status, SourceStatus::Current { .. })
}

/// The last line of the list: `17 not shown: no change in the last week · 4 unread`.
pub fn left_out(left_out: LeftOut) -> String {
    let window = changed_in(left_out.changed_in).to_lowercase();
    let unread = match left_out.unread {
        0 => String::new(),
        unread => format!(" · {unread} unread"),
    };
    format!(
        "{} not shown: no change in {window}{unread}",
        left_out.items
    )
}

#[cfg(test)]
mod tests {
    use komrade_review_api::{Looked, SourceKind};

    use super::*;

    fn at(moment: &str) -> Timestamp {
        moment.parse().unwrap()
    }

    fn utc() -> Zone {
        Zone::new(|_| chrono::FixedOffset::east_opt(0).unwrap())
    }

    fn forge(status: SourceStatus) -> Source {
        Source {
            id: "forge.example".to_owned(),
            title: "A forge".to_owned(),
            kind: SourceKind::Forge,
            status,
        }
    }

    fn sessions(status: SourceStatus) -> Source {
        Source {
            id: "sessions".to_owned(),
            title: "Sessions".to_owned(),
            kind: SourceKind::Rows {
                looked: Looked::Everywhere,
            },
            status,
        }
    }

    #[test]
    fn an_empty_list_sends_me_to_its_sources_only_when_one_of_them_says_why() {
        let current = || {
            sessions(SourceStatus::Current {
                at: at("2026-01-02T09:00:00Z"),
            })
        };
        let waiting = sessions(SourceStatus::Waiting);

        assert_eq!(why_no_row(&[]), "");
        assert_eq!(
            why_no_row(&[current(), waiting]),
            "The sources below say why."
        );
        assert_eq!(why_no_row(&[current()]), "Press N to start one.");
        for error in [ForgeError::NotSignedIn, ForgeError::SwitchedOff] {
            let forge = forge(SourceStatus::Old {
                since: at("2026-01-02T09:00:00Z"),
                error,
            });
            assert_eq!(
                why_no_row(&[forge, current()]),
                "Press N to start one.",
                "a forge knows of no workspace"
            );
        }
    }

    #[test]
    fn without_a_project_the_list_says_how_i_declare_one_once_it_is_known_that_there_is_none() {
        let current = sessions(SourceStatus::Current {
            at: at("2026-01-02T09:00:00Z"),
        });

        assert_eq!(no_project(&[]), ("No workspace is known", String::new()));
        assert_eq!(
            no_project(&[sessions(SourceStatus::Waiting)]),
            (
                "No workspace is known",
                "The sources below say why.".to_owned()
            )
        );
        assert_eq!(
            no_project(&[current]),
            (
                "No project yet",
                "A project is a directory whose worktrees are listed here. N has the commands that declare one, to copy."
                    .to_owned()
            )
        );
        assert_eq!(
            empty(Empty::NoneAdopted, None),
            "No workspace yet. U lists the worktrees that are not adopted, for you to choose from, and N starts a new \
             one."
        );
    }

    #[test]
    fn a_source_says_how_current_it_is() {
        let now = at("2026-01-02T12:00:00Z");
        let nine = at("2026-01-02T09:00:00Z");
        let line = |status| source(&forge(status), now, utc());

        assert_eq!(line(SourceStatus::Waiting), "A forge · nothing yet");
        let github = Source {
            id: "github.com".to_owned(),
            title: "GitHub".to_owned(),
            kind: SourceKind::Forge,
            status: SourceStatus::Old {
                since: nine,
                error: ForgeError::NotSignedIn,
            },
        };
        assert_eq!(
            source(&github, now, utc()),
            "GitHub · not signed in since 09:00: `gh auth login` does it"
        );
        assert_eq!(
            line(SourceStatus::Current { at: nine }),
            "A forge · as of 09:00"
        );
        assert_eq!(
            line(SourceStatus::Old {
                since: nine,
                error: ForgeError::NotSignedIn,
            }),
            "A forge · not signed in since 09:00"
        );
        assert_eq!(
            line(SourceStatus::Old {
                since: nine,
                error: ForgeError::AskedToWait {
                    until: at("2026-01-02T12:30:00Z"),
                },
            }),
            "A forge · asked to wait until 12:30"
        );
        assert_eq!(
            line(SourceStatus::Old {
                since: nine,
                error: ForgeError::Unreachable {
                    reason: "timed out".to_owned(),
                },
            }),
            "A forge · unreachable since 09:00: timed out"
        );
        assert_eq!(
            line(SourceStatus::Old {
                since: nine,
                error: ForgeError::ProgramMissing {
                    program: "gh".to_owned(),
                },
            }),
            "A forge · the daemon has not found `gh` on its `PATH` since 09:00: install it, and sign in with it"
        );
        assert_eq!(
            line(SourceStatus::Old {
                since: nine,
                error: ForgeError::SwitchedOff,
            }),
            "A forge · switched off, as of 09:00"
        );
    }

    #[test]
    fn the_sessions_say_why_they_are_missing_and_nothing_while_they_are_live() {
        let now = at("2026-01-02T12:00:00Z");
        let nine = Some(at("2026-01-02T09:00:00Z"));
        let line = |connection, live_at| sessions_missing(connection, live_at, now, utc());

        assert_eq!(line(Connection::Live, nine), None);
        assert_eq!(
            line(Connection::Connecting, None).as_deref(),
            Some("No sessions shown: not heard yet")
        );
        assert_eq!(
            line(Connection::Connecting, nine).as_deref(),
            Some("No sessions shown: not heard since 09:00")
        );
        assert_eq!(
            line(Connection::NoDaemon, None).as_deref(),
            Some("No sessions shown: no daemon answers")
        );
        assert_eq!(
            line(Connection::NotServed, nine).as_deref(),
            Some("No sessions shown: this daemon does not serve them")
        );
    }

    #[test]
    fn the_sessions_in_no_workspace_are_counted_and_named() {
        let line = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(ToString::to_string).collect();
            sessions_in_no_row(&names)
        };

        assert_eq!(line(&[]), None);
        assert_eq!(
            line(&["notes"]).as_deref(),
            Some("1 session in no workspace: notes")
        );
        assert_eq!(
            line(&["notes", "scratch"]).as_deref(),
            Some("2 sessions in no workspace: notes, scratch")
        );
    }

    #[test]
    fn an_age_is_the_largest_unit_that_fits_and_a_clock_that_is_ahead_says_now() {
        let now = at("2026-01-10T12:00:00Z");
        let since = |then: &str| age(at(then), now);

        assert_eq!(since("2026-01-10T11:59:01Z"), "now");
        assert_eq!(since("2026-01-10T11:58:00Z"), "2m");
        assert_eq!(since("2026-01-10T10:30:00Z"), "1h");
        assert_eq!(since("2026-01-07T09:00:00Z"), "3d");
        assert_eq!(since("2026-01-10T12:05:00Z"), "now");
    }

    #[test]
    fn a_line_names_the_worktree_that_is_being_adopted_and_counts_several() {
        let line = |adopting: &[&str]| {
            not_adopted(&NotAdoptedView {
                worktrees: 96,
                dot: None,
                adopting: adopting.iter().map(ToString::to_string).collect(),
                by_key: true,
            })
        };

        assert_eq!(line(&[]), "96 not adopted");
        assert_eq!(
            line(&["0.19/fix_retry"]),
            "96 not adopted · adopting 0.19/fix_retry…"
        );
        assert_eq!(line(&["one", "two"]), "96 not adopted · adopting 2…");
    }

    #[test]
    fn only_a_source_that_cannot_be_asked_is_old() {
        let nine = at("2026-01-02T09:00:00Z");

        assert!(!is_old(&forge(SourceStatus::Waiting)));
        assert!(!is_old(&forge(SourceStatus::Current { at: nine })));
        assert!(is_old(&forge(SourceStatus::Old {
            since: nine,
            error: ForgeError::NotSignedIn,
        })));
    }

    #[test]
    fn a_path_is_quoted_for_a_shell_only_when_it_needs_it() {
        assert_eq!(quoted("/work/0.19/fix_retry"), "/work/0.19/fix_retry");
        assert_eq!(quoted("/work/my notes"), "'/work/my notes'");
        assert_eq!(quoted("/work/it's $HOME"), r"'/work/it'\''s $HOME'");
    }

    #[test]
    fn the_last_line_says_how_many_items_are_not_shown_why_and_how_many_of_them_are_unread() {
        let left_out = LeftOut {
            items: 17,
            unread: 4,
            changed_in: ChangedIn::LastWeek,
            selected: false,
        };

        assert_eq!(
            super::left_out(left_out),
            "17 not shown: no change in the last week · 4 unread"
        );
        assert_eq!(
            super::left_out(LeftOut {
                unread: 0,
                ..left_out
            }),
            "17 not shown: no change in the last week"
        );
    }
}
