//! The overview of a change: what its forge says of its pull request in full, and where I am in it.
//!
//! [`Overview`] is told what the stream of the change says, and holds it in the order that it is shown in: the checks with
//! the ones that failed first, and what happened with the newest first. What somebody wrote is a [`Writing`], which is read as
//! [`komrade_hq_prose`] when it is first drawn: most of it never is, and it comes while something else is on the screen. What a
//! window shows of it is its [`OverviewView`]. What opens and
//! closes it is a command of the change that it is of.

use std::sync::{Arc, OnceLock};

use komrade_hq_prose::{Block, Html, Numbers, WebPage};
use komrade_hq_shell::{Focus, Group, Kind, Named, command_for};
use komrade_review_api::{
    ChangeSummary, Check, CheckState, Checks, Concern, ContentNow, ContentState, ForgeVerdict,
    Happened, HeadChecks, ItemText, LastSaid, LongText, PullRequestContent, Pushed, ReadContent,
    Shown, StackPlace, StackedChange, Timeline, Timestamp, WhyNotRead,
};

mod rows;
pub mod words;

pub use rows::{Part, Row};

/// How many characters of a commit are shown.
const SHORT_COMMIT: usize = 7;

/// How many blocks of an entry of the timeline are shown: each is drawn whenever a part of the entry is in sight.
const MOST_BLOCKS: usize = 60;

/// What the overview shows of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewView {
    pub pull_request: Option<PullRequestLine>,
    /// Its stack, when it is in one.
    pub stack: Option<StackView>,
    /// Why there is nothing, or nothing new, of its forge.
    pub notice: Option<Notice>,
    /// What its forge said last.
    pub said: Option<SaidView>,
    /// Where I am.
    pub place: Option<Place>,
    /// How often I went somewhere in it with a key, or folded something. What draws it brings `place` in sight once this is another number, and not when
    /// the place changed by itself: then I may be reading something else.
    pub went: u64,
}

/// The stack of a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackView {
    pub place: StackPlace,
    /// From the trunk up. A forge that keeps the stack can count more than review knows.
    pub changes: Vec<StackLine>,
}

/// One change of a stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackLine {
    pub is: InStack,
    pub change: StackedChange,
}

/// Which change of its stack it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InStack {
    /// The one that the overview is of.
    Here,
    Another,
}

/// What names a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestLine {
    pub number: u64,
    pub title: String,
    pub draft: bool,
    pub author: String,
    pub is_mine: bool,
    /// The branch it merges into.
    pub base: Option<String>,
    pub page: Option<WebPage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The stream of the change said nothing yet.
    NotSaid,
    /// No forge knows a pull request of the change.
    NoPullRequest,
    /// It has one, and the daemon says no more of it: it is of a version that does not.
    NotTold,
    /// The forge is asked.
    Reading,
    NotRead(WhyNotRead),
}

/// What a forge said of a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaidView {
    /// When.
    pub at: Timestamp,
    pub age: Age,
    pub checks_are: ChecksAre,
    pub passed: Passed,
    pub said: Arc<Said>,
}

/// Whether it may be other by now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    Current,
    /// The forge did not answer since.
    Old,
}

/// Which commit the checks are of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecksAre {
    OfTheHead,
    /// The pull request is at another one by now.
    OfAnother {
        commit: String,
    },
}

/// Whether the checks that passed are listed, or one line that counts them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Passed {
    #[default]
    Counted,
    Listed,
}

/// What a forge said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// The number of the pull request that it is about.
    number: Option<u64>,
    head_commit: String,
    pub description: Writing,
    pub checks: ChecksSaid,
    /// The newest first.
    pub entries: Vec<Entry>,
    /// That it was opened, which is under all of them.
    pub opened: Entry,
    /// How many there are besides: older ones, and those that I may not read.
    pub entries_left_out: u32,
}

