//! What the window shows of the dialog, as plain values.

use komrade_workspaces_api::Proposal;

use crate::menu::{self, MenuOf};
use crate::places::{self, Places};
use crate::preferences::{FirstSession, Repositories};
use crate::state::{Dialog, Field, Form, Outcome, Stage};
use crate::words;

/// What the dialog shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartView {
    /// The daemon did not say yet which projects there are.
    Reading,
    /// Nobody says which projects there are, and why.
    Unavailable {
        reason: String,
    },
    /// There is no project to make a workspace in.
    NoProject(NoProjectView),
    Form(Box<FormView>),
}

/// What a project is, and how I make one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoProjectView {
    pub is: &'static str,
    pub keeps: &'static str,
    /// The command that makes one, which I can copy.
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormView {
    pub project: String,
    /// Its repositories, when it has several.
    pub repositories: Vec<RepositoryView>,
    /// None when it is in no folder.
    pub folder: Option<String>,
    pub base: BaseView,
    pub input: String,
    /// What the input takes, while it is empty.
    pub takes: &'static str,
    pub results: ResultsView,
    /// What will be made, or none while nothing is chosen.
    pub makes: Option<MadeView>,
    pub session: MenuLine,
    /// What the first session runs, when that is a command.
    pub command: Option<CommandView>,
    pub advanced: Option<AdvancedView>,
    /// Why nothing was made.
    pub problem: Option<String>,
    /// What is there after a failure half way. It takes the place of what can be filled in.
    pub half_way: Option<HalfWayView>,
    pub button: ButtonView,
    /// Where the keys are, while no list is open.
    pub field: Field,
    pub menu: Option<MenuView>,
}

/// A repository of the project, which one click leaves out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryView {
    pub name: String,
    /// Whether the new workspace touches it.
    pub is_taken: bool,
    /// Whether it is the only one that is taken, which stays.
    pub is_last: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandView {
    pub command: String,
    /// What it is, while it is empty.
    pub takes: &'static str,
}

/// The branch that a new one starts from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaseView {
    /// The daemon did not say yet which one.
    Reading,
    /// The daemon did not say it. It is asked again, unless it refused.
    NotKnown,
    /// I can choose another one.
    Chosen(String),
    /// The branch is there already, and is checked out as it is.
    AsItIs,
}

/// What my words were read as.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResultsView {
    pub lines: Vec<ResultLine>,
    /// Why there are none.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultLine {
    pub symbol: Symbol,
    pub title: String,
    pub under: String,
    pub is_chosen: bool,
}

/// The workspace that will be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadeView {
    pub workspace: String,
    pub branch: String,
    /// Where that branch is made or checked out.
    pub in_repositories: String,
    /// What a new one starts from, when that is not the default branch everywhere.
    pub from: Option<String>,
    /// What is done first.
    pub first: Option<String>,
}

/// The name and the branch, when I want others than are proposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvancedView {
    pub name: String,
    pub branch: String,
    /// What they are when I leave them empty.
    pub proposed_name: String,
    pub proposed_branch: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HalfWayView {
    pub title: String,
    pub reason: String,
    pub go_on: &'static str,
    /// Whether the button does something else than going to the workspace, which a second one then does.
    pub second_button: Option<&'static str>,
}

/// The button that I press last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonView {
    /// There is nothing to do yet.
    Off(&'static str),
    On(&'static str),
    /// It is being done.
    Running(&'static str),
}

/// A list that is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuView {
    pub of: MenuOf,
    /// What its search says while it is empty.
    pub asks: &'static str,
    pub query: String,
    pub lines: Vec<MenuLine>,
    /// What is said under the lines.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuLine {
    /// What stands above it: the factory of the projects from here on.
    pub heading: Option<String>,
    pub symbol: Option<Symbol>,
    pub label: String,
    pub hint: String,
    /// Whether it is what is chosen now.
    pub is_chosen: bool,
    /// Whether the keys are at it.
    pub is_at: bool,
    /// Whether it is a name out of git, which is drawn as code.
    pub is_name: bool,
}

impl MenuLine {
    pub(crate) fn of(label: String) -> Self {
        Self {
            label,
            ..Self::default()
        }
    }
}

/// What stands before a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbol {
    New,
    Folder,
    Branch,
    Workspace,
    Shell,
    Nothing,
}

