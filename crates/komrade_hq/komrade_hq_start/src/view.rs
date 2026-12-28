//! What the window shows of the dialog, as plain values.

use komrade_hq_shell::Timestamp;
use komrade_workspaces_api::{ForgeItem, ItemKind, Proposal, Proposals, StartWorkspaceError};

use crate::menu::{self, ListOf, Menu};
use crate::places::Places;
use crate::preferences::{FirstSession, Setting};
use crate::sessions::{self, StartsFrom};
use crate::state::{Dialog, Field, Form, NoAnswer, Outcome, Stage};
use crate::words::{self, NotTold};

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
    /// The project with the folder in it, as one path: `platform/0.19`, or `platform` for no folder.
    pub project: String,
    pub base: BaseView,
    pub input: String,
    /// What the input takes, while it is empty.
    pub takes: &'static str,
    pub results: ResultsView,
    /// What will be made, or none while nothing is chosen.
    pub makes: Option<MadeView>,
    /// Who starts first, and with what.
    pub session: MenuLine,
    pub advanced: Option<AdvancedView>,
    /// Why nothing was made.
    pub problem: Option<String>,
    /// What is there after a failure half way. It takes the place of what can be filled in.
    pub half_way: Option<HalfWayView>,
    pub button: ButtonView,
    /// Where the keys are, while no list is open.
    pub field: Field,
    pub menu: Option<MenuView>,
    /// The list of who starts first, while that is open.
    pub sessions: Option<SessionsView>,
}

/// The list of who starts first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionsView {
    pub sessions: Vec<(FirstSession, MenuLine)>,
    /// What the one that is chosen starts with.
    pub beside: BesideView,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BesideView {
    Agent(Vec<(Setting, MenuLine)>),
    Command(CommandView),
    /// Nobody starts, which this says.
    Nothing(&'static str),
}

/// What a plain shell runs first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandView {
    pub caption: &'static str,
    pub command: String,
    /// What it is, while it is empty.
    pub takes: &'static str,
    pub has_the_keys: bool,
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
    /// It is the branch of a pull request, which goes into this one.
    GoesInto(String),
}

/// What my words were read as.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResultsView {
    pub lines: Vec<ResultLine>,
    /// Why there are none, or what I should know of them.
    pub note: Option<String>,
    /// What can be typed, while nothing is.
    pub hint: Option<&'static str>,
    /// Said above the lines when several repositories have the number that I typed.
    pub which_one: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResultLine {
    pub symbol: Symbol,
    pub title: String,
    pub under: String,
    /// When that was so, when it is not known how it is now.
    pub as_of: Option<Timestamp>,
    pub is_chosen: bool,
    /// Whether it only says something, and cannot be chosen.
    pub is_dull: bool,
    /// More about it, for the mouse over it.
    pub why: Option<String>,
    /// What its button says, which has a forge asked that is switched off.
    pub asks_once: Option<&'static str>,
}

/// The workspace that will be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadeView {
    pub workspace: String,
    pub branch: String,
    /// Where that branch is made or checked out.
    pub in_repositories: String,
    /// What a new one starts from, when the base branch does not say it all.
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
    pub go_on: String,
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
    pub of: ListOf,
    /// What its search says while it is empty.
    pub asks: &'static str,
    pub query: String,
    pub lines: Vec<MenuLine>,
    /// What is said under the lines.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuLine {
    /// What stands above it: the factory of the projects from here on, or that what follows is a new folder.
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Symbol {
    New,
    /// A name that I typed, of a workspace or of a branch that is not there yet.
    #[default]
    Name,
    Folder,
    Branch,
    Workspace,
    PullRequest,
    Issue,
    /// Something that is not there, or not known.
    Alert,
    Claude,
    Shell,
    Nothing,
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
    let from = StartsFrom::of(&form.input, dialog.chosen_item());
    let results = results(dialog, form);
    // It is said once, when it is also why there are no results.
    let no_branches = dialog.no_branches.as_ref().map(|it| it.reason().to_owned());
    let not_read = no_branches.or_else(|| dialog.no_places.clone());
    let problem = dialog.problem.clone().or(not_read);
    let problem = problem
        .map(|it| words::sentence(&it))
        .filter(|it| results.note.as_ref() != Some(it));
    StartView::Form(Box::new(FormView {
        project: form.place.path(),
        base: base(dialog, form),
        input: form.input.clone(),
        takes: words::TAKES,
        results,
        makes: dialog.current_one().and_then(makes),
        session: sessions::chosen(form, from),
        advanced: dialog.shows_advanced.then(|| advanced(dialog, form)),
        problem,
        half_way: match &dialog.stage {
            Stage::HalfWay(outcome) => half_way(outcome, dialog.not_told.as_ref()),
            Stage::Filling | Stage::Making(_) => None,
        },
        button: button(dialog),
        field: dialog.field,
        menu: match &dialog.menu {
            Some(Menu::List(list)) => Some(menu::view(list, form, places.unwrap_or(&empty))),
            Some(Menu::Sessions(_)) | None => None,
        },
        sessions: match dialog.menu {
            Some(Menu::Sessions(at)) => Some(sessions::view(at, form, from)),
            Some(Menu::List(_)) | None => None,
        },
    }))
}