/// What somebody wrote.
#[derive(Debug, Clone)]
pub struct Writing {
    text: ItemText,
    numbers: Numbers,
    /// The text, once somebody asked for it.
    blocks: OnceLock<Vec<Block>>,
    pub shown: Shown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChecksSaid {
    Known {
        counts: Checks,
        /// The ones that failed, and then those that still run.
        open: Vec<CheckLine>,
        passed: Vec<CheckLine>,
        left_out: u32,
    },
    /// The forge did not say them, which is not that there are none.
    NotSaid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckLine {
    pub name: String,
    pub state: CheckState,
    pub page: Option<WebPage>,
}

/// Something that happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: EntryId,
    pub by: Option<String>,
    pub at: Timestamp,
    pub what: Did,
    pub text: Writing,
    pub page: Option<WebPage>,
}

/// What names an entry, also after others came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryId(String);

/// What somebody did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Did {
    Opened,
    /// One commit after the other, up to `last`.
    Commits {
        count: usize,
        last: String,
    },
    Pushed {
        head: Option<String>,
        how: Pushed,
    },
    Commented,
    Reviewed {
        verdict: ForgeVerdict,
        comments: u32,
    },
    Merged {
        commit: Option<String>,
    },
}

/// Something in the overview that I can be at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Stack,
    /// Another change of the stack, by its branch.
    StackedChange {
        branch: String,
    },
    Check {
        name: String,
        page: Option<WebPage>,
    },
    /// The line of the checks that passed.
    Passed,
    Description,
    Entry(EntryId),
}

/// Something I do in the overview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverviewCommand {
    Next,
    Previous,
    /// I clicked `place`.
    GoTo {
        place: Place,
    },
    GoToStack,
    /// Open the page of what I am at, or list the checks that passed.
    Open,
    /// List the checks that passed, or only count them.
    TogglePassed,
    /// Open the page of a link that I clicked.
    OpenPage {
        page: WebPage,
    },
    /// Have review ask the forge again.
    AskAgain,
}

/// What happened in the overview that the rest of the app may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverviewEvent {
    /// I want this page in the browser.
    PageOpened { page: WebPage },
    /// The forge is to be asked again.
    AskedAgain,
    /// I want to go to the change of `branch`, another one of the stack.
    WentTo { branch: String },
}

/// The commands of the overview, with their keys. They run while it is open and has the keys.
pub const COMMANDS: &[Named<OverviewCommand, OverviewView>] = &[
    Named::new(
        "Next in the overview",
        Group::Changes,
        Kind::Moves,
        OverviewCommand::Next,
        |overview: &OverviewView| !overview.places().is_empty(),
    )
    .with_keys("↓", &["down"])
    .repeating(),
    Named::new(
        "Previous in the overview",
        Group::Changes,
        Kind::Moves,
        OverviewCommand::Previous,
        |overview: &OverviewView| !overview.places().is_empty(),
    )
    .with_keys("↑", &["up"])
    .repeating(),
    Named::new(
        "Open what I am at",
        Group::Changes,
        Kind::Acts,
        OverviewCommand::Open,
        |overview: &OverviewView| {
            let place = overview.place.as_ref();
            place.is_some_and(|it| match it {
                Place::Passed | Place::StackedChange { .. } => true,
                Place::Stack | Place::Check { .. } | Place::Description | Place::Entry(_) => {
                    overview.page_of(it).is_some()
                }
            })
        },
    )
    .with_keys("⏎", &["enter"]),
];

/// What one change holds for its overview.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overview {
    /// None until the stream of the change said something.
    state: Option<ContentState>,
    last: Option<(Timestamp, Arc<Said>)>,
    passed: Passed,
    place: Option<Place>,
    went: u64,
}

impl Overview {
    /// The stream of the change begins, or begins again, with `content`.
    pub fn begin(&mut self, content: PullRequestContent, summary: &ChangeSummary) {
        let state = content.state;
        let held = self.last.as_ref();
        let held = held.filter(|(_, said)| said.is_of(summary));
        let last = match (content.last, held) {
            (Some(last), _) => LastSaid::Another(last),
            (None, Some((at, _))) => match &state {
                // A daemon that just started still reads what the one before it knew.
                ContentState::Reading => LastSaid::Same { at: *at },
                ContentState::NoPullRequest | ContentState::Read | ContentState::NotRead { .. } => {
                    LastSaid::Nothing
                }
            },
            (None, None) => LastSaid::Nothing,
        };
        self.take(ContentNow { state, last }, summary);
    }

    /// The forge's part of the change stands as `now` says. I stay where I am, or next to it when that is gone.
    pub fn take(&mut self, now: ContentNow, summary: &ChangeSummary) {
        // Without a place there is none to keep, and the description is not read to find it.
        let before = self.place.as_ref().map(|_| self.places());
        self.state = Some(now.state);
        match now.last {
            LastSaid::Nothing => self.last = None,
            LastSaid::Same { at } => {
                if let Some((was, _)) = &mut self.last {
                    *was = at;
                }
            }
            LastSaid::Another(last) => {
                self.last = Some((last.at, Arc::new(Said::read(last, summary))));
            }
        }
        self.stay_near(&before.unwrap_or_default());
    }

