//! What I filled in, what the daemon proposes for it, and what came of making it.

use std::path::PathBuf;
use std::time::Duration;

use komrade_hq_shell::{Focus, Toast, bound_to};
use komrade_kernel::{BranchName, FolderName, ProjectName, WorkspaceAddress, WorkspaceName};
use komrade_sessions_api::{CommandLine, CommandLineError};
use komrade_workspaces_api::{
    BranchesToStartFrom, ListBranches, Placement, Proposal, ProposeWorkspace, StartOn,
    StartWorkspace,
};

use crate::keys::KEYS;
use crate::menu::{self, Choice, Menu, MenuOf};
use crate::places::Places;
use crate::preferences::{FirstSession, Repositories, SessionRuns, StartPreferences, WorkPlace};
use crate::view::{self, StartView};
use crate::words;

/// What names a question to the daemon. Its answer comes back with it, and is left out when another one was asked since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question(u64);

/// Where the keys are in the dialog, while no list is open over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Project,
    Folder,
    /// One of the repositories of the project, when it has several.
    Repository {
        at: usize,
    },
    /// What the workspace starts from: a name, or a branch.
    StartFrom,
    Base,
    Session,
    /// What the first session runs.
    Command,
    /// The line that shows the name and the branch, or hides them.
    Advanced,
    Name,
    Branch,
}

impl Field {
    /// The list that drops down from it.
    fn menu(self) -> Option<MenuOf> {
        match self {
            Self::Project => Some(MenuOf::Project),
            Self::Folder => Some(MenuOf::Folder),
            Self::Base => Some(MenuOf::Base),
            Self::Session => Some(MenuOf::Session),
            Self::Repository { .. }
            | Self::StartFrom
            | Self::Command
            | Self::Advanced
            | Self::Name
            | Self::Branch => None,
        }
    }
}

impl MenuOf {
    /// The field that it drops down from.
    fn field(self) -> Field {
        match self {
            Self::Project => Field::Project,
            Self::Folder => Field::Folder,
            Self::Base => Field::Base,
            Self::Session => Field::Session,
        }
    }
}

/// Something I did in the dialog, by a key or a click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartCommand {
    /// Close the list that is open, or the dialog when none is.
    Leave,
    /// Close the dialog. What is being made goes on.
    Close,
    /// Do what the button says.
    Create,
    /// Choose the line that I am at, or open what the keys are at.
    Enter,
    Next,
    Previous,
    NextField,
    PreviousField,
    /// The keys came to a field, by a click.
    GoTo {
        field: Field,
    },
    /// The text of a field is another one.
    Type {
        field: Field,
        text: String,
    },
    /// Open a list, or close it when it is open.
    ToggleMenu {
        of: MenuOf,
    },
    /// List the lines of the open list that have every word of `query`.
    Search {
        query: String,
    },
    /// Choose this line of the open list.
    ChooseLine {
        at: usize,
    },
    /// Make this one of what my words were read as.
    ChooseProposal {
        at: usize,
    },
    /// Take this repository of the project, or leave it out.
    ToggleRepository {
        at: usize,
    },
    ToggleAdvanced,
    /// Go to the workspace that is there although not all of it was done.
    OpenWorkspace,
    /// Copy the command that makes a project.
    CopyCommand,
}

/// What came of making a workspace and its first session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Everything that I asked for is there.
    Made { workspace: WorkspaceAddress },
    /// Nothing was made. `reason` is why, in the words of the daemon, or why the daemon was not asked.
    NotMade { reason: String },
    /// The daemon was asked, and did not say what came of it.
    NotAnswered { reason: String },
    /// The workspace is there, and not all of its worktrees are.
    Unfinished {
        workspace: WorkspaceAddress,
        reason: String,
    },
    /// The workspace is made at `directory`, and no session started in it.
    SessionNotStarted {
        workspace: WorkspaceAddress,
        /// None when the daemon did not say where it is: no session can be started there from here.
        directory: Option<PathBuf>,
        reason: String,
    },
    /// The workspace is made, and the daemon did not say whether its session started. A second one is not started, as
    /// there would be two.
    SessionNotAnswered {
        workspace: WorkspaceAddress,
        reason: String,
    },
    /// The workspace is made and its session runs, and its command was not started in it.
    CommandNotStarted {
        workspace: WorkspaceAddress,
        reason: String,
    },
    /// The workspace is made and its session runs, and my terminal does not show it.
    SessionNotShown {
        workspace: WorkspaceAddress,
        reason: String,
    },
}

/// Why a question has no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoAnswer {
    /// The daemon answered that it does not do it: the same question has the same answer.
    Refused { reason: String },
    /// The daemon is not there, or cannot say it now.
    NotNow { reason: String },
}

impl NoAnswer {
    pub(crate) fn reason(&self) -> &str {
        match self {
            Self::Refused { reason } | Self::NotNow { reason } => reason,
        }
    }
}

