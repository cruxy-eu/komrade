//! What the dialog says.

use std::path::Path;

use komrade_agents::AgentCli;
use komrade_hq_shell::{Toast, ToastSubject, ToastTone};
use komrade_kernel::{
    BranchName, FactoryName, ItemNumber, Repository, WorkspaceAddress, WorkspaceName,
};
use komrade_workspaces_api::{
    BranchIn, ForgeItem, IssueState, ItemKind, PullRequestState, Standing, StartWorkspaceError,
};

use crate::menu::ListOf;
use crate::preferences::{FirstSession, Model, Told};
use crate::sessions::{StartsFrom, Unfit};
use crate::state::Outcome;

pub(crate) const NEW_FOLDER: &str = "New folder";
pub(crate) const DEFAULT_BRANCH: &str = "default branch";
pub(crate) const NO_BRANCHES_YET: &str = "The branches are not known yet.";
pub(crate) const FOLDERS_NOT_KNOWN: &str = "It is not known which folders there are.";
pub(crate) const NOTHING_FOUND: &str = "Nothing has these words.";

pub(crate) const A_NAME: &str = "A name";
pub(crate) const NO_SUCH_BRANCH: &str = "No branch has this name yet";
pub(crate) const IS_THERE: &str = "This workspace exists already";
pub(crate) const FROM_THE_INPUT: &str = "from the input";

pub(crate) const CREATE: &str = "Create";
pub(crate) const CREATING: &str = "Creating…";
/// While the text of what the workspace starts from is read, before anything is made.
pub(crate) fn reading(item: &ForgeItem) -> &'static str {
    match item.kind {
        ItemKind::PullRequest { .. } => "Reading the pull request…",
        ItemKind::Issue { .. } => "Reading the issue…",
    }
}

pub(crate) const OPEN: &str = "Open workspace";
pub(crate) const START_AGAIN: &str = "Start the session again";

/// What the input takes, while it is empty.
pub(crate) const TAKES: &str = "Name, #1234, branch or link";

/// The same, below it.
pub(crate) const HINT: &str = "A name, a number like #1234, a branch,\n\
     or a GitHub link to a pull request or an issue";

/// Above the command of a plain shell, and in it while there is none.
pub(crate) const RUNS_FIRST: &str = "Runs first, if you want";
pub(crate) const A_COMMAND: &str = "a command";

pub(crate) const MODEL: &str = "Model";
pub(crate) const FIRST_MESSAGE: &str = "First message";
pub(crate) const ONLY_A_NAME: &str = "only a name";
pub(crate) const ONLY_THE_WORKSPACE: &str = "Only the workspace is made.";

/// Why the first session does not start with what is filled in.
pub(crate) fn unfit(why: &Unfit) -> String {
    match why {
        Unfit::Command(error) => error.to_string(),
        Unfit::Message(error) => error.to_string(),
    }
}

pub(crate) const PROJECT_IS: &str = "A project is a directory on this machine for repositories \
     that belong together. komrade makes a workspace in it: a worktree of each repository, on a \
     branch of its own. Each project belongs to a factory, which can have several. No project is \
     declared yet, so there is nowhere to make a workspace.";
pub(crate) const PROJECT_KEEPS: &str = "Your own worktrees stay as they are: the ones in the \
     directory of a project are listed as not adopted, and you choose which to adopt. In your \
     terminal, with names, a directory and a repository of your own:";

/// The command that makes a project in the first of `factories`, or a factory with a project in it when there is none.
pub(crate) fn make_a_project(factories: &[FactoryName]) -> String {
    let add = |factory: &str| {
        format!(
            "komrade project add gadgets --factory {factory} --dir ~/git/gadgets --repo github.com/acme/gadgets"
        )
    };
    match factories {
        [] => format!("komrade factory add acme && {}", add("acme")),
        [first, ..] => add(first.as_str()),
    }
}

pub(crate) fn session(session: FirstSession) -> &'static str {
    match session {
        FirstSession::Claude => "Claude",
        FirstSession::Shell => "Plain shell",
        FirstSession::None => "No session",
    }
}