impl Symbol {
    pub(crate) fn of(session: FirstSession) -> Self {
        match session {
            FirstSession::Shell | FirstSession::Command => Self::Shell,
            FirstSession::None => Self::Nothing,
        }
    }
}

pub(crate) fn of(dialog: &Dialog, places: Option<&Places>) -> StartView {
    let Some(form) = &dialog.form else {
        return match (&dialog.no_places, places) {
            (Some(reason), _) => StartView::Unavailable {
                reason: words::sentence(reason),
            },
            (None, Some(places)) => StartView::NoProject(NoProjectView {
                is: words::PROJECT_IS,
                keeps: words::PROJECT_KEEPS,
                command: words::make_a_project(&places.factories),
            }),
            (None, None) => StartView::Reading,
        };
    };
    let empty = Places::default();
    let session = MenuLine {
        symbol: Some(Symbol::of(form.session)),
        hint: words::session_does(form.session).to_owned(),
        ..MenuLine::of(words::session(form.session).to_owned())
    };
    let results = results(dialog, form);
    // It is said once, when it is also why there are no results.
    let no_branches = dialog.no_branches.as_ref().map(|it| it.reason().to_owned());
    let not_read = no_branches.or_else(|| dialog.no_places.clone());
    let problem = dialog.problem.clone().or(not_read);
    let problem = problem
        .map(|it| words::sentence(&it))
        .filter(|it| results.note.as_ref() != Some(it));
    StartView::Form(Box::new(FormView {
        project: form.project.to_string(),
        repositories: repositories(&form.repositories),
        folder: (!form.folders.is_empty()).then(|| places::path(&form.folders)),
        base: base(dialog, form),
        input: form.input.clone(),
        takes: words::TAKES,
        results,
        makes: dialog.chosen().and_then(makes),
        session,
        command: (form.session == FirstSession::Command).then(|| CommandView {
            command: form.command.clone(),
            takes: words::A_COMMAND,
        }),
        advanced: dialog.shows_advanced.then(|| advanced(dialog, form)),
        problem,
        half_way: match &dialog.stage {
            Stage::HalfWay(outcome) => half_way(outcome),
            Stage::Filling | Stage::Making { .. } => None,
        },
        button: button(dialog),
        field: dialog.field,
        menu: dialog
            .menu
            .as_ref()
            .map(|it| menu::view(it, form, places.unwrap_or(&empty))),
    }))
}

fn repositories(repositories: &Repositories) -> Vec<RepositoryView> {
    let all = repositories.all();
    if all.len() < 2 {
        return Vec::new();
    }
    let taken = repositories.taken();
    let named = |name: &str| all.iter().filter(|it| it.name() == name).count();
    all.iter()
        .map(|repository| {
            let is_taken = taken.contains(repository);
            RepositoryView {
                name: match named(repository.name()) {
                    1 => repository.name().to_owned(),
                    _ => repository.to_string(),
                },
                is_taken,
                is_last: is_taken && taken.len() == 1,
            }
        })
        .collect()
}

fn base(dialog: &Dialog, form: &Form) -> BaseView {
    if dialog.starts_on_one_that_is_there() {
        return BaseView::AsItIs;
    }
    if form.branches.is_none() {
        return match dialog.no_branches {
            Some(_) => BaseView::NotKnown,
            None => BaseView::Reading,
        };
    }
    let base = form.base().map(|it| it.to_string());
    BaseView::Chosen(base.unwrap_or_else(|| words::DEFAULT_BRANCH.to_owned()))
}

/// What was proposed last. It stays until the answer for what I typed since is there, so the lines do not flicker, and
/// the answer for a text that I typed on from is never shown.
fn results(dialog: &Dialog, form: &Form) -> ResultsView {
    let note = |note: String| ResultsView {
        note: Some(words::sentence(&note)),
        ..ResultsView::default()
    };
    match form.proposal() {
        Err(reason) => return note(reason),
        Ok(None) => return ResultsView::default(),
        Ok(Some(_)) => {}
    }
    let Some(proposed) = &dialog.proposed else {
        return ResultsView::default();
    };
    match &proposed.answer {
        Err(no_answer) => note(no_answer.reason().to_owned()),
        Ok(proposals) => ResultsView {
            lines: proposals
                .iter()
                .enumerate()
                .map(|(at, proposal)| line(proposal, form, at == proposed.at))
                .collect(),
            note: None,
        },
    }
}

