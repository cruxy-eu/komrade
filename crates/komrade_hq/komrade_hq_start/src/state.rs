//! What I filled in, what the daemon proposes for it, and what came of making it.

use std::path::PathBuf;
use std::time::Duration;

use komrade_agents::TextTold;
use komrade_hq_shell::{Focus, Toast, bound_to};
use komrade_kernel::{
    BranchName, FolderName, ItemReference, ProjectName, Repository, SessionId, WorkspaceAddress,
    WorkspaceName,
};
use komrade_review_api::{ItemText, ReadItemText};
use komrade_sessions_api::{AgentToStart, FirstMessage};
use komrade_start_api::Runs;
use komrade_workspaces_api::{
    AskForge, BranchesToStartFrom, ForgeItem, ListBranches, Placement, Proposal, Proposals,
    ProposeWorkspace, RepositoryBranches, StartOn, StartWorkspace, StartWorkspaceError,
};

use crate::keys::{KEYS, SIDE_KEYS};
use crate::menu::{self, Choice, List, ListOf, Menu, MenuOf};
use crate::places::{Places, WorkPlace};
use crate::preferences::{FirstSession, Model, Setting, StartPreferences, Told};
use crate::sessions::{self, InSessions, Unfit};
use crate::view::{self, StartView};
use crate::words::{self, NotTold};

/// What names a question to the daemon. Its answer comes back with it, and is left out when another one was asked since.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Question(u64);

/// Where the keys are in the dialog, while no list is open over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The project and the folder in it, as one path.
    Project,
    /// What the workspace starts from: a name, a branch, words of a title, or the number of a pull request or an issue
    /// or a link to it.
    StartFrom,
    Base,
    /// Who starts first, and with what.
    Session,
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
            Self::StartFrom | Self::Advanced | Self::Name | Self::Branch => None,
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
    /// Have this one start first.
    ChooseSession {
        session: FirstSession,
    },
    /// Have the agent start with this.
    Set(Setting),
    /// The text of the command that a plain shell runs first is another one.
    TypeCommand {
        text: String,
    },
    /// Go to that command.
    GoToCommand,
    /// In the open list of the sessions: go to what the one I am at starts with.
    GoToSettings,
    /// And back to the sessions.
    GoToSessions,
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

impl StartCommand {
    /// Whether I type with it, in a field.
    pub fn is_typing(&self) -> bool {
        match self {
            Self::Type { .. } | Self::Search { .. } | Self::TypeCommand { .. } => true,
            Self::Leave
            | Self::Close
            | Self::Create
            | Self::Enter
            | Self::Next
            | Self::Previous
            | Self::NextField
            | Self::PreviousField
            | Self::GoTo { .. }
            | Self::ToggleMenu { .. }
            | Self::ChooseLine { .. }
            | Self::ChooseSession { .. }
            | Self::Set(_)
            | Self::GoToCommand
            | Self::GoToSettings
            | Self::GoToSessions
            | Self::ChooseProposal { .. }
            | Self::ToggleAdvanced
            | Self::AskOnce
            | Self::OpenWorkspace
            | Self::CopyCommand => false,
        }
    }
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
    /// The daemon was asked, and did not say what came of it: the workspace may be there, and its session too.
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
    /// The workspace is made, and whether its session started is not known: tmux did not say so in time, or the daemon did
    /// not when I asked for it once more. Another one is not started, as there would be two.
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
    /// The workspace is made and its session runs, and whether its command started in it is not known: it may run.
    CommandNotKnown {
        workspace: WorkspaceAddress,
        session: SessionId,
        reason: String,
    },
    /// The workspace is made and its session runs, and its agent did not start in it.
    AgentNotStarted {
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
        answer: Result<Proposals, NoAnswer>,
    },
    /// The answer to [`StartEvent::ItemTextAsked`], or why there is none.
    ItemText {
        question: Question,
        answer: Result<ItemText, String>,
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
    /// The last question about my words is not asked any more when it still waits, and its answer is not waited for.
    ProposalsDropped,
    /// What does the pull request or the issue say that an agent is about to start on? The workspace is asked for once
    /// that is answered.
    ItemTextAsked {
        question: Question,
        read: ReadItemText,
    },
    /// Make this workspace, and then start a session in it that runs `session`, or none.
    WorkspaceAsked {
        question: Question,
        start: Box<StartWorkspace>,
        session: Option<Runs>,
    },
    /// Start a session in a workspace that is there.
    SessionAsked {
        question: Question,
        workspace: WorkspaceAddress,
        directory: PathBuf,
        runs: Runs,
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
    /// What an agent starts with.
    pub(crate) model: Model,
    pub(crate) told: Told,
    /// What a plain shell runs first, or nothing.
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
            model: preferences.model,
            told: preferences.told,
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
            ask: first_ask(&self.input),
        }))
    }
}