pub(crate) fn runs(command: &str) -> String {
    format!("runs {command}")
}

pub(crate) fn model(model: Model) -> &'static str {
    match model {
        Model::ItsDefault => "Its default",
        Model::Largest => "Largest",
        Model::Fastest => "Fastest",
    }
}

/// With which model an agent starts, unless that is its own choice.
pub(crate) fn with_model(model: Model) -> Option<&'static str> {
    match model {
        Model::ItsDefault => None,
        Model::Largest => Some("largest model"),
        Model::Fastest => Some("fastest model"),
    }
}

/// What an agent can be told first.
pub(crate) fn told(told: Told, from: StartsFrom<'_>) -> &'static str {
    match (told, from) {
        (Told::Nothing, _) => "Nothing",
        (Told::WhatItStartsFrom, StartsFrom::Item(item)) => match item.kind {
            ItemKind::PullRequest { .. } => "Text of the pull request",
            ItemKind::Issue { .. } => "Text of the issue",
        },
        (Told::WhatItStartsFrom, _) => "What it starts from",
    }
}

/// What an agent gets of what the workspace starts from, or none when that says nothing to do.
pub(crate) fn gets(from: StartsFrom<'_>) -> Option<&'static str> {
    match from {
        StartsFrom::Item(item) => Some(match item.kind {
            ItemKind::PullRequest { .. } => "gets the pull request",
            ItemKind::Issue { .. } => "gets the issue",
        }),
        StartsFrom::Words => Some("gets your words"),
        StartsFrom::Name | StartsFrom::Nothing => None,
    }
}

pub(crate) fn new_workspace(name: &WorkspaceName) -> String {
    format!("New workspace “{name}”")
}

pub(crate) fn new_branch(branch: &BranchName) -> String {
    format!("New branch {branch}")
}

/// Has a forge asked that is switched off, for one number or link.
pub(crate) const ASK_ONCE: &str = "Ask once";

/// The number or the link `input` is with the daemon.
pub(crate) fn looking_up(input: &str) -> String {
    match input.contains("://") {
        true => "Looking up the link…".to_owned(),
        false => format!("Looking up {input}…"),
    }
}

/// Why the number that I typed is no pull request and no issue.
pub(crate) struct NoneFound {
    pub(crate) title: String,
    pub(crate) under: String,
    /// What the line leaves out.
    pub(crate) why: Option<String>,
}

pub(crate) fn none_found(error: &StartWorkspaceError) -> NoneFound {
    let (title, under, why) = match error {
        StartWorkspaceError::NoItem {
            number,
            repositories,
        } => {
            let names: Vec<&str> = repositories.iter().map(Repository::name).collect();
            (
                format!("No #{number} in {}", names.join(" or ")),
                "No pull request and no issue has this number".to_owned(),
                None,
            )
        }
        StartWorkspaceError::NotLookedUp { number, reason } => (
            format!("#{number} cannot be looked up"),
            "Names and branches still work.".to_owned(),
            Some(sentence(reason)),
        ),
        StartWorkspaceError::ForgeSwitchedOff { number, host } => (
            format!("#{number} is not known here"),
            format!("{} is switched off", forge(host)),
            None,
        ),
        other => (
            sentence(&other.to_string()),
            "Names and branches still work.".to_owned(),
            None,
        ),
    };
    NoneFound { title, under, why }
}

/// What the forge on `host` is called.
fn forge(host: &str) -> &str {
    match host {
        "github.com" => "GitHub",
        other => other,
    }
}

/// Under the workspace that is called after a number which is nothing else.
pub(crate) const THE_NUMBER_AS_NAME: &str = "Use the number as the name";

pub(crate) fn of_no_project(repository: &Repository) -> String {
    format!(
        "No project has {}/{}",
        repository.owner(),
        repository.name()
    )
}

pub(crate) const ADD_IT_FIRST: &str = "Add the repository to a project first";

/// Several repositories have the number, and I choose.
pub(crate) fn which_one(count: usize, number: ItemNumber) -> String {
    let count = match count {
        2 => "Two".to_owned(),
        3 => "Three".to_owned(),
        _ => count.to_string(),
    };
    format!("{count} repositories have #{number}. Which one?")
}

/// `Pull request widgets#34`.
fn named(item: &ForgeItem) -> String {
    let kind = match &item.kind {
        ItemKind::Issue { .. } => "Issue",
        ItemKind::PullRequest { .. } => "Pull request",
    };
    format!("{kind} {}", in_short(item))
}

/// `widgets#34`.
fn in_short(item: &ForgeItem) -> String {
    format!("{}#{}", item.repository.name(), item.number)
}

/// What `item` is, how it stands, and whose it is.
pub(crate) fn of_item(item: &ForgeItem) -> String {
    let state = match &item.kind {
        ItemKind::Issue { state } => match state {
            IssueState::Open => "open",
            IssueState::Closed => "closed",
        },
        ItemKind::PullRequest { state, .. } => match state {
            PullRequestState::Open => "open",
            PullRequestState::Draft => "draft",
            PullRequestState::Merged => "merged",
            PullRequestState::Closed => "closed",
        },
    };
    format!("{}, {state}, by {}", named(item), item.author)
}

/// `workspace` is on `item` already.
pub(crate) fn is_already_in(item: &ForgeItem, workspace: &WorkspaceAddress) -> String {
    format!("{} is already in {workspace}", named(item))
}

/// What is done before a branch is checked out: its repository is cloned, or the branch is fetched.
pub(crate) fn done_first(to_clone: &[Repository], stands: &[BranchIn]) -> Option<String> {
    if !to_clone.is_empty() {
        return Some(cloned_first(to_clone));
    }
    let is_missing = stands.iter().any(|it| it.standing == Standing::NotFetched);
    is_missing.then(|| "The branch is fetched first.".to_owned())
}

/// That a branch which is checked out lacks commits that `origin` has.
pub(crate) fn behind(stands: &[BranchIn]) -> Option<String> {
    stands.iter().find_map(|it| match it.standing {
        Standing::Both { behind, .. } if behind > 0 => Some(format!(
            "your {}, {} behind origin",
            it.branch,
            commits(behind)
        )),
        _ => None,
    })
}

/// A branch that is checked out as the clone has it, with where that is behind its remote.
pub(crate) fn branch_in(repositories: &[Repository], stands: &[BranchIn]) -> String {
    let behind = |repository: &Repository| {
        let it = stands.iter().find(|it| it.repository == *repository)?;
        match it.standing {
            Standing::Both { behind: 0, .. }
            | Standing::NotOnOrigin
            | Standing::OnOriginAlone
            | Standing::NotFetched => None,
            Standing::Both { behind, .. } => Some(format!("{} behind origin", commits(behind))),
        }
    };
    let named = repositories.iter().map(|it| match behind(it) {
        Some(behind) => format!("{} ({behind})", it.name()),
        None => it.name().to_owned(),
    });
    let named: Vec<String> = named.collect();
    format!("Branch in {}", listed(named.iter().map(String::as_str)))
}

/// What a new branch starts from in each of `repositories`: `release/0.19 of origin`. What it is in one that is cloned
/// first is not known. None when the base branch above says it all: they start from one branch, with no commits of mine
/// that `origin` does not have.
pub(crate) fn starts_from(
    starts_from: &[BranchIn],
    repositories: &[Repository],
    to_clone: &[Repository],
) -> Option<String> {
    if starts_from.is_empty() {
        return None;
    }
    let mut said: Vec<(String, Vec<&str>)> = Vec::new();
    for repository in repositories.iter().filter(|it| !to_clone.contains(it)) {
        let of = starts_from.iter().find(|it| it.repository == *repository);
        let base = of.map_or_else(|| format!("the {DEFAULT_BRANCH}"), base);
        match said.iter_mut().find(|(it, _)| *it == base) {
            Some((_, names)) => names.push(repository.name()),
            None => said.push((base, vec![repository.name()])),
        }
    }
    if let [(base, _)] = said.as_slice() {
        let is_mine = starts_from.iter().any(|it| !is_of_origin(it.standing));
        return is_mine.then(|| base.clone());
    }
    let said = said.into_iter();
    let said = said.map(|(base, names)| format!("{base} in {}", listed(names.into_iter())));
    Some(said.collect::<Vec<_>>().join("; "))
}

/// Whether a new branch starts from the one of `origin`: the one here has no commits of its own.
fn is_of_origin(standing: Standing) -> bool {
    matches!(
        standing,
        Standing::OnOriginAlone | Standing::Both { ahead: 0, .. }
    )
}

/// Which of the two branches of one name a new one starts from: the daemon takes the one of `origin`, unless the one
/// here has commits of its own.
fn base(of: &BranchIn) -> String {
    let branch = &of.branch;
    match of.standing {
        Standing::OnOriginAlone | Standing::Both { ahead: 0, .. } => format!("{branch} of origin"),
        Standing::NotOnOrigin => format!("your {branch}, which is not on origin"),
        Standing::NotFetched => format!("{branch}, which is not fetched yet"),
        Standing::Both { ahead, behind: 0 } => {
            format!("your {branch}, {} ahead of origin", commits(ahead))
        }
        Standing::Both { ahead, behind } => format!(
            "your {branch}, {} ahead of origin and {behind} behind",
            commits(ahead)
        ),
    }
}

fn commits(count: usize) -> String {
    match count {
        1 => "1 commit".to_owned(),
        _ => format!("{count} commits"),
    }
}

/// A branch is checked out once: `path` is where it is, outside every workspace.
pub(crate) fn checked_out_at(path: &Path) -> String {
    format!(
        "Checked out at {}. Adopt that worktree, with U in the list.",
        path.display()
    )
}

pub(crate) fn new_in(repositories: &[Repository]) -> String {
    format!("new in {}", self::repositories(repositories))
}

pub(crate) fn checked_out_in(repositories: &[Repository]) -> String {
    format!("checked out in {}", self::repositories(repositories))
}

pub(crate) fn asks(menu: ListOf) -> &'static str {
    match menu {
        ListOf::Project => "Search, or name a new folder",
        ListOf::Base => "Search branches",
    }
}

pub(crate) fn more_lines(count: usize) -> String {
    format!("{count} more. Type to find one.")
}

pub(crate) fn in_repositories<'a>(names: impl Iterator<Item = &'a str>) -> String {
    format!("in {}", listed(names))
}