    /// What it shows of the change of `branch`, of which `summary` is known.
    pub fn view(&self, branch: &str, summary: &ChangeSummary) -> OverviewView {
        let pull_request = summary.pull_request.as_ref();
        let notice = match &self.state {
            None => Some(Notice::NotSaid),
            Some(ContentState::NoPullRequest) => Some(match pull_request {
                Some(_) => Notice::NotTold,
                None => Notice::NoPullRequest,
            }),
            Some(ContentState::Reading) => Some(Notice::Reading),
            Some(ContentState::NotRead { why }) => Some(Notice::NotRead(why.clone())),
            Some(ContentState::Read) => None,
        };
        let age = match notice {
            Some(Notice::NotRead(_)) => Age::Old,
            _ => Age::Current,
        };
        let head = pull_request.map(|it| it.head_commit.as_str());
        let place = self.place.clone().map(|place| match place {
            Place::StackedChange { branch } if !is_in_the_stack(&branch, summary) => Place::Stack,
            place => place,
        });
        OverviewView {
            pull_request: pull_request.map(|it| PullRequestLine {
                number: it.number,
                title: it.title.clone(),
                draft: it.draft,
                author: it.author.clone(),
                is_mine: it.concern == Some(Concern::OpenedByMe),
                base: summary.base.clone(),
                page: WebPage::new(&it.url),
            }),
            stack: summary.stack.clone().map(|place| StackView {
                place,
                changes: stack_lines(branch, summary),
            }),
            notice,
            said: self.last.as_ref().map(|(at, said)| SaidView {
                at: *at,
                age,
                checks_are: match head {
                    Some(head) if head != said.head_commit => ChecksAre::OfAnother {
                        commit: short(&said.head_commit),
                    },
                    _ => ChecksAre::OfTheHead,
                },
                passed: self.passed,
                said: Arc::clone(said),
            }),
            place,
            went: self.went,
        }
    }

    /// Runs `command` in the overview of the change of `branch`, of which `summary` is known.
    pub fn run(
        &mut self,
        command: OverviewCommand,
        branch: &str,
        summary: &ChangeSummary,
    ) -> Option<OverviewEvent> {
        let view = self.view(branch, summary);
        match command {
            OverviewCommand::Next
            | OverviewCommand::Previous
            | OverviewCommand::GoToStack
            | OverviewCommand::TogglePassed
            | OverviewCommand::Open => self.went += 1,
            // What I click is in sight, and I may be reading in the middle of it.
            OverviewCommand::GoTo { .. }
            | OverviewCommand::OpenPage { .. }
            | OverviewCommand::AskAgain => {}
        }
        match command {
            OverviewCommand::Next => self.step(&view, |at| at + 1),
            OverviewCommand::Previous => self.step(&view, |at| at.saturating_sub(1)),
            OverviewCommand::GoTo { place } => {
                if view.places().contains(&place) {
                    self.place = Some(place);
                }
            }
            OverviewCommand::GoToStack => {
                if view.stack.is_some() {
                    self.place = Some(Place::Stack);
                }
            }
            OverviewCommand::TogglePassed => self.toggle_passed(),
            OverviewCommand::Open => match &view.place {
                Some(Place::Passed) => self.toggle_passed(),
                Some(Place::StackedChange { branch }) => {
                    let branch = branch.clone();
                    return Some(OverviewEvent::WentTo { branch });
                }
                Some(place) => {
                    let page = view.page_of(place)?;
                    return Some(OverviewEvent::PageOpened { page });
                }
                None => {}
            },
            OverviewCommand::OpenPage { page } => {
                return Some(OverviewEvent::PageOpened { page });
            }
            OverviewCommand::AskAgain => return Some(OverviewEvent::AskedAgain),
        }
        None
    }

    /// Goes from where I am to where `to` leads, and to the first place when I am at none.
    fn step(&mut self, view: &OverviewView, to: fn(usize) -> usize) {
        let mut places = view.places();
        let Some(last) = places.len().checked_sub(1) else {
            return;
        };
        let at = places.iter().position(|it| Some(it) == view.place.as_ref());
        let next = at.map_or(0, |at| to(at).min(last));
        self.place = Some(places.swap_remove(next));
    }