/// Which forges are asked at first for `input`: a number is only theirs to know, and words may be in what is known.
fn first_ask(input: &str) -> AskForge {
    match input.parse::<ItemReference>() {
        Ok(_) => AskForge::IfOn,
        Err(_) => AskForge::Known,
    }
}

/// Who chose the line that I am at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChosenBy {
    /// I went to it.
    Me,
    /// Nobody: it is the first one.
    Default,
}

/// What the daemon proposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proposed {
    of: ProposeWorkspace,
    pub(crate) answer: Result<Proposals, NoAnswer>,
    /// Which one I am at. None until I choose, while several repositories have the number that I typed, or none has it,
    /// and while my words themselves were refused.
    pub(crate) at: Option<usize>,
    chosen_by: ChosenBy,
    /// Which forges it was asked of: [`first_ask`] for words, until the forges were asked too.
    asked: AskForge,
}

impl Proposed {
    pub(crate) fn count(&self) -> usize {
        self.answer.as_ref().map_or(0, |it| it.proposals.len())
    }

    /// The one that I am at.
    pub(crate) fn one(&self) -> Option<&Proposal> {
        self.answer.as_ref().ok()?.proposals.get(self.at?)
    }

    /// Why the number that I typed is no pull request and no issue, which is the first line then.
    pub(crate) fn none_found(&self) -> Option<&StartWorkspaceError> {
        none_found(&self.answer.as_ref().ok()?.proposals)
    }

    /// Whether the daemon said what my words are, or that they are nothing.
    fn is_said(&self) -> bool {
        matches!(self.answer, Ok(_) | Err(NoAnswer::Refused { .. }))
    }

    /// The line that I went to.
    fn mine(&self) -> Option<&Proposal> {
        self.one().filter(|_| self.chosen_by == ChosenBy::Me)
    }

    fn go_to(&mut self, at: Option<usize>) {
        self.at = at;
        self.chosen_by = ChosenBy::Me;
    }