/// `gizmos`, `gizmos and widgets`, `gadgets, gizmos and widgets`.
fn listed<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<&str> = names.collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

pub(crate) fn repositories(repositories: &[Repository]) -> String {
    listed(repositories.iter().map(Repository::name))
}

pub(crate) fn cloned_first(to_clone: &[Repository]) -> String {
    let verb = if to_clone.len() == 1 { "is" } else { "are" };
    format!(
        "{} {verb} cloned first, which may take minutes.",
        repositories(to_clone)
    )
}

/// `reason`, which others write as a part of a sentence, as one of its own.
pub(crate) fn sentence(reason: &str) -> String {
    let mut letters = reason.chars();
    let Some(first) = letters.next() else {
        return String::new();
    };
    let mut sentence: String = first.to_uppercase().chain(letters).collect();
    if !sentence.ends_with(['.', '…']) {
        sentence.push('.');
    }
    sentence
}

/// What is there after a failure half way, why the rest is not, and how to go on.
pub(crate) struct HalfWay {
    pub(crate) title: String,
    pub(crate) reason: String,
    pub(crate) go_on: String,
}

/// What to say of `outcome`, or none when it left nothing or everything. `not_told` is what its agent was not told.
pub(crate) fn half_way(outcome: &Outcome, not_told: Option<&NotTold>) -> Option<HalfWay> {
    match outcome {
        Outcome::Unfinished { workspace, reason } => Some(HalfWay {
            title: format!("{workspace} is there, and not all of its worktrees"),
            reason: sentence(reason),
            go_on: "The daemon tries to finish it by itself, at the latest when it starts again. Or remove the workspace, \
                    and create it anew under another name."
                .to_owned(),
        }),
        Outcome::SessionNotStarted {
            workspace, reason, ..
        } => Some(HalfWay {
            title: format!("{workspace} is made, and its session did not start"),
            reason: sentence(reason),
            go_on: "Start the session again, or go to the workspace as it is.".to_owned(),
        }),
        Outcome::SessionNotAnswered { workspace, reason } => Some(HalfWay {
            title: format!("{workspace} is made, and it is not known whether its session started"),
            reason: match not_told {
                Some(not_told) => format!("{} {}", sentence(reason), not_told.if_it_started()),
                None => sentence(reason),
            },
            go_on: "Go to the workspace: its card says which sessions it has.".to_owned(),
        }),
        Outcome::CommandNotStarted {
            workspace, reason, ..
        } => Some(HalfWay {
            title: format!("{workspace} is made, and its command was not started"),
            reason: format!("Its session runs with a plain shell: {}", sentence(reason)),
            go_on: "Go to the workspace, whose session is open there, and type the command."
                .to_owned(),
        }),
        Outcome::CommandNotKnown {
            workspace, reason, ..
        } => Some(HalfWay {
            title: format!("{workspace} is made, and it is not known whether its command started"),
            reason: sentence(reason),
            go_on: "Go to the workspace, whose session is open there, and look whether the command ran before you type \
                    it."
                .to_owned(),
        }),
        Outcome::AgentNotStarted {
            workspace, reason, ..
        } => Some(HalfWay {
            title: format!("{workspace} is made, and Claude did not start"),
            reason: format!("Its session runs with a plain shell: {}", sentence(reason)),
            go_on: AgentCli::Claude.by_hand(),
        }),
        Outcome::Made { .. } | Outcome::NotMade { .. } | Outcome::NotAnswered { .. } => None,
    }
}