/// What reaches the dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartInput {
    /// I want to start work, in this place when I was at one.
    Open {
        project: Option<ProjectName>,
        folders: Vec<FolderName>,
    },
    Command(StartCommand),
    /// The daemon said something, so it is there: what it could not answer is asked again, and what it refused is not.
    DaemonHeard,
    /// The answer to [`StartEvent::PlacesAsked`], or why there is none.
    Places {
        question: Question,
        answer: Result<Places, String>,
    },
    /// The answer to [`StartEvent::BranchesAsked`], or why there is none.
    Branches {
        question: Question,
        answer: Result<BranchesToStartFrom, NoAnswer>,
    },
    /// The answer to [`StartEvent::ProposalsAsked`], or why there is none.
    Proposals {
        question: Question,
        answer: Result<Vec<Proposal>, NoAnswer>,
    },
    /// What came of [`StartEvent::WorkspaceAsked`] or [`StartEvent::SessionAsked`].
    Ended {
        question: Question,
        outcome: Outcome,
    },
}

/// What the dialog asks for, and what happened in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartEvent {
    /// The dialog is open, and takes the keys.
    Opened,
    Closed,
    /// Which projects are there?
    PlacesAsked {
        question: Question,
        /// How long to wait before it is asked: longer each time that it was not answered.
        after: Duration,
    },
    /// Which branches can a workspace start from?
    BranchesAsked {
        question: Question,
        list: ListBranches,
        after: Duration,
    },
    /// What would be made of my words? One is asked at a time.
    ProposalsAsked {
        question: Question,
        propose: ProposeWorkspace,
        after: Duration,
    },
    /// Make this workspace, and then start a session in it that runs `session`, or none.
    WorkspaceAsked {
        question: Question,
        start: Box<StartWorkspace>,
        session: Option<SessionRuns>,
    },
    /// Start a session in a workspace that is there.
    SessionAsked {
        question: Question,
        workspace: WorkspaceAddress,
        directory: PathBuf,
        runs: SessionRuns,
    },
    /// Go to this workspace, once the list has it.
    WorkspaceChosen {
        workspace: WorkspaceAddress,
    },
    /// The next dialog starts with something else than this one did: [`StartState::preferences`] says with what.
    PreferencesChanged,
    Say(Toast),
    /// Put `text` on the clipboard.
    Copied {
        text: String,
    },
}

/// The branch that I chose to start from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BaseChoice {
    Default,
    Branch(BranchName),
}

/// What I filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Form {
    pub(crate) project: ProjectName,
    pub(crate) folders: Vec<FolderName>,
    pub(crate) repositories: Repositories,
    pub(crate) input: String,
    pub(crate) name: String,
    pub(crate) branch: String,
    /// None until I choose one: the daemon says which one the folder starts from.
    pub(crate) chosen_base: Option<BaseChoice>,
    /// None until the daemon said them for this place.
    pub(crate) branches: Option<BranchesToStartFrom>,
    pub(crate) session: FirstSession,
    /// What the first session runs, when that is a command.
    pub(crate) command: String,
}

impl Form {
    fn at(place: WorkPlace, preferences: &StartPreferences) -> Self {
        let chosen = preferences.repositories.get(&place).cloned();
        Self {
            project: place.project,
            folders: place.folders,
            repositories: Repositories::chosen_before(chosen),
            input: String::new(),
            name: String::new(),
            branch: String::new(),
            chosen_base: None,
            branches: None,
            session: preferences.session,
            command: preferences.command.clone(),
        }
    }

    fn place(&self) -> WorkPlace {
        WorkPlace {
            project: self.project.clone(),
            folders: self.folders.clone(),
        }
    }

    /// What the first session runs, or none when nobody starts.
    fn runs(&self) -> Result<Option<SessionRuns>, CommandLineError> {
        Ok(match self.session {
            FirstSession::Shell => Some(SessionRuns::Shell),
            FirstSession::Command => Some(SessionRuns::Command {
                command: CommandLine::new(&self.command)?,
            }),
            FirstSession::None => None,
        })
    }

    /// The branch that a new one starts from, or none for the default branch.
    pub(crate) fn base(&self) -> Option<BranchName> {
        match &self.chosen_base {
            Some(BaseChoice::Branch(branch)) => Some(branch.clone()),
            Some(BaseChoice::Default) => None,
            None => self.branches.as_ref()?.base.clone(),
        }
    }

    /// What to ask of the daemon for what is filled in: nothing while that is nothing, or while it is not known which
    /// branch it starts from.
    pub(crate) fn proposal(&self) -> Result<Option<ProposeWorkspace>, String> {
        if self.branches.is_none() {
            return Ok(None);
        }
        self.wanted()
    }