fn line(proposal: &Proposal, form: &Form, is_chosen: bool) -> ResultLine {
    let (symbol, title, under) = match proposal {
        // One that reads as I typed it is a branch, and any other is named after my words.
        Proposal::New { branch, .. }
            if branch.as_str() == form.input.trim() && branch.as_str().contains('/') =>
        {
            (
                Symbol::Branch,
                words::new_branch(branch),
                words::NO_SUCH_BRANCH.to_owned(),
            )
        }
        Proposal::New { workspace, .. } => (
            Symbol::New,
            words::new_workspace(&workspace.name),
            words::A_NAME.to_owned(),
        ),
        Proposal::Checkout {
            branch,
            repositories,
            stands,
            ..
        } => (
            Symbol::Branch,
            branch.to_string(),
            words::branch_in(repositories, stands),
        ),
        Proposal::Open { workspace, .. } => (
            Symbol::Workspace,
            workspace.to_string(),
            words::IS_THERE.to_owned(),
        ),
        Proposal::CheckedOutAt { branch, path } => (
            Symbol::Branch,
            branch.to_string(),
            words::checked_out_at(path),
        ),
    };
    ResultLine {
        symbol,
        title,
        under,
        is_chosen,
    }
}

fn makes(proposal: &Proposal) -> Option<MadeView> {
    match proposal {
        Proposal::New {
            workspace,
            branch,
            repositories,
            to_clone,
            starts_from,
        } => Some(MadeView {
            workspace: workspace.to_string(),
            branch: branch.to_string(),
            in_repositories: words::new_in(repositories),
            from: words::starts_from(starts_from, repositories, to_clone),
            first: (!to_clone.is_empty()).then(|| words::cloned_first(to_clone)),
        }),
        Proposal::Checkout {
            workspace,
            branch,
            repositories,
            ..
        } => Some(MadeView {
            workspace: workspace.to_string(),
            branch: branch.to_string(),
            in_repositories: words::checked_out_in(repositories),
            from: None,
            first: None,
        }),
        Proposal::Open { .. } | Proposal::CheckedOutAt { .. } => None,
    }
}

fn advanced(dialog: &Dialog, form: &Form) -> AdvancedView {
    let (name, branch) = match dialog.chosen() {
        Some(
            Proposal::New {
                workspace, branch, ..
            }
            | Proposal::Checkout {
                workspace, branch, ..
            },
        ) => (workspace.name.to_string(), branch.to_string()),
        _ => (
            words::FROM_THE_INPUT.to_owned(),
            words::FROM_THE_INPUT.to_owned(),
        ),
    };
    AdvancedView {
        name: form.name.clone(),
        branch: form.branch.clone(),
        proposed_name: name,
        proposed_branch: branch,
    }
}

fn can_start_again(outcome: &Outcome) -> bool {
    matches!(
        outcome,
        Outcome::SessionNotStarted {
            directory: Some(_),
            ..
        }
    )
}

fn half_way(outcome: &Outcome) -> Option<HalfWayView> {
    words::half_way(outcome).map(|said| HalfWayView {
        title: said.title,
        reason: said.reason,
        go_on: said.go_on,
        second_button: can_start_again(outcome).then_some(words::OPEN),
    })
}

fn button(dialog: &Dialog) -> ButtonView {
    match &dialog.stage {
        Stage::Making { .. } => ButtonView::Running(words::CREATING),
        Stage::HalfWay(outcome) if can_start_again(outcome) => ButtonView::On(words::START_AGAIN),
        Stage::HalfWay(_) => ButtonView::On(words::OPEN),
        Stage::Filling => match dialog.chosen() {
            Some(Proposal::Open { .. }) => ButtonView::On(words::OPEN),
            Some(Proposal::New { .. } | Proposal::Checkout { .. }) => ButtonView::On(words::CREATE),
            None if dialog.creates_once_proposed => ButtonView::Off(words::CREATING),
            Some(Proposal::CheckedOutAt { .. }) | None => ButtonView::Off(words::CREATE),
        },
    }
}