/// The toast about a workspace that ended other than I asked, once its dialog is closed. `not_told` is what its agent was
/// not told.
pub(crate) fn toast(
    workspace: &WorkspaceAddress,
    outcome: &Outcome,
    not_told: Option<&NotTold>,
) -> Option<Toast> {
    let (tone, title, reason) = match outcome {
        Outcome::Made { .. } => return None,
        Outcome::NotMade { reason } => (
            ToastTone::Failed,
            format!("{workspace} was not made"),
            sentence(reason),
        ),
        Outcome::NotAnswered { reason } => (
            ToastTone::Failed,
            format!("It is not known whether {workspace} was made"),
            match not_told {
                Some(not_told) => format!("{} {}", sentence(reason), not_told.if_it_started()),
                None => sentence(reason),
            },
        ),
        Outcome::Unfinished { .. }
        | Outcome::SessionNotStarted { .. }
        | Outcome::SessionNotAnswered { .. }
        | Outcome::CommandNotStarted { .. }
        | Outcome::CommandNotKnown { .. }
        | Outcome::AgentNotStarted { .. } => {
            let said = half_way(outcome, not_told)?;
            (
                ToastTone::Failed,
                said.title,
                format!("{} {}", said.reason, said.go_on),
            )
        }
    };
    Some(Toast {
        about: ToastSubject::new(format!("start:{workspace}")),
        tone,
        title,
        reason,
        button: None,
    })
}