    /// The same, whether or not it is known which branch it starts from.
    fn wanted(&self) -> Result<Option<ProposeWorkspace>, String> {
        let (name, branch) = (self.name.trim(), self.branch.trim());
        let name = (!name.is_empty()).then(|| WorkspaceName::new(name));
        let branch = (!branch.is_empty()).then(|| BranchName::new(branch));
        let name = name.transpose().map_err(|error| error.to_string())?;
        let branch = branch.transpose().map_err(|error| error.to_string())?;
        let is_empty = self.input.trim().is_empty() && name.is_none() && branch.is_none();
        if is_empty {
            return Ok(None);
        }
        Ok(Some(ProposeWorkspace {
            project: self.project.clone(),
            folders: self.folders.clone(),
            input: self.input.trim().to_owned(),
            name,
            branch,
            repositories: self.repositories.taken().into_iter().collect(),
            base: self.base(),
        }))
    }
}

/// What the daemon proposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proposed {
    of: ProposeWorkspace,
    pub(crate) answer: Result<Vec<Proposal>, NoAnswer>,
    /// Which one I am at.
    pub(crate) at: usize,
}

/// How far the dialog is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stage {
    Filling,
    /// `workspace` is being made, or its session started.
    Making {
        question: Question,
        workspace: WorkspaceAddress,
    },
    /// Not all of it was done. What is there stays, and making it again is not offered.
    HalfWay(Outcome),
}

/// The question for proposals that has no answer yet.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AskedProposals {
    question: Question,
    of: ProposeWorkspace,
    after: Duration,
}

/// The longest wait before something is asked again.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// How long to wait before something is asked again that was asked again `times` times before: not at all at first,
/// then a second, and twice as long each time.
fn wait_after(times: u32) -> Duration {
    match times.checked_sub(1) {
        None => Duration::ZERO,
        Some(doubled) => {
            let seconds = 1_u64.checked_shl(doubled).unwrap_or(u64::MAX);
            Duration::from_secs(seconds).min(LONGEST_WAIT)
        }
    }
}

/// The dialog while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Dialog {
    /// The questions whose answers it waits for.
    asked_places: Option<Question>,
    asked_branches: Option<Question>,
    asked_proposals: Option<AskedProposals>,
    /// How many times in a row something was asked again.
    asked_again: u32,
    /// Why the projects are not known.
    pub(crate) no_places: Option<String>,
    /// Why it is not known which branches there are, and so not which one it starts from.
    pub(crate) no_branches: Option<NoAnswer>,
    /// None until a project is known.
    pub(crate) form: Option<Form>,
    pub(crate) proposed: Option<Proposed>,
    /// Why nothing was made when I last asked for it, until I change something.
    pub(crate) problem: Option<String>,
    /// Whether I asked to create what is filled in before it was proposed.
    pub(crate) creates_once_proposed: bool,
    pub(crate) stage: Stage,
    pub(crate) field: Field,
    pub(crate) menu: Option<Menu>,
    pub(crate) shows_advanced: bool,
}

impl Dialog {
    /// The proposal that I am at, when it is about what is filled in now.
    pub(crate) fn chosen(&self) -> Option<&Proposal> {
        let proposed = self.current()?;
        proposed.answer.as_ref().ok()?.get(proposed.at)
    }

    /// What was proposed for what is filled in now.
    fn current(&self) -> Option<&Proposed> {
        let wanted = self.form.as_ref()?.proposal().ok()??;
        self.proposed.as_ref().filter(|it| it.of == wanted)
    }

    fn fields(&self) -> Vec<Field> {
        let form = self.form.as_ref();
        let repositories = form.map_or(0, |it| it.repositories.all().len());
        let mut fields = vec![Field::Project, Field::Folder];
        if repositories > 1 {
            fields.extend((0..repositories).map(|at| Field::Repository { at }));
        }
        fields.extend([Field::Base, Field::StartFrom, Field::Session]);
        if form.is_some_and(|it| it.session == FirstSession::Command) {
            fields.push(Field::Command);
        }
        fields.push(Field::Advanced);
        if self.shows_advanced {
            fields.extend([Field::Name, Field::Branch]);
        }
        fields
    }
}

/// The state of the dialog that starts work, open or not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartState {
    dialog: Option<Dialog>,
    /// The projects as they were last said. A dialog that opens starts with them.
    places: Option<Places>,
    /// The workspaces that are being made with no dialog about them any more.
    in_the_background: Vec<(Question, WorkspaceAddress)>,
    preferences: StartPreferences,
    asked: u64,
    view: Option<StartView>,
}

impl StartState {
    /// No dialog, with what the next one starts with.
    pub fn preferring(preferences: StartPreferences) -> Self {
        Self {
            preferences,
            ..Self::default()
        }
    }