    /// The question to the forges which titles have the words that I typed, when they were not asked yet.
    fn next_question(&self) -> Option<ProposeWorkspace> {
        let is_long_enough = self.of.input.chars().count() >= FEWEST_SEARCHED;
        let is_next = self.asked == AskForge::Known && self.is_said() && is_long_enough;
        is_next.then(|| ProposeWorkspace {
            ask: AskForge::IfOn,
            ..self.of.clone()
        })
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

/// The one of `proposals` to be at, and who chose it: where I was `before`, for as long as that is proposed, and for
/// words only when I went there. Otherwise the first, unless
/// they are what several repositories have under one number, or none has it, or that is an item which I named no number
/// of, or all of them are only like words that were refused.
fn at_first(
    of: &ProposeWorkspace,
    answer: &Proposals,
    before: Option<&Proposed>,
) -> (Option<usize>, ChosenBy) {
    let proposals = &answer.proposals;
    if none_found(proposals).is_some() {
        // Another name or base makes the same line another one.
        let i_took_it = before.filter(|it| it.none_found().is_some() && it.of.input == of.input);
        let at = i_took_it.and_then(|it| it.at);
        return (at.filter(|at| *at < proposals.len()), ChosenBy::Me);
    }
    let names_an_item = of.input.parse::<ItemReference>().is_ok();
    let stays = before.and_then(|before| {
        let one = match names_an_item {
            true => before.one(),
            false => before.mine(),
        }?;
        let at = proposals.iter().position(|it| is_same(it, one))?;
        Some((Some(at), before.chosen_by))
    });
    let is_mine_to_choose = match names_an_item {
        true => proposals.len() > 1 && proposals.iter().all(|it| it.item().is_some()),
        false => proposals.first().is_some_and(|it| it.item().is_some()),
    };
    let first = (!is_mine_to_choose && answer.refused.is_none()).then_some(0);
    stays.unwrap_or((first, ChosenBy::Default))
}

/// Whether both are the same line to me: a pull request or an issue is, whatever is known of it.
fn is_same(one: &Proposal, other: &Proposal) -> bool {
    match (one.item(), other.item()) {
        (Some(item), Some(other)) => {
            item.repository == other.repository && item.number == other.number
        }
        _ => one == other,
    }
}

/// How far the dialog is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stage {
    Filling,
    Making(Making),
    /// Not all of it was done. What is there stays, and making it again is not offered.
    HalfWay(Outcome),
}

/// A workspace that is being made, or whose session is being started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Making {
    /// The one that its [`Outcome`] answers.
    question: Question,
    workspace: WorkspaceAddress,
    /// What waits for the text of an item, while that is read. Nothing is made before.
    once_read: Option<Box<OnceRead>>,
    /// What I am told once its agent started: that it was not told the whole text.
    not_told: Option<NotTold>,
}

/// A workspace to make once the text of `item` is read, which its agent is told.
#[derive(Debug, Clone, PartialEq, Eq)]
struct OnceRead {
    start: Box<StartWorkspace>,
    agent: AgentToStart,
    /// It names the item, and is all that the agent is told when the text cannot be read.
    message: FirstMessage,
    item: ForgeItem,
}

impl Making {
    pub(crate) fn item_that_is_read(&self) -> Option<&ForgeItem> {
        self.once_read.as_ref().map(|it| &it.item)
    }

    /// Takes in the text of the item, or why there is none, and returns what to make now. None when it did not wait for
    /// one.
    fn take_the_text(
        &mut self,
        answer: Result<ItemText, String>,
    ) -> Option<(Box<StartWorkspace>, Runs)> {
        let OnceRead {
            start,
            agent,
            message,
            item,
        } = *self.once_read.take()?;
        let told = answer.and_then(|text| {
            sessions::told(&message, &item, &text).map_err(|error| error.to_string())
        });
        let message = match told {
            Ok((message, TextTold::Whole)) => message,
            Ok((message, TextTold::Beginning)) => {
                self.not_told = Some(NotTold::whole_text(&item));
                message
            }
            Err(reason) => {
                self.not_told = Some(NotTold::text(&item, &reason));
                message
            }
        };
        let agent = AgentToStart {
            message: Some(message),
            ..agent
        };
        Some((start, Runs::Agent { agent }))
    }
}

/// The question for proposals that has no answer yet.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AskedProposals {
    question: Question,
    of: ProposeWorkspace,
    /// Which forges it asks, which is no part of what I filled in.
    asks: AskForge,
    after: Duration,
}

/// How long I type nothing before a number, a link or words of a title count as finished: each question about them goes
/// to a forge.
const FINISHED_AFTER: Duration = Duration::from_millis(600);