/// What an agent that starts on an item is not told of its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NotTold {
    /// As in "Claude started without the text of widgets#34".
    starts: String,
    why: String,
}

impl NotTold {
    /// Nothing of the text, for `reason`.
    pub(crate) fn text(item: &ForgeItem, reason: &str) -> Self {
        Self {
            starts: format!("without the text of {}", in_short(item)),
            why: format!(
                "{} It was told the number and the title alone.",
                sentence(reason)
            ),
        }
    }

    /// The beginning of the text at most.
    pub(crate) fn whole_text(item: &ForgeItem) -> Self {
        Self {
            starts: format!("without the whole text of {}", in_short(item)),
            why: format!(
                "It is too long, or a comment in it is never closed. Claude was told to read the rest on {}.",
                item.repository.host()
            ),
        }
    }

    /// While it is not known whether the agent started.
    fn if_it_started(&self) -> String {
        let Self { starts, why } = self;
        format!("If Claude started, it did so {starts}. {why}")
    }

    /// Once the agent started in `workspace`.
    pub(crate) fn toast(self, workspace: &WorkspaceAddress) -> Toast {
        Toast {
            about: ToastSubject::new(format!("text:{workspace}")),
            tone: ToastTone::Warning,
            title: format!("Claude started {}", self.starts),
            reason: self.why,
            button: None,
        }
    }
}