fn base(dialog: &Dialog, form: &Form) -> BaseView {
    if dialog.starts_on_one_that_is_there() {
        let item = dialog.current_one().and_then(Proposal::item);
        return match item.map(|it| &it.kind) {
            Some(ItemKind::PullRequest { base, .. }) => BaseView::GoesInto(base.to_string()),
            _ => BaseView::AsItIs,
        };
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
        Ok(None) => {
            return ResultsView {
                hint: form.input.trim().is_empty().then_some(words::HINT),
                ..ResultsView::default()
            };
        }
        Ok(Some(_)) => {}
    }
    let names_an_item = form.names_an_item();
    if names_an_item && dialog.proposed_for_the_input().is_none() {
        return note(words::looking_up(form.input.trim()));
    }
    let Some(proposed) = &dialog.proposed else {
        return ResultsView::default();
    };
    match &proposed.answer {
        // Without a daemon nothing else is proposed either.
        Err(NoAnswer::NotNow { reason }) => note(reason.clone()),
        Err(NoAnswer::OfNoProject { repository, .. }) => ResultsView {
            lines: vec![ResultLine {
                symbol: Symbol::Alert,
                title: words::of_no_project(repository),
                under: words::ADD_IT_FIRST.to_owned(),
                is_dull: true,
                ..ResultLine::default()
            }],
            ..ResultsView::default()
        },
        Err(refused) => note(refused.reason().to_owned()),
        Ok(Proposals { proposals, refused }) => ResultsView {
            lines: proposals
                .iter()
                .enumerate()
                .map(|(at, proposal)| line(proposal, dialog, form, Some(at) == proposed.at))
                .collect(),
            // Words are more than one thing to choose from by themselves.
            which_one: names_an_item.then(|| which_one(proposals)).flatten(),
            note: match proposed.one() {
                Some(chosen) => why_not(chosen),
                None => refused.as_ref().map(|it| words::sentence(&it.to_string())),
            },
            hint: None,
        },
    }
}

/// The question which one I mean, when several repositories have the number that I typed.
fn which_one(proposals: &[Proposal]) -> Option<String> {
    let items: Vec<&ForgeItem> = proposals.iter().filter_map(Proposal::item).collect();
    match items.as_slice() {
        [first, _, ..] => Some(words::which_one(items.len(), first.number)),
        _ => None,
    }
}

/// Why nothing is made of the pull request or the issue `chosen`.
fn why_not(chosen: &Proposal) -> Option<String> {
    match (chosen, chosen.makes()) {
        (Proposal::Refused { error, .. }, _) => Some(words::sentence(&error.to_string())),
        (Proposal::OfItem { .. }, Some(Proposal::CheckedOutAt { path, .. })) => {
            Some(words::checked_out_at(path))
        }
        _ => None,
    }
}