/// How many characters I type before a forge is asked for titles: fewer are in nearly every one.
const FEWEST_SEARCHED: usize = 3;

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
    /// How many times in a row the projects were asked for because the one of the form was still searched.
    asked_while_searched: u32,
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
    /// What the first session runs of the workspace that I last asked for, or none.
    asked_to_run: Option<Runs>,
    /// What I am told once its agent started, when it starts at the second time.
    pub(crate) not_told: Option<NotTold>,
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
    pub(crate) fn chosen_item(&self) -> Option<&ForgeItem> {
        self.current_one()?.item()
    }

    /// Whether what is filled in is anything to ask about: not when the field is empty.
    fn wants_a_proposal(&self) -> bool {
        let form = self.form.as_ref();
        form.is_some_and(|form| matches!(form.proposal(), Ok(Some(_))))
    }

    fn drop_proposals(&mut self, events: &mut Vec<StartEvent>) {
        let dropped = self.asked_proposals.take();
        events.extend(dropped.map(|_| StartEvent::ProposalsDropped));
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
    in_the_background: Vec<Making>,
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
            StartInput::ItemText { question, answer } => {
                self.make_what_waited_for_the_text(question, answer, &mut events);
            }
            StartInput::Ended { question, outcome } => self.end(question, outcome, &mut events),
        }
        self.ask_what_is_missing(&mut events);
        self.begin_at_the_first_line();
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
        let dialog = self.dialog.as_ref()?;
        let in_the_sessions = match dialog.menu {
            Some(Menu::Sessions(at)) => at != InSessions::Command,
            Some(Menu::List(_)) | None => false,
        };
        let of_the_sides = in_the_sessions.then(|| bound_to(&SIDE_KEYS, key, Focus::Menu));
        of_the_sides
            .flatten()
            .or_else(|| bound_to(&KEYS, key, Focus::Menu))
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
            asked_while_searched: 0,
            no_places: None,
            no_branches: None,
            form: place.map(|place| Form::at(place, &self.preferences)),
            proposed: None,
            problem: None,
            creates_once_proposed: false,
            asked_to_run: None,
            not_told: None,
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
                self.places = Some(places.after(self.places.as_ref()));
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

    /// Asks for the projects anew once the one of the form was searched. The daemon answers with the projects as they are,
    /// and with the branches only after the search, so these say that it ended.
    fn ask_what_the_search_found(&mut self, events: &mut Vec<StartEvent>) {
        let (Some(dialog), Some(places)) = (&self.dialog, &self.places) else {
            return;
        };
        let has_branches = |it: &&Form| it.branches.is_some();
        let Some(form) = dialog.form.as_ref().filter(has_branches) else {
            return;
        };
        let is_free = dialog.asked_places.is_none() && dialog.no_places.is_none();
        let was_searched = places.searched.contains(&form.place.project);
        if dialog.stage != Stage::Filling || !is_free || !was_searched {
            return;
        }
        // Not at once: the answer may still be from before the end of the search, and is then asked for once more.
        let times = dialog.asked_while_searched.saturating_add(1);
        let question = self.ask();
        if let Some(dialog) = &mut self.dialog {
            dialog.asked_places = Some(question);
            dialog.asked_while_searched = times;
        }
        events.push(StartEvent::PlacesAsked {
            question,
            after: wait_after(times),
        });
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

    fn take_proposals(&mut self, question: Question, answer: Result<Proposals, NoAnswer>) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let Some(AskedProposals { of, asks, .. }) =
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
        if let Some(before) = &mut dialog.proposed
            && before.of == of
            && before.is_said()
        {
            // The forges add to what was known. A line that I went to stays, also when theirs take its place.
            let is_mine = |answer: &Proposals| {
                before
                    .mine()
                    .is_none_or(|mine| answer.proposals.iter().any(|it| is_same(it, mine)))
            };
            if !answer.as_ref().is_ok_and(is_mine) {
                before.asked = asks;
                return;
            }
        }
        let before = dialog.proposed.take();
        let (at, chosen_by) = match &answer {
            Ok(answer) => at_first(&of, answer, before.as_ref()),
            Err(_) => (None, ChosenBy::Default),
        };
        dialog.proposed = Some(Proposed {
            of,
            answer,
            at,
            chosen_by,
            asked: asks,
        });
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
                    ask: first_ask(&propose.input),
                    ..propose.clone()
                },
                asks: propose.ask,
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
        self.ask_what_the_search_found(events);
        if let Some(dialog) = &mut self.dialog
            && !dialog.wants_a_proposal()
        {
            dialog.drop_proposals(events);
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
            if dialog.stage != Stage::Filling || !is_free {
                return None;
            }
            if let Some(proposed) = dialog.current() {
                return proposed.next_question().map(|it| (it, FINISHED_AFTER));
            }
            let is_looked_up = dialog
                .proposed_for_the_input()
                .is_some_and(|it| it.answer.is_ok());
            let after = match form.names_an_item() && !is_looked_up {
                true => FINISHED_AFTER,
                false => Duration::ZERO,
            };
            Some((wanted, after))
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
                (Some(Menu::List(list)), _) => {
                    let places = self.places.clone().unwrap_or_default();
                    let form = dialog.form.as_ref();
                    let lines = form.map(|form| menu::lines(list, form, &places).0);
                    if let Some(at) = lines.and_then(|lines| list.place_in(&lines)) {
                        self.choose_line(at);
                    }
                }
                (Some(Menu::Sessions(InSessions::Settings { at })), _) => {
                    if let Some(setting) = Setting::all().nth(*at) {
                        self.set(setting);
                    }
                }
                (Some(Menu::Sessions(InSessions::Sessions | InSessions::Command)), _) => {
                    dialog.menu = None;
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
                let was_open = match dialog.menu.take() {
                    Some(Menu::List(list)) => match list.of {
                        ListOf::Project => of == MenuOf::Project,
                        ListOf::Base => of == MenuOf::Base,
                    },
                    Some(Menu::Sessions(_)) => of == MenuOf::Session,
                    None => false,
                };
                if !was_open {
                    self.open_menu_of(of.field());
                }
            }
            StartCommand::Search { query } => {
                if let Some(Menu::List(list)) = &mut dialog.menu {
                    list.query = query;
                    list.at = None;
                }
            }
            StartCommand::ChooseSession { session } => {
                dialog.go_in_the_sessions(InSessions::Sessions);
                if let Some(form) = &mut dialog.form {
                    form.session = session;
                    dialog.problem = None;
                }
            }
            StartCommand::Set(setting) => self.set(setting),
            StartCommand::TypeCommand { text } => {
                if let Some(form) = &mut dialog.form
                    && form.command != text
                {
                    form.command = text;
                    dialog.problem = None;
                }
            }
            StartCommand::GoToCommand => {
                if dialog.starts(FirstSession::Shell) {
                    dialog.go_in_the_sessions(InSessions::Command);
                }
            }
            StartCommand::GoToSettings => {
                if dialog.starts(FirstSession::Claude) {
                    dialog.go_in_the_sessions(InSessions::Settings { at: 0 });
                } else if dialog.starts(FirstSession::Shell) {
                    dialog.go_in_the_sessions(InSessions::Command);
                }
            }
            StartCommand::GoToSessions => dialog.go_in_the_sessions(InSessions::Sessions),
            StartCommand::ChooseProposal { at } => {
                if let Some(proposed) = &mut dialog.proposed
                    && (proposed.first()..proposed.count()).contains(&at)
                {
                    proposed.go_to(Some(at));
                }
            }
            StartCommand::Type { field, text } => {
                if let Some(form) = &mut dialog.form {
                    let was_empty = form.input.trim().is_empty();
                    let typed = match field {
                        Field::Name => &mut form.name,
                        Field::Branch => &mut form.branch,
                        _ => &mut form.input,
                    };
                    if *typed != text {
                        *typed = text;
                        dialog.problem = None;
                    }
                    // An emptied field is a fresh start: what I went to was about other words.
                    if !was_empty && form.input.trim().is_empty() {
                        dialog.proposed = None;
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

    /// Has the agent start with `setting`, and goes to its line.
    fn set(&mut self, setting: Setting) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        if let Some(form) = &mut dialog.form {
            match setting {
                Setting::Model(model) => form.model = model,
                Setting::Told(told) => form.told = told,
            }
            dialog.problem = None;
        }
        if let Some(at) = Setting::all().position(|it| it == setting) {
            dialog.go_in_the_sessions(InSessions::Settings { at });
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
        let of = match of {
            MenuOf::Project => ListOf::Project,
            MenuOf::Base if dialog.starts_on_one_that_is_there() => return,
            MenuOf::Base => ListOf::Base,
            MenuOf::Session => {
                dialog.menu = Some(Menu::Sessions(InSessions::Sessions));
                return;
            }
        };
        let mut menu = List {
            of,
            query: String::new(),
            at: None,
        };
        let (lines, _) = menu::lines(&menu, form, &places);
        let chosen = lines.into_iter().find(|line| line.shown.is_chosen);
        menu.at = chosen.map(|line| line.choice);
        dialog.menu = Some(Menu::List(menu));
    }

    /// Has me at the first line of the open list when I am at none yet.
    fn begin_at_the_first_line(&mut self) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        if let (Some(Menu::List(list)), Some(form)) = (&mut dialog.menu, &dialog.form)
            && list.at.is_none()
        {
            let places = self.places.clone().unwrap_or_default();
            let lines = menu::lines(list, form, &places).0.into_iter();
            list.at = lines.map(|line| line.choice).next();
        }
    }

    /// Goes `by` lines on in the open list, or among what was proposed.
    fn step(&mut self, by: isize) {
        let places = self.places.clone().unwrap_or_default();
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let to =
            |at: usize, count: usize| at.saturating_add_signed(by).min(count.saturating_sub(1));
        // The list of the sessions goes round.
        let round = |at: usize, count: usize| {
            let to = at as isize + by;
            to.rem_euclid(count as isize) as usize
        };
        match (&mut dialog.menu, &mut dialog.form) {
            (Some(Menu::List(list)), Some(form)) => {
                let (lines, _) = menu::lines(list, form, &places);
                let next = match list.place_in(&lines) {
                    Some(at) => to(at, lines.len()),
                    None => 0,
                };
                list.at = lines.into_iter().nth(next).map(|line| line.choice);
            }
            (Some(Menu::Sessions(InSessions::Settings { at })), _) => {
                *at = round(*at, Setting::all().count());
            }
            (Some(Menu::Sessions(at)), Some(form)) => {
                *at = InSessions::Sessions;
                let all = FirstSession::ALL;
                let now = all.iter().position(|it| *it == form.session);
                form.session = all[round(now.unwrap_or(0), all.len())];
                dialog.problem = None;
            }
            _ if dialog.field.menu().is_some() => {
                let field = dialog.field;
                self.open_menu_of(field);
            }
            _ => {
                if let Some(proposed) = &mut dialog.proposed {
                    let (first, count) = (proposed.first(), proposed.count());
                    proposed.go_to(match proposed.at {
                        _ if first >= count => None,
                        None => Some(first),
                        Some(at) => Some(to(at, count).max(first)),
                    });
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
        let (Some(Menu::List(menu)), Some(form)) = (&dialog.menu, &mut dialog.form) else {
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
        }
    }

    fn create(&mut self, events: &mut Vec<StartEvent>) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        match &dialog.stage {
            Stage::Making(_) => {}
            Stage::HalfWay(Outcome::SessionNotStarted {
                workspace,
                directory: Some(directory),
                ..
            }) => {
                let (workspace, directory) = (workspace.clone(), directory.clone());
                let runs = dialog.asked_to_run.clone();
                let not_told = dialog.not_told.clone();
                let question = self.ask();
                self.make(
                    Making {
                        question,
                        workspace: workspace.clone(),
                        once_read: None,
                        not_told,
                    },
                    events,
                );
                events.push(StartEvent::SessionAsked {
                    question,
                    workspace,
                    directory,
                    runs: runs.unwrap_or(Runs::Shell),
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
                let session = match sessions::runs(form, dialog.chosen_item()) {
                    Ok(session) => session,
                    Err(why) => return self.say_what_is_unfit(&why),
                };
                let item = dialog.chosen_item().cloned();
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
                });
                self.prefer_what_is_filled_in(events);
                let question = self.ask();
                if let Some(dialog) = &mut self.dialog {
                    dialog.asked_to_run.clone_from(&session);
                }
                let mut making = Making {
                    question,
                    workspace,
                    once_read: None,
                    not_told: None,
                };
                // An agent that is told of an item gets its text too.
                let asked = match (session, item) {
                    (
                        Some(Runs::Agent {
                            agent:
                                AgentToStart {
                                    message: Some(message),
                                    cli,
                                    model,
                                },
                        }),
                        Some(item),
                    ) => {
                        let read = ReadItemText {
                            repository: item.repository.clone(),
                            number: item.number,
                        };
                        let agent = AgentToStart {
                            cli,
                            model,
                            message: None,
                        };
                        making.once_read = Some(Box::new(OnceRead {
                            start,
                            agent,
                            message,
                            item,
                        }));
                        StartEvent::ItemTextAsked { question, read }
                    }
                    (session, _) => StartEvent::WorkspaceAsked {
                        question,
                        start,
                        session,
                    },
                };
                self.make(making, events);
                events.push(asked);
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
        match sessions::runs(form, None) {
            Ok(_) => dialog.creates_once_proposed = true,
            Err(why) => self.say_what_is_unfit(&why),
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

    /// Says why the first session cannot start with what I typed, and goes where I type it.
    fn say_what_is_unfit(&mut self, why: &Unfit) {
        if let Some(dialog) = &mut self.dialog {
            match why {
                Unfit::Command(_) => dialog.go_in_the_sessions(InSessions::Command),
                Unfit::Message(_) => {
                    dialog.menu = None;
                    dialog.field = Field::StartFrom;
                }
            }
            dialog.problem = Some(words::unfit(why));
        }
    }

    /// Has the next dialog start with what is filled in.
    fn prefer_what_is_filled_in(&mut self, events: &mut Vec<StartEvent>) {
        let Some(form) = self.dialog.as_ref().and_then(|it| it.form.as_ref()) else {
            return;
        };
        let mut preferences = StartPreferences {
            session: form.session,
            model: form.model,
            told: form.told,
            command: self.preferences.command.clone(),
        };
        // One that I typed and did not run is not the last one.
        if form.session == FirstSession::Shell {
            preferences.command = form.command.trim().to_owned();
        }
        if preferences != self.preferences {
            self.preferences = preferences;
            events.push(StartEvent::PreferencesChanged);
        }
    }

    /// Makes what `question` waited for, now that it is known what the item says, or that it cannot be read. It goes on
    /// also when I closed the dialog.
    fn make_what_waited_for_the_text(
        &mut self,
        question: Question,
        answer: Result<ItemText, String>,
        events: &mut Vec<StartEvent>,
    ) {
        let in_the_dialog = self
            .dialog
            .as_mut()
            .and_then(|dialog| match &mut dialog.stage {
                Stage::Making(making) => Some((making, Some(&mut dialog.asked_to_run))),
                Stage::Filling | Stage::HalfWay(_) => None,
            });
        let behind = self.in_the_background.iter_mut().map(|it| (it, None));
        let mut all = in_the_dialog.into_iter().chain(behind);
        let Some((making, asked_to_run)) = all.find(|(it, _)| it.question == question) else {
            return;
        };
        let Some((start, session)) = making.take_the_text(answer) else {
            return;
        };
        let session = Some(session);
        if let Some(asked_to_run) = asked_to_run {
            asked_to_run.clone_from(&session);
        }
        events.push(StartEvent::WorkspaceAsked {
            question,
            start,
            session,
        });
    }

    fn make(&mut self, making: Making, events: &mut Vec<StartEvent>) {
        if let Some(dialog) = &mut self.dialog {
            dialog.menu = None;
            dialog.problem = None;
            // What I make is chosen, so what else my words may be is not asked any more.
            dialog.drop_proposals(events);
            dialog.stage = Stage::Making(making);
        }
    }

    /// Goes to the workspace that is there: the one that was proposed to open, or the one that was made half.
    fn open_the_workspace(&mut self, events: &mut Vec<StartEvent>) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        let (workspace, session) = match (&dialog.stage, dialog.chosen()) {
            (
                Stage::HalfWay(
                    Outcome::CommandNotStarted {
                        workspace, session, ..
                    }
                    | Outcome::CommandNotKnown {
                        workspace, session, ..
                    }
                    | Outcome::AgentNotStarted {
                        workspace, session, ..
                    },
                ),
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
        if let Some(mut dialog) = self.dialog.take() {
            dialog.drop_proposals(events);
            if let Stage::Making(making) = dialog.stage {
                self.in_the_background.push(making);
            }
            events.push(StartEvent::Closed);
        }
    }

    fn end(&mut self, question: Question, outcome: Outcome, events: &mut Vec<StartEvent>) {
        let is_it = |making: &Making| making.question == question;
        if let Some(at) = self.in_the_background.iter().position(is_it) {
            let making = self.in_the_background.remove(at);
            let toast = match &outcome {
                Outcome::Made { workspace, .. } => making.not_told.map(|it| it.toast(workspace)),
                other => words::toast(&making.workspace, other, making.not_told.as_ref()),
            };
            events.extend(toast.map(StartEvent::Say));
            return;
        }
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        let not_told = match &dialog.stage {
            Stage::Making(making) if is_it(making) => making.not_told.clone(),
            _ => return,
        };
        match outcome {
            Outcome::Made { workspace, session } => {
                dialog.stage = Stage::Filling;
                self.close(events);
                let not_told = not_told.map(|it| it.toast(&workspace));
                events.push(StartEvent::WorkspaceChosen { workspace, session });
                events.extend(not_told.map(StartEvent::Say));
            }
            Outcome::NotMade { reason } => dialog.fill_in_again(reason),
            Outcome::NotAnswered { reason } => {
                dialog.stay_at_the_same(words::not_answered(&reason, not_told.as_ref()));
            }
            half_way => {
                dialog.not_told = not_told;
                dialog.stage = Stage::HalfWay(half_way);
            }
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

    /// Goes back to what I filled in, with why it is not known whether it was made. The name that was asked for stays: when
    /// it was made, that name is refused, and one that is proposed anew would make a second workspace.
    fn stay_at_the_same(&mut self, problem: String) {
        self.stage = Stage::Filling;
        self.problem = Some(problem);
        if let Some(proposed) = &mut self.proposed {
            proposed.go_to(proposed.at);
            // What the forges would add may be the same item with a workspace of another name.
            proposed.asked = AskForge::IfOn;
        }
    }

    fn starts(&self, session: FirstSession) -> bool {
        self.form.as_ref().is_some_and(|it| it.session == session)
    }

    /// Goes to this place in the list of the sessions, which is open then.
    fn go_in_the_sessions(&mut self, at: InSessions) {
        self.field = Field::Session;
        self.menu = Some(Menu::Sessions(at));
    }

    /// Has the branches of another place asked for.
    fn forget_the_branches(&mut self) {
        self.asked_branches = None;
        self.no_branches = None;
        self.asked_while_searched = 0;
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