    fn toggle_passed(&mut self) {
        self.passed = match self.passed {
            Passed::Counted => Passed::Listed,
            Passed::Listed => Passed::Counted,
        };
        // Who is at one of them goes to the line that counts them.
        let places = self.places();
        let is_gone = |it: &Place| matches!(it, Place::Check { .. }) && !places.contains(it);
        if self.place.as_ref().is_some_and(is_gone) {
            self.place = Some(Place::Passed);
        }
    }

    /// The places of what the forge said. The stack is none of them.
    fn places(&self) -> Vec<Place> {
        let said = self.last.as_ref();
        said.map_or_else(Vec::new, |(_, said)| said.places(self.passed))
    }

    /// When the place that I was at among `before` is gone, I am at the check of its name, which has another page after a
    /// push, and else at what stands there now.
    fn stay_near(&mut self, before: &[Place]) {
        let Some(place) = self.place.as_ref().filter(|it| match it {
            Place::Stack | Place::StackedChange { .. } => false,
            Place::Check { .. } | Place::Passed | Place::Description | Place::Entry(_) => true,
        }) else {
            return;
        };
        let mut places = self.places();
        if places.contains(place) {
            return;
        }
        if let (Place::Check { name, .. }, Some((_, said))) = (place, &self.last)
            && let Some(there) = said.place_of_the_check(name, self.passed)
        {
            self.place = Some(there);
            return;
        }
        let was = before.iter().position(|it| it == place).unwrap_or_default();
        let last = places.len().checked_sub(1);
        self.place = last.map(|last| places.swap_remove(was.min(last)));
    }
}

impl OverviewView {
    /// The same while no daemon is there that asks the forge: what it said before is not on its way again.
    pub(crate) fn while_nobody_asks(self) -> Self {
        let notice = match (self.notice, &self.said) {
            (Some(Notice::Reading), Some(_)) => None,
            (notice, _) => notice,
        };
        Self { notice, ..self }
    }

    /// What the forge calls me, which only a pull request of mine says.
    pub fn me(&self) -> Option<&str> {
        let mine = self.pull_request.as_ref().filter(|it| it.is_mine)?;
        Some(&mine.author)
    }

    /// Every place that I can be at, from the top to the bottom.
    pub fn places(&self) -> Vec<Place> {
        let stack = self.stack.iter().flat_map(|stack| {
            let changes = stack.changes.iter().filter_map(StackLine::place);
            [Place::Stack].into_iter().chain(changes)
        });
        let said = self.said.iter().flat_map(|it| it.said.places(it.passed));
        stack.chain(said).collect()
    }

    /// The page that `place` leads to.
    pub fn page_of(&self, place: &Place) -> Option<WebPage> {
        let said = || self.said.as_ref().map(|it| &it.said);
        match place {
            Place::Stack | Place::StackedChange { .. } | Place::Passed => None,
            Place::Check { page, .. } => page.clone(),
            Place::Description => self.pull_request.as_ref()?.page.clone(),
            Place::Entry(id) => said()?.entry(id)?.page.clone(),
        }
    }

    /// The command that `key` runs while the overview has the keys.
    pub fn command_for(&self, key: &str, focus: Focus) -> Option<OverviewCommand> {
        let command = command_for(COMMANDS, key, focus)?;
        let named = COMMANDS.iter().find(|it| it.command == command)?;
        (named.when)(self).then_some(command)
    }
}

impl Said {
    fn read(content: ReadContent, summary: &ChangeSummary) -> Self {
        let page = summary.pull_request.as_ref();
        let numbers = page.map_or_else(Numbers::default, |it| Numbers::next_to(it.number, &it.url));
        Self {
            number: page.map(|it| it.number),
            description: Writing::of(content.description, &numbers),
            checks: ChecksSaid::read(content.checks),
            entries_left_out: content.timeline.left_out,
            entries: entries(content.timeline, &numbers),
            opened: Entry {
                id: EntryId("opened".into()),
                by: content.opened.by,
                at: content.opened.at,
                what: Did::Opened,
                text: Writing::nothing(),
                page: page.and_then(|it| WebPage::new(&it.url)),
            },
            head_commit: content.head_commit,
        }
    }

    /// Whether it is about the pull request of `summary`. A branch has another one once its first one is closed.
    fn is_of(&self, summary: &ChangeSummary) -> bool {
        let now = summary.pull_request.as_ref().map(|it| it.number);
        now.is_some() && now == self.number
    }