    /// Takes in one input, and returns what the dialog asks for and what happened in it.
    pub fn handle(&mut self, input: StartInput) -> Vec<StartEvent> {
        let mut events = Vec::new();
        match input {
            StartInput::Open { project, folders } => self.open(project, folders, &mut events),
            StartInput::Command(command) => self.run(command, &mut events),
            StartInput::DaemonHeard => self.ask_again(&mut events),
            StartInput::Places { question, answer } => self.take_places(question, answer),
            StartInput::Branches { question, answer } => {
                self.take_branches(question, answer);
            }
            StartInput::Proposals { question, answer } => {
                self.take_proposals(question, answer);
                self.create_what_i_waited_for(&mut events);
            }
            StartInput::Ended { question, outcome } => self.end(question, outcome, &mut events),
        }
        self.ask_what_is_missing(&mut events);
        self.view = self
            .dialog
            .as_ref()
            .map(|dialog| view::of(dialog, self.places.as_ref()));
        events
    }

    /// What the window shows of the dialog, while it is open.
    pub fn view(&self) -> Option<&StartView> {
        self.view.as_ref()
    }

    /// What `key` does in the dialog, while it is open.
    pub fn command_for(&self, key: &str) -> Option<StartCommand> {
        self.dialog.as_ref()?;
        bound_to(&KEYS, key, Focus::Menu)
    }

    /// What the next dialog starts with: what I chose for the last workspace that I made.
    pub fn preferences(&self) -> &StartPreferences {
        &self.preferences
    }

    fn ask(&mut self) -> Question {
        self.asked += 1;
        Question(self.asked)
    }

    fn open(
        &mut self,
        project: Option<ProjectName>,
        folders: Vec<FolderName>,
        events: &mut Vec<StartEvent>,
    ) {
        if self.dialog.is_some() {
            return;
        }
        let question = self.ask();
        let place = project.map(|project| WorkPlace { project, folders });
        self.dialog = Some(Dialog {
            asked_places: Some(question),
            asked_branches: None,
            asked_proposals: None,
            asked_again: 0,
            no_places: None,
            no_branches: None,
            form: place.map(|place| Form::at(place, &self.preferences)),
            proposed: None,
            problem: None,
            creates_once_proposed: false,
            stage: Stage::Filling,
            field: Field::StartFrom,
            menu: None,
            shows_advanced: false,
        });
        self.fit_the_form_to_the_places();
        events.push(StartEvent::Opened);
        events.push(StartEvent::PlacesAsked {
            question,
            after: Duration::ZERO,
        });
    }

