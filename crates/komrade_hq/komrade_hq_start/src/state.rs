//! What I filled in, what the daemon proposes for it, and what came of making it.

use std::path::PathBuf;
use std::time::Duration;

use komrade_hq_shell::{Focus, Toast, bound_to};
use komrade_kernel::{
    BranchName, FolderName, ItemReference, ProjectName, Repository, SessionId, WorkspaceAddress,
    WorkspaceName,
};
use komrade_sessions_api::{CommandLine, CommandLineError};
use komrade_workspaces_api::{
    AskForge, BranchesToStartFrom, ForgeItem, ListBranches, Placement, Proposal, ProposeWorkspace,
    RepositoryBranches, StartOn, StartWorkspace, StartWorkspaceError,
};

use crate::keys::KEYS;
use crate::menu::{self, Choice, Menu, MenuOf};
use crate::places::{Places, WorkPlace};
use crate::preferences::{FirstSession, SessionRuns, StartPreferences};
use crate::view::{self, StartView};
use crate::words;

/// What names a question to the daemon. Its answer comes back with it, and is left out when another one was asked since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question(u64);

/// Where the keys are in the dialog, while no list is open over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The project and the folder in it, as one path.
    Project,
    /// What the workspace starts from: a name, a branch, or the number of a pull request or an issue or a link to it.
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
            Self::Base => Some(MenuOf::Base),
            Self::Session => Some(MenuOf::Session),
            Self::StartFrom | Self::Command | Self::Advanced | Self::Name | Self::Branch => None,
        }
    }
}

impl MenuOf {
    /// The field that it drops down from.
    fn field(self) -> Field {
        match self {
            Self::Project => Field::Project,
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
    ToggleAdvanced,
    /// Ask the forge that is switched off for the number or the link that I typed, this once.
    AskOnce,
    /// Go to the workspace that is there although not all of it was done.
    OpenWorkspace,
    /// Copy the command that makes a project.
    CopyCommand,
}

/// What came of making a workspace and its first session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Everything that I asked for is there, with `session` as its first one when I asked for one.
    Made {
        workspace: WorkspaceAddress,
        session: Option<SessionId>,
    },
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
        session: SessionId,
        reason: String,
    },
}

/// Why a question has no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoAnswer {
    /// The daemon answered that it does not do it: the same question has the same answer.
    Refused { reason: String },
    /// The link that I typed leads to `repository`, which no project has.
    OfNoProject {
        repository: Repository,
        reason: String,
    },
    /// The link that I typed leads to something of another project.
    OfOtherProject {
        project: ProjectName,
        reason: String,
    },
    /// The daemon is not there, or cannot say it now.
    NotNow { reason: String },
}

impl NoAnswer {
    pub(crate) fn reason(&self) -> &str {
        match self {
            Self::Refused { reason }
            | Self::OfNoProject { reason, .. }
            | Self::OfOtherProject { reason, .. }
            | Self::NotNow { reason } => reason,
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
    /// Go to this workspace, once the list has it, and into `session` when that is its first one.
    WorkspaceChosen {
        workspace: WorkspaceAddress,
        session: Option<SessionId>,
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
    pub(crate) place: WorkPlace,
    /// The repositories that a new name takes in that project, empty while they are not known.
    default_set: Vec<Repository>,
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
        Self {
            place,
            default_set: Vec::new(),
            input: String::new(),
            name: String::new(),
            branch: String::new(),
            chosen_base: None,
            branches: None,
            session: preferences.session,
            command: preferences.command.clone(),
        }
    }

    /// The branches of each repository that a new name takes, as far as they are known.
    pub(crate) fn branches_of_the_default_set(&self) -> impl Iterator<Item = &RepositoryBranches> {
        let known = self.branches.iter().flat_map(|it| &it.repositories);
        known.filter(|it| self.default_set.is_empty() || self.default_set.contains(&it.repository))
    }

    /// Whether I typed a number or a link, which the forges are asked about.
    pub(crate) fn names_an_item(&self) -> bool {
        self.input.parse::<ItemReference>().is_ok()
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
            None => {
                let base = self.branches.as_ref()?.base.as_ref()?;
                let mut all = self.branches_of_the_default_set();
                all.any(|it| it.branches.contains(base))
                    .then(|| base.clone())
            }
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
            project: self.place.project.clone(),
            folders: self.place.folders.clone(),
            input: self.input.trim().to_owned(),
            name,
            branch,
            // The daemon knows which ones a new name takes, and which ones have a branch that is there.
            repositories: Vec::new(),
            base: self.base(),
            ask: AskForge::IfOn,
        }))
    }
}

/// What the daemon proposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proposed {
    of: ProposeWorkspace,
    pub(crate) answer: Result<Vec<Proposal>, NoAnswer>,
    /// Which one I am at. None until I choose, while several repositories have the number that I typed, or none has it.
    pub(crate) at: Option<usize>,
}