    /// Where the check `name` is now: at its line, or at the one that counts it when it passed.
    fn place_of_the_check(&self, name: &str, shown: Passed) -> Option<Place> {
        let ChecksSaid::Known { open, passed, .. } = &self.checks else {
            return None;
        };
        let of_the_name = |lines: &[CheckLine]| {
            let line = lines.iter().find(|it| it.name == name);
            line.map(CheckLine::place)
        };
        of_the_name(open).or_else(|| {
            let listed = of_the_name(passed)?;
            Some(match shown {
                Passed::Counted => Place::Passed,
                Passed::Listed => listed,
            })
        })
    }

    fn places(&self, passed: Passed) -> Vec<Place> {
        let mut places = Vec::new();
        if let ChecksSaid::Known {
            open,
            passed: ended_well,
            ..
        } = &self.checks
        {
            places.extend(open.iter().map(CheckLine::place));
            if !ended_well.is_empty() {
                places.push(Place::Passed);
            }
            if passed == Passed::Listed {
                places.extend(ended_well.iter().map(CheckLine::place));
            }
        }
        if !self.description.blocks().is_empty() {
            places.push(Place::Description);
        }
        places.extend(self.entries.iter().map(|it| Place::Entry(it.id.clone())));
        places.push(Place::Entry(self.opened.id.clone()));
        each_once(places)
    }

    /// The entry of `id`, also when that is that it was opened.
    pub fn entry(&self, id: &EntryId) -> Option<&Entry> {
        self.entries
            .iter()
            .chain([&self.opened])
            .find(|it| it.id == *id)
    }
}

impl Writing {
    fn of(text: LongText, numbers: &Numbers) -> Self {
        Self {
            text: text.text,
            numbers: numbers.clone(),
            blocks: OnceLock::new(),
            shown: text.shown,
        }
    }

    fn nothing() -> Self {
        Self {
            text: ItemText::new(""),
            numbers: Numbers::default(),
            blocks: OnceLock::new(),
            shown: Shown::Whole,
        }
    }

    /// The blocks that it begins with, where many texts are under each other, and whether that is the whole of it.
    pub fn beginning(&self) -> (&[Block], Shown) {
        let blocks = self.blocks();
        match blocks.get(..MOST_BLOCKS) {
            Some(first) if blocks.len() > MOST_BLOCKS => (first, Shown::Cut),
            _ => (blocks, self.shown),
        }
    }

    /// The blocks of it, which are read the first time that somebody asks.
    pub fn blocks(&self) -> &[Block] {
        self.blocks.get_or_init(|| {
            komrade_hq_prose::read(self.text.as_str(), &self.numbers, Html::LeavesItsText)
        })
    }
}

/// Whether it was read already makes no difference.
impl PartialEq for Writing {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            text,
            numbers,
            blocks: _,
            shown,
        } = self;
        (text, numbers, shown) == (&other.text, &other.numbers, &other.shown)
    }
}

impl Eq for Writing {}

impl ChecksSaid {
    fn read(checks: HeadChecks) -> Self {
        let counts = checks.counted();
        let (HeadChecks::Known { checks, left_out }, Some(counts)) = (checks, counts) else {
            return Self::NotSaid;
        };
        let lines = |state: CheckState| {
            let of_it = checks.iter().filter(move |it| it.state == state);
            of_it.map(CheckLine::of)
        };
        Self::Known {
            counts,
            open: lines(CheckState::Failed)
                .chain(lines(CheckState::Running))
                .collect(),
            passed: lines(CheckState::Passed).collect(),
            left_out,
        }
    }
}

impl CheckLine {
    fn of(check: &Check) -> Self {
        Self {
            name: check.name.clone(),
            state: check.state,
            page: check.url.as_deref().and_then(WebPage::new),
        }
    }

    pub fn place(&self) -> Place {
        Place::Check {
            name: self.name.clone(),
            page: self.page.clone(),
        }
    }
}