    fn take_places(&mut self, question: Question, answer: Result<Places, String>) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        if dialog.asked_places.take_if(|it| *it == question).is_none() {
            return;
        }
        match answer {
            Ok(places) => {
                dialog.no_places = None;
                dialog.asked_again = 0;
                self.places = Some(places);
                self.fit_the_form_to_the_places();
            }
            Err(reason) => dialog.no_places = Some(reason),
        }
    }

    fn take_branches(&mut self, question: Question, answer: Result<BranchesToStartFrom, NoAnswer>) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        if dialog
            .asked_branches
            .take_if(|it| *it == question)
            .is_none()
        {
            return;
        }
        let Some(form) = &mut dialog.form else {
            return;
        };
        match answer {
            Ok(branches) => {
                form.branches = Some(branches);
                dialog.no_branches = None;
                dialog.asked_again = 0;
            }
            Err(no_answer) => {
                dialog.no_branches = Some(no_answer);
                dialog.creates_once_proposed = false;
            }
        }
    }

    /// Has the form at a project that is there, when one is.
    fn fit_the_form_to_the_places(&mut self) {
        let (Some(dialog), Some(places)) = (&mut self.dialog, &self.places) else {
            return;
        };
        if dialog.stage != Stage::Filling {
            return;
        }
        if let Some(form) = &mut dialog.form
            && let Some(project) = places.project(&form.project)
        {
            form.repositories.know(project.clone());
            return;
        }
        dialog.form = places.projects.first().map(|project| {
            let before = dialog.form.take();
            dialog.forget_the_branches();
            dialog.creates_once_proposed = false;
            // The folders were those of the other project.
            let place = WorkPlace {
                project: project.name.clone(),
                folders: Vec::new(),
            };
            let mut form = Form::at(place, &self.preferences);
            form.repositories.know(project.clone());
            match before {
                Some(before) => Form {
                    input: before.input,
                    name: before.name,
                    branch: before.branch,
                    ..form
                },
                None => form,
            }
        });
    }

    fn take_proposals(&mut self, question: Question, answer: Result<Vec<Proposal>, NoAnswer>) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let Some(AskedProposals { of, .. }) =
            dialog.asked_proposals.take_if(|it| it.question == question)
        else {
            return;
        };
        if answer.is_ok() {
            dialog.asked_again = 0;
        }
        let form = dialog.form.as_ref();
        let asks_it_still = form.and_then(|form| form.proposal().ok()?) == Some(of.clone());
        if !asks_it_still {
            return;
        }
        // The one I chose stays chosen, for as long as it is proposed.
        let before = dialog
            .proposed
            .take()
            .and_then(|it| it.answer.ok()?.into_iter().nth(it.at));
        let at = match (&answer, before) {
            (Ok(proposals), Some(before)) => proposals.iter().position(|it| *it == before),
            _ => None,
        };
        dialog.proposed = Some(Proposed {
            of,
            answer,
            at: at.unwrap_or(0),
        });
    }

    /// Asks again for what the daemon did not answer.
    fn ask_again(&mut self, events: &mut Vec<StartEvent>) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        let places = dialog.no_places.is_some() && dialog.asked_places.is_none();
        let not_now = matches!(dialog.no_branches, Some(NoAnswer::NotNow { .. }));
        let branches = not_now && dialog.asked_branches.is_none();
        let not_proposed = |it: &&Proposed| matches!(it.answer, Err(NoAnswer::NotNow { .. }));
        let asks = dialog.stage == Stage::Filling && dialog.asked_proposals.is_none();
        let proposed = dialog.current().filter(not_proposed).filter(|_| asks);
        let propose = proposed.map(|it| it.of.clone());
        if !places && !branches && propose.is_none() {
            return;
        }
        let after = wait_after(dialog.asked_again);
        if let Some(dialog) = &mut self.dialog {
            dialog.asked_again = dialog.asked_again.saturating_add(1);
        }
        if places {
            let question = self.ask();
            if let Some(dialog) = &mut self.dialog {
                dialog.asked_places = Some(question);
            }
            events.push(StartEvent::PlacesAsked { question, after });
        }
        if branches {
            self.ask_branches(after, events);
        }
        if let Some(propose) = propose {
            self.ask_proposals(propose, after, events);
        }
    }

    fn ask_branches(&mut self, after: Duration, events: &mut Vec<StartEvent>) {
        let question = self.ask();
        if let Some(dialog) = &mut self.dialog
            && let Some(form) = &dialog.form
        {
            dialog.asked_branches = Some(question);
            events.push(StartEvent::BranchesAsked {
                question,
                list: ListBranches {
                    project: form.project.clone(),
                    folders: form.folders.clone(),
                },
                after,
            });
        }
    }

    fn ask_proposals(
        &mut self,
        propose: ProposeWorkspace,
        after: Duration,
        events: &mut Vec<StartEvent>,
    ) {
        let question = self.ask();
        if let Some(dialog) = &mut self.dialog {
            dialog.asked_proposals = Some(AskedProposals {
                question,
                of: propose.clone(),
                after,
            });
            events.push(StartEvent::ProposalsAsked {
                question,
                propose,
                after,
            });
        }
    }

    /// Asks the daemon for what the dialog needs and has not asked for. One proposal is asked at a time, so that fast
    /// typing asks for no more than the daemon answers.
    fn ask_what_is_missing(&mut self, events: &mut Vec<StartEvent>) {
        let needs_branches = self.dialog.as_ref().is_some_and(|dialog| {
            dialog.form.as_ref().is_some_and(|it| it.branches.is_none())
                && dialog.asked_branches.is_none()
                && dialog.no_branches.is_none()
        });
        if needs_branches {
            self.ask_branches(Duration::ZERO, events);
        }
        let propose = self.dialog.as_ref().and_then(|dialog| {
            let wanted = dialog.form.as_ref()?.proposal().ok()??;
            // One that is only waited for does not hold up what I typed since.
            let is_free = match &dialog.asked_proposals {
                None => true,
                Some(asked) => !asked.after.is_zero() && asked.of != wanted,
            };
            let asks = dialog.stage == Stage::Filling && is_free && dialog.current().is_none();
            asks.then_some(wanted)
        });
        if let Some(propose) = propose {
            self.ask_proposals(propose, Duration::ZERO, events);
        }
    }

    fn run(&mut self, command: StartCommand, events: &mut Vec<StartEvent>) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        match command {
            StartCommand::Leave if dialog.menu.is_some() => dialog.menu = None,
            StartCommand::Leave | StartCommand::Close => self.close(events),
            StartCommand::CopyCommand => {
                let factories = self.places.iter().flat_map(|it| &it.factories);
                let factories: Vec<_> = factories.cloned().collect();
                events.push(StartEvent::Copied {
                    text: words::make_a_project(&factories),
                });
            }
            StartCommand::Create => self.create(events),
            StartCommand::OpenWorkspace => self.open_the_workspace(events),
            command => {
                // What is being made is what was filled in, and what is half done is not made again.
                if dialog.stage == Stage::Filling && dialog.form.is_some() {
                    let before = dialog.form.clone();
                    self.fill_in(command);
                    // What I asked to create is what was filled in then.
                    if let Some(dialog) = &mut self.dialog
                        && dialog.form != before
                    {
                        dialog.creates_once_proposed = false;
                    }
                }
            }
        }
    }

    fn fill_in(&mut self, command: StartCommand) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        match command {
            StartCommand::Enter => match (&dialog.menu, dialog.field) {
                (Some(menu), _) => {
                    let at = menu.at;
                    self.choose_line(at);
                }
                (None, Field::Advanced) => self.toggle_advanced(),
                (None, Field::Repository { at }) => self.toggle_repository(at),
                (None, field) => self.open_menu_of(field),
            },
            StartCommand::ChooseLine { at } => self.choose_line(at),
            StartCommand::Next => self.step(1),
            StartCommand::Previous => self.step(-1),
            StartCommand::NextField => self.step_over_the_fields(1),
            StartCommand::PreviousField => self.step_over_the_fields(-1),
            StartCommand::GoTo { field } => {
                dialog.menu = None;
                dialog.field = field;
            }
            StartCommand::ToggleMenu { of } => {
                dialog.field = of.field();
                match dialog.menu.take() {
                    Some(open) if open.of == of => {}
                    Some(_) | None => self.open_menu_of(of.field()),
                }
            }
            StartCommand::Search { query } => {
                if let Some(menu) = &mut dialog.menu {
                    menu.query = query;
                    menu.at = 0;
                }
            }
            StartCommand::ChooseProposal { at } => {
                if let Some(proposed) = &mut dialog.proposed {
                    let count = proposed.answer.as_ref().map_or(0, Vec::len);
                    proposed.at = at.min(count.saturating_sub(1));
                }
            }
            StartCommand::Type { field, text } => {
                if let Some(form) = &mut dialog.form {
                    let typed = match field {
                        Field::Name => &mut form.name,
                        Field::Branch => &mut form.branch,
                        Field::Command => &mut form.command,
                        _ => &mut form.input,
                    };
                    if *typed != text {
                        *typed = text;
                        dialog.problem = None;
                    }
                }
            }
            StartCommand::ToggleRepository { at } => {
                // After a click I go on where I type.
                dialog.menu = None;
                dialog.field = Field::StartFrom;
                self.toggle_repository(at);
            }
            StartCommand::ToggleAdvanced => self.toggle_advanced(),
            StartCommand::Leave
            | StartCommand::Close
            | StartCommand::Create
            | StartCommand::OpenWorkspace
            | StartCommand::CopyCommand => {}
        }
    }

    fn toggle_repository(&mut self, at: usize) {
        if let Some(dialog) = &mut self.dialog
            && let Some(form) = &mut dialog.form
        {
            form.repositories.toggle(at);
            dialog.problem = None;
        }
    }

    fn toggle_advanced(&mut self) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        dialog.menu = None;
        dialog.shows_advanced = !dialog.shows_advanced;
        dialog.field = if dialog.shows_advanced {
            Field::Name
        } else {
            Field::Advanced
        };
        // A name that is hidden decides nothing.
        if !dialog.shows_advanced
            && let Some(form) = &mut dialog.form
        {
            form.name.clear();
            form.branch.clear();
        }
    }

    /// Opens the list of `field`, at the line that is chosen in it.
    fn open_menu_of(&mut self, field: Field) {
        let places = self.places.clone().unwrap_or_default();
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let (Some(of), Some(form)) = (field.menu(), &dialog.form) else {
            return;
        };
        if of == MenuOf::Base && dialog.starts_on_one_that_is_there() {
            return;
        }
        let mut menu = Menu {
            of,
            query: String::new(),
            at: 0,
        };
        let (lines, _) = menu::lines(&menu, form, &places);
        menu.at = lines
            .iter()
            .position(|line| line.shown.is_chosen)
            .unwrap_or(0);
        dialog.menu = Some(menu);
    }

    /// Goes `by` lines on in the open list, or among what was proposed.
    fn step(&mut self, by: isize) {
        let places = self.places.clone().unwrap_or_default();
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let to =
            |at: usize, count: usize| at.saturating_add_signed(by).min(count.saturating_sub(1));
        match (&mut dialog.menu, &dialog.form) {
            (Some(menu), Some(form)) => {
                let count = menu::lines(menu, form, &places).0.len();
                menu.at = to(menu.at, count);
            }
            _ if dialog.field.menu().is_some() => {
                let field = dialog.field;
                self.open_menu_of(field);
            }
            _ => {
                if let Some(proposed) = &mut dialog.proposed {
                    let count = proposed.answer.as_ref().map_or(0, Vec::len);
                    proposed.at = to(proposed.at, count);
                }
            }
        }
    }

    fn step_over_the_fields(&mut self, by: isize) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        dialog.menu = None;
        let fields = dialog.fields();
        let at = fields.iter().position(|it| *it == dialog.field);
        let count = fields.len() as isize;
        let next = (at.unwrap_or(0) as isize + by).rem_euclid(count);
        dialog.field = fields[next as usize];
    }

    fn choose_line(&mut self, at: usize) {
        let places = self.places.clone().unwrap_or_default();
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let (Some(menu), Some(form)) = (&dialog.menu, &mut dialog.form) else {
            return;
        };
        let Some(line) = menu::lines(menu, form, &places).0.into_iter().nth(at) else {
            return;
        };
        dialog.problem = None;
        // After a choice I go on where I type.
        dialog.menu = None;
        dialog.field = Field::StartFrom;
        let place = form.place();
        match line.choice {
            Choice::Project(project) => {
                if project != form.project {
                    form.folders.clear();
                    form.project = project;
                }
            }
            Choice::Folder(folders) => form.folders = folders,
            Choice::Base(base) => form.chosen_base = Some(base),
            Choice::Session(session) => {
                form.session = session;
                if session == FirstSession::Command {
                    dialog.field = Field::Command;
                }
            }
        }
        let chosen = form.place();
        if place != chosen {
            let preferred = self.preferences.repositories.get(&chosen).cloned();
            form.repositories = Repositories::chosen_before(preferred);
            if let Some(project) = places.project(&chosen.project) {
                form.repositories.know(project.clone());
            }
            // Another place has other branches, and may start from another one.
            form.chosen_base = None;
            form.branches = None;
            dialog.forget_the_branches();
        }
    }

    fn create(&mut self, events: &mut Vec<StartEvent>) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        match &dialog.stage {
            Stage::Making { .. } => {}
            Stage::HalfWay(Outcome::SessionNotStarted {
                workspace,
                directory: Some(directory),
                ..
            }) => {
                let (workspace, directory) = (workspace.clone(), directory.clone());
                // It was a command when the workspace was made, and nothing was filled in since.
                let runs = dialog.form.as_ref().and_then(|it| it.runs().ok()?);
                let question = self.ask();
                self.make(question, workspace.clone());
                events.push(StartEvent::SessionAsked {
                    question,
                    workspace,
                    directory,
                    runs: runs.unwrap_or(SessionRuns::Shell),
                });
            }
            Stage::HalfWay(_) => self.open_the_workspace(events),
            Stage::Filling => {
                let (Some(form), Some(chosen)) = (&dialog.form, dialog.chosen()) else {
                    return self.create_once_it_is_proposed();
                };
                let (workspace, branch, repositories, base) = match chosen.clone() {
                    Proposal::New {
                        workspace,
                        branch,
                        repositories,
                        ..
                    } => (workspace, StartOn::New(branch), repositories, form.base()),
                    Proposal::Checkout {
                        workspace,
                        branch,
                        repositories,
                        ..
                    } => (workspace, StartOn::Existing(branch), repositories, None),
                    Proposal::Open { .. } => return self.open_the_workspace(events),
                    Proposal::CheckedOutAt { .. } => return,
                };
                let session = match form.runs() {
                    Ok(session) => session,
                    Err(error) => return self.ask_for_the_command(&error),
                };
                let input = form.input.trim();
                let prompt = match input.is_empty() {
                    true => workspace.name.to_string(),
                    false => input.to_owned(),
                };
                // The name and the branch are the ones that I saw, so a second time is refused and makes no other.
                let start = Box::new(StartWorkspace {
                    project: workspace.project.clone(),
                    folders: workspace.folders.clone(),
                    prompt,
                    name: Some(workspace.name.clone()),
                    branch: Some(branch),
                    repositories,
                    base,
                    parent: None,
                    placement: Placement::default(),
                    first_session: None,
                });
                self.prefer_what_is_filled_in(events);
                let question = self.ask();
                self.make(question, workspace);
                events.push(StartEvent::WorkspaceAsked {
                    question,
                    start,
                    session,
                });
            }
        }
    }

    /// Remembers that I want what is filled in, while the daemon was not yet heard about it.
    fn create_once_it_is_proposed(&mut self) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let Some(form) = &dialog.form else {
            return;
        };
        let is_filled_in = matches!(form.wanted(), Ok(Some(_)));
        let is_answered = dialog.no_branches.is_some() || dialog.current().is_some();
        if !is_filled_in || is_answered {
            return;
        }
        match form.runs() {
            Ok(_) => dialog.creates_once_proposed = true,
            Err(error) => self.ask_for_the_command(&error),
        }
    }

    /// Creates what I asked for before it was proposed, when it is what I would expect without having seen it.
    fn create_what_i_waited_for(&mut self, events: &mut Vec<StartEvent>) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        if !dialog.creates_once_proposed || dialog.current().is_none() {
            return;
        }
        dialog.creates_once_proposed = false;
        if dialog.is_as_i_typed() {
            self.create(events);
        }
    }

    /// Says why what I typed is no command, and goes where I type it.
    fn ask_for_the_command(&mut self, error: &CommandLineError) {
        if let Some(dialog) = &mut self.dialog {
            dialog.menu = None;
            dialog.field = Field::Command;
            dialog.problem = Some(words::no_command(error));
        }
    }

    /// Has the next dialog start with what is filled in.
    fn prefer_what_is_filled_in(&mut self, events: &mut Vec<StartEvent>) {
        let Some(form) = self.dialog.as_ref().and_then(|it| it.form.as_ref()) else {
            return;
        };
        let mut preferences = self.preferences.clone();
        preferences.session = form.session;
        if let Ok(Some(SessionRuns::Command { command })) = form.runs() {
            preferences.command = command.to_string();
        }
        match form.repositories.preferred() {
            Some(taken) => preferences.repositories.insert(form.place(), taken),
            None => preferences.repositories.remove(&form.place()),
        };
        if preferences != self.preferences {
            self.preferences = preferences;
            events.push(StartEvent::PreferencesChanged);
        }
    }

    fn make(&mut self, question: Question, workspace: WorkspaceAddress) {
        if let Some(dialog) = &mut self.dialog {
            dialog.menu = None;
            dialog.problem = None;
            dialog.stage = Stage::Making {
                question,
                workspace,
            };
        }
    }

    /// Goes to the workspace that is there: the one that was proposed to open, or the one that was made half.
    fn open_the_workspace(&mut self, events: &mut Vec<StartEvent>) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        let workspace = match (&dialog.stage, dialog.chosen()) {
            (
                Stage::HalfWay(
                    Outcome::Unfinished { workspace, .. }
                    | Outcome::SessionNotStarted { workspace, .. }
                    | Outcome::SessionNotAnswered { workspace, .. }
                    | Outcome::CommandNotStarted { workspace, .. }
                    | Outcome::SessionNotShown { workspace, .. },
                ),
                _,
            )
            | (Stage::Filling, Some(Proposal::Open { workspace, .. })) => workspace.clone(),
            _ => return,
        };
        self.close(events);
        events.push(StartEvent::WorkspaceChosen { workspace });
    }

    fn close(&mut self, events: &mut Vec<StartEvent>) {
        if let Some(dialog) = self.dialog.take() {
            if let Stage::Making {
                question,
                workspace,
            } = dialog.stage
            {
                self.in_the_background.push((question, workspace));
            }
            events.push(StartEvent::Closed);
        }
    }

    fn end(&mut self, question: Question, outcome: Outcome, events: &mut Vec<StartEvent>) {
        let is_it = |(asked, _): &(Question, _)| *asked == question;
        if let Some(at) = self.in_the_background.iter().position(is_it) {
            let (_, workspace) = self.in_the_background.remove(at);
            events.extend(words::toast(&workspace, &outcome).map(StartEvent::Say));
            return;
        }
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        if !matches!(&dialog.stage, Stage::Making { question: it, .. } if *it == question) {
            return;
        }
        match outcome {
            Outcome::Made { workspace } => {
                dialog.stage = Stage::Filling;
                self.close(events);
                events.push(StartEvent::WorkspaceChosen { workspace });
            }
            Outcome::NotMade { reason } => dialog.fill_in_again(reason),
            Outcome::NotAnswered { reason } => {
                dialog.fill_in_again(words::not_answered(&reason));
            }
            half_way => dialog.stage = Stage::HalfWay(half_way),
        }
    }
}