impl Proposed {
    pub(crate) fn count(&self) -> usize {
        self.answer.as_ref().map_or(0, Vec::len)
    }

    /// The one that I am at.
    pub(crate) fn one(&self) -> Option<&Proposal> {
        self.answer.as_ref().ok()?.get(self.at?)
    }

    /// Why the number that I typed is no pull request and no issue, which is the first line then.
    pub(crate) fn none_found(&self) -> Option<&StartWorkspaceError> {
        self.answer.as_ref().ok().and_then(|it| none_found(it))
    }

    /// The first line that I can be at: why there is nothing is only said.
    fn first(&self) -> usize {
        usize::from(self.none_found().is_some())
    }
}

fn none_found(proposals: &[Proposal]) -> Option<&StartWorkspaceError> {
    match proposals.first()? {
        Proposal::NoneFound { error } => Some(error),
        _ => None,
    }
}

/// The one of `proposals` to be at: where I was `before`, for as long as that is proposed. Otherwise the first, unless
/// they are what several repositories have under one number, or none has it.
fn at_first(
    of: &ProposeWorkspace,
    proposals: &[Proposal],
    before: Option<&Proposed>,
) -> Option<usize> {
    if none_found(proposals).is_some() {
        // Another name or base makes the same line another one.
        let i_took_it = before.filter(|it| it.none_found().is_some() && it.of.input == of.input);
        let at = i_took_it.and_then(|it| it.at);
        return at.filter(|at| *at < proposals.len());
    }
    let before = before.and_then(Proposed::one);
    let is_the_same = |it: &Proposal| {
        let Some(before) = before else {
            return false;
        };
        match (it.item(), before.item()) {
            (Some(item), Some(other)) => {
                item.repository == other.repository && item.number == other.number
            }
            _ => it == before,
        }
    };
    let is_mine_to_choose = proposals.len() > 1 && proposals.iter().all(|it| it.item().is_some());
    let first = (!is_mine_to_choose).then_some(0);
    proposals.iter().position(is_the_same).or(first)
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

/// How long I type nothing before a number or a link counts as finished: each question about one goes to a forge.
const FINISHED_AFTER: Duration = Duration::from_millis(600);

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
    /// What is made or opened of the proposal that I am at, when that is about what is filled in now.
    pub(crate) fn chosen(&self) -> Option<&Proposal> {
        self.current_one()?.makes()
    }

    /// The proposal that I am at, when it is about what is filled in now.
    pub(crate) fn current_one(&self) -> Option<&Proposal> {
        self.current()?.one()
    }

    /// The pull request or the issue that I am at, when it is about what is filled in now.
    fn chosen_item(&self) -> Option<&ForgeItem> {
        self.current_one()?.item()
    }

    /// What a forge that is switched off can be asked for once, when I say so.
    pub(crate) fn can_ask_once(&self) -> Option<&ProposeWorkspace> {
        let proposed = self.current()?;
        let is_off = matches!(
            proposed.none_found(),
            Some(StartWorkspaceError::ForgeSwitchedOff { .. })
        );
        (self.stage == Stage::Filling && is_off).then_some(&proposed.of)
    }

    /// What was proposed for what I typed, also when I changed something else since.
    pub(crate) fn proposed_for_the_input(&self) -> Option<&Proposed> {
        let input = self.form.as_ref()?.input.trim();
        self.proposed.as_ref().filter(|it| it.of.input == input)
    }

    /// What was proposed for what is filled in now.
    fn current(&self) -> Option<&Proposed> {
        let wanted = self.form.as_ref()?.proposal().ok()??;
        self.proposed.as_ref().filter(|it| it.of == wanted)
    }

    fn fields(&self) -> Vec<Field> {
        let mut fields = vec![
            Field::Project,
            Field::Base,
            Field::StartFrom,
            Field::Session,
        ];
        if self
            .form
            .as_ref()
            .is_some_and(|it| it.session == FirstSession::Command)
        {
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
            && let Some(project) = places.project(&form.place.project)
        {
            form.default_set = project.default_set().to_vec();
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
            form.default_set = project.default_set().to_vec();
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
        if let Err(NoAnswer::OfOtherProject { project, .. }) = &answer {
            let places = self.places.as_ref();
            let there = places.and_then(|it| Some(it.project(project)?.name.clone()));
            if let Some(project) = there {
                dialog.creates_once_proposed = false;
                let folders = Vec::new();
                return self.go_to(WorkPlace { project, folders });
            }
        }
        let before = dialog.proposed.take();
        let at = match &answer {
            Ok(proposals) => at_first(&of, proposals, before.as_ref()),
            Err(_) => None,
        };
        dialog.proposed = Some(Proposed { of, answer, at });
    }

    /// Has the form at `place`, with what I typed.
    fn go_to(&mut self, place: WorkPlace) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let Some(form) = &mut dialog.form else {
            return;
        };
        let known = self.places.as_ref();
        let project = known.and_then(|it| it.project(&place.project));
        form.default_set = project.map_or_else(Vec::new, |it| it.default_set().to_vec());
        form.place = place;
        // Another place has other branches, and may start from another one.
        form.chosen_base = None;
        form.branches = None;
        dialog.forget_the_branches();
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
                    project: form.place.project.clone(),
                    folders: form.place.folders.clone(),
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
                // What I fill in after it asks nothing of a forge that is off.
                of: ProposeWorkspace {
                    ask: AskForge::IfOn,
                    ..propose.clone()
                },
                after,
            });
            events.push(StartEvent::ProposalsAsked {
                question,
                propose,
                after,
            });
        }
    }

    /// Has the forge asked that is switched off, for what I typed and for nothing else.
    fn ask_once(&mut self, events: &mut Vec<StartEvent>) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let Some(propose) = dialog.can_ask_once().cloned() else {
            return;
        };
        dialog.proposed = None;
        dialog.creates_once_proposed = false;
        let propose = ProposeWorkspace {
            ask: AskForge::Once,
            ..propose
        };
        self.ask_proposals(propose, Duration::ZERO, events);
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
            let form = dialog.form.as_ref()?;
            let wanted = form.proposal().ok()??;
            // One that is only waited for does not hold up what I typed since, and neither does a slow forge.
            let is_free = match &dialog.asked_proposals {
                None => true,
                Some(asked) => {
                    let may_take_long =
                        !asked.after.is_zero() || asked.of.input.parse::<ItemReference>().is_ok();
                    may_take_long && asked.of != wanted
                }
            };
            let asks = dialog.stage == Stage::Filling && is_free && dialog.current().is_none();
            let is_looked_up = dialog
                .proposed_for_the_input()
                .is_some_and(|it| it.answer.is_ok());
            let after = match form.names_an_item() && !is_looked_up {
                true => FINISHED_AFTER,
                false => Duration::ZERO,
            };
            asks.then_some((wanted, after))
        });
        if let Some((propose, after)) = propose {
            self.ask_proposals(propose, after, events);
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
            StartCommand::AskOnce => self.ask_once(events),
            // Nothing else is there to choose.
            StartCommand::Enter
                if dialog.menu.is_none()
                    && dialog.field == Field::StartFrom
                    && dialog.can_ask_once().is_some() =>
            {
                self.ask_once(events);
            }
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
                if let Some(proposed) = &mut dialog.proposed
                    && (proposed.first()..proposed.count()).contains(&at)
                {
                    proposed.at = Some(at);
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
            StartCommand::ToggleAdvanced => self.toggle_advanced(),
            StartCommand::Leave
            | StartCommand::Close
            | StartCommand::Create
            | StartCommand::AskOnce
            | StartCommand::OpenWorkspace
            | StartCommand::CopyCommand => {}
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
                    let (first, count) = (proposed.first(), proposed.count());
                    proposed.at = match proposed.at {
                        _ if first >= count => None,
                        None => Some(first),
                        Some(at) => Some(to(at, count).max(first)),
                    };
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
        match line.choice {
            Choice::Place(place) => {
                if place != form.place {
                    self.go_to(place);
                }
            }
            Choice::Base(base) => form.chosen_base = Some(base),
            Choice::Session(session) => {
                form.session = session;
                if session == FirstSession::Command {
                    dialog.field = Field::Command;
                }
            }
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
                    Proposal::CheckedOutAt { .. }
                    | Proposal::OfItem { .. }
                    | Proposal::Refused { .. }
                    | Proposal::NoneFound { .. } => return,
                };
                let session = match form.runs() {
                    Ok(session) => session,
                    Err(error) => return self.ask_for_the_command(&error),
                };
                // It becomes the title of the workspace.
                let prompt = match (dialog.chosen_item(), form.input.trim()) {
                    (Some(item), _) => item.title.clone(),
                    (None, "") => workspace.name.to_string(),
                    (None, input) => input.to_owned(),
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
        let (workspace, session) = match (&dialog.stage, dialog.chosen()) {
            (
                Stage::HalfWay(Outcome::CommandNotStarted {
                    workspace, session, ..
                }),
                _,
            ) => (workspace.clone(), Some(session.clone())),
            (
                Stage::HalfWay(
                    Outcome::Unfinished { workspace, .. }
                    | Outcome::SessionNotStarted { workspace, .. }
                    | Outcome::SessionNotAnswered { workspace, .. },
                ),
                _,
            )
            | (Stage::Filling, Some(Proposal::Open { workspace, .. })) => (workspace.clone(), None),
            _ => return,
        };
        self.close(events);
        events.push(StartEvent::WorkspaceChosen { workspace, session });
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
            Outcome::Made { workspace, session } => {
                dialog.stage = Stage::Filling;
                self.close(events);
                events.push(StartEvent::WorkspaceChosen { workspace, session });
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