/// What says that the number is no pull request and no issue, as far as is known.
fn none_found(error: &StartWorkspaceError, dialog: &Dialog) -> ResultLine {
    let said = words::none_found(error);
    ResultLine {
        symbol: Symbol::Alert,
        title: said.title,
        under: said.under,
        why: said.why,
        is_dull: true,
        asks_once: dialog.can_ask_once().map(|_| words::ASK_ONCE),
        ..ResultLine::default()
    }
}

fn line(proposal: &Proposal, dialog: &Dialog, form: &Form, is_chosen: bool) -> ResultLine {
    let is_the_number = dialog
        .proposed_for_the_input()
        .is_some_and(|it| it.none_found().is_some());
    let (symbol, title, under) = match proposal {
        // One that reads as I typed it is a branch, and any other is named after my words.
        Proposal::New { branch, .. }
            if branch.as_str() == form.input.trim() && branch.as_str().contains('/') =>
        {
            (
                Symbol::Name,
                words::new_branch(branch),
                words::NO_SUCH_BRANCH.to_owned(),
            )
        }
        Proposal::New { workspace, .. } => (
            Symbol::Name,
            words::new_workspace(&workspace.name),
            match is_the_number {
                true => words::THE_NUMBER_AS_NAME.to_owned(),
                false => words::A_NAME.to_owned(),
            },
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
        Proposal::OfItem { item, .. } | Proposal::Refused { item, .. } => {
            if let Some(Proposal::Open { workspace, .. }) = proposal.makes() {
                return ResultLine {
                    symbol: Symbol::Workspace,
                    title: item.title.clone(),
                    under: words::is_already_in(item, workspace),
                    is_chosen,
                    ..ResultLine::default()
                };
            }
            let symbol = match item.kind {
                ItemKind::PullRequest { .. } => Symbol::PullRequest,
                ItemKind::Issue { .. } => Symbol::Issue,
            };
            (symbol, item.title.clone(), words::of_item(item))
        }
        Proposal::NoneFound { error } => return none_found(error, dialog),
    };
    ResultLine {
        as_of: proposal.item().and_then(|item| item.as_of),
        symbol,
        title,
        under,
        is_chosen,
        ..ResultLine::default()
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
            to_clone,
            stands,
        } => Some(MadeView {
            workspace: workspace.to_string(),
            branch: branch.to_string(),
            in_repositories: words::checked_out_in(repositories),
            from: None,
            first: words::done_first(to_clone, stands),
        }),
        Proposal::OfItem { makes: made, .. } => {
            let mut view = makes(made)?;
            // Its line says what it is, and not how its branch stands.
            if let Proposal::Checkout { stands, .. } = &**made {
                view.from = words::behind(stands);
            }
            Some(view)
        }
        Proposal::Open { .. }
        | Proposal::CheckedOutAt { .. }
        | Proposal::Refused { .. }
        | Proposal::NoneFound { .. } => None,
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

fn half_way(outcome: &Outcome, not_told: Option<&NotTold>) -> Option<HalfWayView> {
    words::half_way(outcome, not_told).map(|said| HalfWayView {
        title: said.title,
        reason: said.reason,
        go_on: said.go_on,
        second_button: can_start_again(outcome).then_some(words::OPEN),
    })
}

fn button(dialog: &Dialog) -> ButtonView {
    match &dialog.stage {
        Stage::Making(making) => ButtonView::Running(match making.item_that_is_read() {
            Some(item) => words::reading(item),
            None => words::CREATING,
        }),
        Stage::HalfWay(outcome) if can_start_again(outcome) => ButtonView::On(words::START_AGAIN),
        Stage::HalfWay(_) => ButtonView::On(words::OPEN),
        Stage::Filling => match dialog.chosen() {
            Some(Proposal::Open { .. }) => ButtonView::On(words::OPEN),
            Some(Proposal::New { .. } | Proposal::Checkout { .. }) => ButtonView::On(words::CREATE),
            None if dialog.creates_once_proposed => ButtonView::Off(words::CREATING),
            Some(
                Proposal::CheckedOutAt { .. }
                | Proposal::OfItem { .. }
                | Proposal::Refused { .. }
                | Proposal::NoneFound { .. },
            )
            | None => ButtonView::Off(words::CREATE),
        },
    }
}