pub(crate) fn not_answered(reason: &str, not_told: Option<&NotTold>) -> String {
    let said = format!(
        "Whether it was made is not known: {} Create it again: the name stays, so no second one is made.",
        sentence(reason)
    );
    match not_told {
        Some(not_told) => format!("{said} {}", not_told.if_it_started()),
        None => said,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_that_is_not_looked_up_says_only_the_reason_that_is_known() {
        let none = none_found(&StartWorkspaceError::NotLookedUp {
            number: komrade_kernel::ItemNumber::new(13).expect("a number"),
            reason: "not signed in to the forge".to_owned(),
        });
        assert_eq!(none.under, "Names and branches still work.");
        assert_eq!(none.why.as_deref(), Some("Not signed in to the forge."));
    }

    #[test]
    fn a_reason_starts_as_a_sentence_does() {
        assert_eq!(sentence("the disk is full"), "The disk is full.");
        assert_eq!(sentence("`main` is taken."), "`main` is taken.");
        assert_eq!(sentence(""), "");
    }

    #[test]
    fn a_base_is_said_as_it_is_used_and_a_branch_behind_its_remote_says_so() {
        let [gizmos, widgets]: [Repository; 2] =
            ["gizmos", "widgets"].map(|it| format!("example.com/acme/{it}").parse().unwrap());
        let both = [gizmos.clone(), widgets.clone()];
        let on = |repository: &Repository, standing| BranchIn {
            repository: repository.clone(),
            branch: "release/0.19".parse().unwrap(),
            standing,
        };
        let old = Standing::Both {
            ahead: 0,
            behind: 3,
        };
        let mine = Standing::Both {
            ahead: 1,
            behind: 2,
        };
        let from = |bases: &[BranchIn], to_clone: &[Repository]| {
            starts_from(bases, &both, to_clone).unwrap_or_default()
        };

        assert_eq!(starts_from(&[], &both, &[]), None);
        let of_origin = [on(&gizmos, Standing::OnOriginAlone), on(&widgets, old)];
        assert_eq!(starts_from(&of_origin, &both, &[]), None);
        assert_eq!(
            from(&[on(&gizmos, mine), on(&widgets, mine)], &[]),
            "your release/0.19, 1 commit ahead of origin and 2 behind"
        );
        assert_eq!(
            from(&of_origin[..1], &[]),
            "release/0.19 of origin in gizmos; the default branch in widgets"
        );
        assert_eq!(
            from(&[on(&gizmos, mine)], &[]),
            "your release/0.19, 1 commit ahead of origin and 2 behind in gizmos; the default \
             branch in widgets"
        );
        let cloned = std::slice::from_ref(&widgets);
        assert_eq!(
            from(&[on(&gizmos, Standing::NotOnOrigin)], cloned),
            "your release/0.19, which is not on origin"
        );
        assert_eq!(
            branch_in(
                &both,
                &[on(&gizmos, old), on(&widgets, Standing::NotOnOrigin)]
            ),
            "Branch in gizmos (3 commits behind origin) and widgets"
        );
    }

    #[test]
    fn several_names_are_listed_as_i_would_say_them() {
        assert_eq!(listed(["gizmos"].into_iter()), "gizmos");
        assert_eq!(
            listed(["gadgets", "gizmos", "widgets"].into_iter()),
            "gadgets, gizmos and widgets"
        );
    }
}