impl Dialog {
    /// Goes back to what I filled in, with why it was not made. What is there may be other than it was proposed.
    fn fill_in_again(&mut self, problem: String) {
        self.stage = Stage::Filling;
        self.problem = Some(problem);
        self.proposed = None;
    }

    /// Has the branches of another place asked for.
    fn forget_the_branches(&mut self) {
        self.asked_branches = None;
        self.no_branches = None;
    }

    /// Whether the workspace and the branch that I am at are called exactly what I typed: nothing of them is new to me.
    fn is_as_i_typed(&self) -> bool {
        let (Some(form), Some(chosen)) = (&self.form, self.chosen()) else {
            return false;
        };
        let (Proposal::New {
            workspace, branch, ..
        }
        | Proposal::Checkout {
            workspace, branch, ..
        }) = chosen
        else {
            return false;
        };
        let [input, name, of_branch] = [&form.input, &form.name, &form.branch].map(|it| it.trim());
        // A name of my own gives the branch, and the last part of a branch the name.
        let typed_branch = [of_branch, input, name]
            .into_iter()
            .find(|it| !it.is_empty());
        let last_of_input = input.rsplit('/').next().unwrap_or_default();
        let last_of_branch = of_branch.rsplit('/').next().unwrap_or_default();
        let typed_name = [name, last_of_input, last_of_branch];
        let typed_name = typed_name.into_iter().find(|it| !it.is_empty());
        typed_branch == Some(branch.as_str()) && typed_name == Some(workspace.name.as_str())
    }

    /// Whether what I am at checks a branch out that is there, which starts from nothing else.
    pub(crate) fn starts_on_one_that_is_there(&self) -> bool {
        matches!(self.chosen(), Some(Proposal::Checkout { .. }))
    }
}