/// What happened, the newest first: the order of the forge the other way round. Commits of one person with nothing
/// between them are one entry. What this app does not know is left out.
fn entries(timeline: Timeline, numbers: &Numbers) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for entry in timeline.entries {
        let (by, at) = (entry.by, entry.at);
        let page = |url: &str| WebPage::new(url);
        let (id, what, text, page) = match entry.what {
            Happened::Commit { commit, .. } => {
                if let Some(Entry {
                    by: before,
                    at: when,
                    what: Did::Commits { count, last },
                    ..
                }) = entries.last_mut()
                    && *before == by
                {
                    *count += 1;
                    *last = short(&commit);
                    *when = at;
                    continue;
                }
                let last = short(&commit);
                let what = Did::Commits { count: 1, last };
                (format!("commit {commit}"), what, Writing::nothing(), None)
            }
            Happened::Push { head, how } => {
                let id = format!("push {at} {}", head.as_deref().unwrap_or_default());
                let head = head.as_deref().map(short);
                (id, Did::Pushed { head, how }, Writing::nothing(), None)
            }
            Happened::Comment { text, url } => {
                let page = page(&url);
                (url, Did::Commented, Writing::of(text, numbers), page)
            }
            Happened::Review {
                verdict,
                text,
                comments,
                url,
            } => {
                let page = page(&url);
                let what = Did::Reviewed { verdict, comments };
                (url, what, Writing::of(text, numbers), page)
            }
            Happened::Merge { commit } => {
                let commit = commit.as_deref().map(short);
                let id = format!("merge {at}");
                (id, Did::Merged { commit }, Writing::nothing(), None)
            }
            Happened::Unknown => continue,
        };
        entries.push(Entry {
            id: EntryId(id),
            by,
            at,
            what,
            text,
            page,
        });
    }
    entries.reverse();
    entries
}

impl StackLine {
    /// The one that the overview is of is only read: I am there.
    pub fn place(&self) -> Option<Place> {
        match self.is {
            InStack::Here => None,
            InStack::Another => Some(Place::StackedChange {
                branch: self.change.branch.clone(),
            }),
        }
    }
}

fn is_in_the_stack(branch: &str, summary: &ChangeSummary) -> bool {
    let mut changes = summary.stack_changes.iter();
    changes.any(|it| it.branch == branch)
}

fn stack_lines(branch: &str, summary: &ChangeSummary) -> Vec<StackLine> {
    let lines = summary.stack_changes.iter().map(|change| StackLine {
        is: match change.branch == branch {
            true => InStack::Here,
            false => InStack::Another,
        },
        change: change.clone(),
    });
    lines.collect()
}

/// `places` without those that were there before. Two checks can have one name and one page, and a step from the second
/// would start at the first again.
fn each_once(places: Vec<Place>) -> Vec<Place> {
    let mut once: Vec<Place> = Vec::with_capacity(places.len());
    for place in places {
        if !once.contains(&place) {
            once.push(place);
        }
    }
    once
}

/// The beginning of `commit`, which is enough to know it by.
pub(crate) fn short(commit: &str) -> String {
    commit.chars().take(SHORT_COMMIT).collect()
}

#[cfg(test)]
mod tests {
    use komrade_review_api::{Opened, TimelineEntry};

    use super::*;

    /// A comment of anybody is as long and as odd as the forge lets it be, and it comes while something else is shown.
    #[test]
    fn nothing_that_somebody_wrote_is_read_before_somebody_looks_at_it() {
        let at = "2026-12-30T09:00:00Z".parse().expect("a moment");
        let text = |size: usize| LongText {
            text: ItemText::new("http-".repeat(size / 5)),
            shown: Shown::Cut,
        };
        let comments = (0..100).map(|nth| TimelineEntry {
            by: None,
            at,
            what: Happened::Comment {
                text: text(16 * 1024),
                url: format!("https://example.com/{nth}"),
            },
        });
        let content = PullRequestContent {
            state: ContentState::Read,
            last: Some(ReadContent {
                at,
                head_commit: "1".repeat(40),
                opened: Opened { by: None, at },
                description: text(64 * 1024),
                checks: HeadChecks::NotSaid,
                timeline: Timeline {
                    entries: comments.collect(),
                    left_out: 0,
                },
            }),
        };
        let summary = ChangeSummary::default();
        let mut overview = Overview::default();
        overview.begin(content.clone(), &summary);
        overview.begin(content, &summary);

        let said = overview.view("", &summary).said.expect("it was said").said;
        let read = || {
            let entries = said.entries.iter().map(|it| &it.text);
            let all = entries.chain([&said.description]);
            all.filter(|it| it.blocks.get().is_some()).count()
        };
        assert_eq!((said.entries.len(), read()), (100, 0));
        assert_eq!(said.entries[7].text.blocks().len(), 1);
        assert_eq!(read(), 1);
        overview.run(OverviewCommand::Next, "", &summary);
        assert_eq!(
            read(),
            2,
            "the description is a place when it says something"
        );
    }
}
