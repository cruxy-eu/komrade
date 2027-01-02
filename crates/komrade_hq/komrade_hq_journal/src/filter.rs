//! Which entries are listed: the facts or everything, with the words in them and what I chose of a column.

use komrade_journal_api::{Class, Entry, Kind, Subject};
use komrade_kernel::{ForgeHost, ProjectName, Repository};

use crate::forge;
use crate::words::{self, Who};

/// Which of the two sorts of entries are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    Facts,
    /// Komrade's own traffic too.
    Everything,
}

/// What the place lists, before anything narrows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listed {
    Journal(Shown),
    /// What this forge was asked, and what the way back leads to.
    Forge {
        host: ForgeHost,
        before: Shown,
    },
}

impl Default for Listed {
    fn default() -> Self {
        Self::Journal(Shown::default())
    }
}

/// What the entries have to be to be listed. Nothing that is missing here leaves one out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub listed: Listed,
    /// An entry has each of them, in any order.
    pub words: String,
    pub who: Option<Who>,
    pub what: Option<Topic>,
    pub place: Option<Within>,
}

/// A column that I choose something of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Who,
    What,
    Where,
}

/// What I can choose of a column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Who(Who),
    What(Topic),
    Where(Within),
}

/// Kinds that I look for together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    Agents,
    Sessions,
    Messages,
    Workspaces,
    Branches,
    PullRequests,
    Reviews,
    Daemon,
    HandedOver,
    Forges,
}

/// What a place is in. An entry of a change says its repository alone, and no project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Within {
    Project(ProjectName),
    Repository(Repository),
}

/// The choices of a column that are on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub column: Column,
    /// What came since it opened is not in it, so that nothing moves under me. The first one leaves nothing out.
    pub lines: Vec<Option<Choice>>,
    /// The line that I am at.
    pub at: usize,
}

impl Topic {
    const ALL: [Self; 10] = [
        Self::Agents,
        Self::Sessions,
        Self::Messages,
        Self::Workspaces,
        Self::Branches,
        Self::PullRequests,
        Self::Reviews,
        Self::Daemon,
        Self::HandedOver,
        Self::Forges,
    ];

    /// None of a kind that this app does not know.
    fn of(kind: &Kind) -> Option<Self> {
        Some(match kind {
            Kind::SessionStatusChanged { .. } => Self::Agents,
            Kind::SessionStarted | Kind::SessionEnded | Kind::MainSessionNamed => Self::Sessions,
            Kind::MessageSent { .. } => Self::Messages,
            Kind::WorkspacePlaced
            | Kind::WorkspaceAdopted
            | Kind::WorkspaceArchived
            | Kind::WorkspaceRemoved
            | Kind::WorkspaceWithdrawn => Self::Workspaces,
            Kind::ChangeAppeared | Kind::ChangeMoved { .. } | Kind::ChangeLeft => Self::Branches,
            Kind::PullRequestChanged { .. } => Self::PullRequests,
            Kind::VerdictGiven { .. } => Self::Reviews,
            Kind::DaemonStarted { .. } | Kind::EventsMissed { .. } => Self::Daemon,
            Kind::MessageHandedOver { .. } => Self::HandedOver,
            Kind::ForgeAsked { .. } => Self::Forges,
            Kind::Unknown => return None,
        })
    }

    /// Whether there are entries of it among those that are `shown`.
    fn is_in(self, shown: Shown) -> bool {
        match (self, shown) {
            (Self::HandedOver | Self::Forges, Shown::Facts) => false,
            (_, Shown::Everything)
            | (
                Self::Agents
                | Self::Sessions
                | Self::Messages
                | Self::Workspaces
                | Self::Branches
                | Self::PullRequests
                | Self::Reviews
                | Self::Daemon,
                Shown::Facts,
            ) => true,
        }
    }
}

impl Within {
    fn of(entry: &Entry) -> Option<Self> {
        if let Some(workspace) = words::workspace_of(entry) {
            return Some(Self::Project(workspace.project.clone()));
        }
        match entry.subject.as_ref()? {
            Subject::Change { repository, .. } => Some(Self::Repository(repository.clone())),
            Subject::Forge { .. }
            | Subject::Workspace { .. }
            | Subject::Session { .. }
            | Subject::Message { .. }
            | Subject::Unknown => None,
        }
    }
}

impl Shown {
    fn has(self, entry: &Entry) -> bool {
        match (self, entry.class) {
            // What is hidden is missed, so what is not known to be traffic is a fact.
            (Self::Everything, _) | (Self::Facts, Class::Fact | Class::Unknown) => true,
            (Self::Facts, Class::Traffic) => false,
        }
    }
}

impl Filter {
    pub(crate) fn lets_in(&self, entry: &Entry) -> bool {
        let is_shown = match &self.listed {
            Listed::Forge { host, .. } => forge::asked_of(entry) == Some(host),
            Listed::Journal(shown) => shown.has(entry),
        };
        let is_who = |who: &Who| words::who(entry.actor.as_ref()) == *who;
        is_shown
            && self.who.as_ref().is_none_or(is_who)
            && self
                .what
                .is_none_or(|it| Topic::of(&entry.kind) == Some(it))
            && self
                .place
                .as_ref()
                .is_none_or(|it| Within::of(entry).as_ref() == Some(it))
            && self.has_the_words(entry)
    }

    fn has_the_words(&self, entry: &Entry) -> bool {
        if self.words.trim().is_empty() {
            return true;
        }
        // The line of a question says something else among those of its forge.
        let of_a_question = self.forge().and_then(|_| forge::line(entry));
        let line = of_a_question.unwrap_or_else(|| {
            let topic = Topic::of(&entry.kind).map_or("", words::topic);
            format!("{} {topic}", words::line(entry))
        });
        let line = line.to_lowercase();
        let words = self.words.to_lowercase();
        words.split_whitespace().all(|word| line.contains(word))
    }

    /// Whether it leaves out more than what is [listed](Listed) does.
    pub fn is_narrowed(&self) -> bool {
        let Self {
            listed: _,
            words,
            who,
            what,
            place,
        } = self;
        !words.trim().is_empty() || who.is_some() || what.is_some() || place.is_some()
    }

    /// The facts or everything, when it is that which is listed, and not what a forge was asked.
    pub fn of_the_journal(&self) -> Option<Shown> {
        match self.listed {
            Listed::Forge { .. } => None,
            Listed::Journal(shown) => Some(shown),
        }
    }

    /// The forge whose questions are listed.
    pub fn forge(&self) -> Option<&ForgeHost> {
        match &self.listed {
            Listed::Forge { host, .. } => Some(host),
            Listed::Journal(_) => None,
        }
    }

    /// What is listed of the journal, now or once I am back there.
    pub(crate) fn shown(&self) -> Shown {
        match self.listed {
            Listed::Journal(shown) | Listed::Forge { before: shown, .. } => shown,
        }
    }

    /// Goes to what `forge` was asked, or back from there. What narrowed it was meant for what was listed before.
    pub(crate) fn goes_to(&mut self, forge: Option<ForgeHost>) {
        if self.forge() != forge.as_ref() {
            let before = self.shown();
            *self = Self {
                listed: match forge {
                    Some(host) => Listed::Forge { host, before },
                    None => Listed::Journal(before),
                },
                ..Self::default()
            };
        }
    }

    /// Without what narrows it.
    pub(crate) fn widened(&self) -> Self {
        Self {
            listed: self.listed.clone(),
            ..Self::default()
        }
    }

    pub(crate) fn shows(&mut self, shown: Shown) {
        self.listed = Listed::Journal(shown);
        self.what.take_if(|topic| !topic.is_in(shown));
    }

    /// What I chose of `column`.
    pub fn chosen(&self, column: Column) -> Option<Choice> {
        match column {
            Column::Who => self.who.clone().map(Choice::Who),
            Column::What => self.what.map(Choice::What),
            Column::Where => self.place.clone().map(Choice::Where),
        }
    }

    pub(crate) fn chooses(&mut self, column: Column, choice: Option<Choice>) {
        match column {
            Column::Who => self.who = None,
            Column::What => self.what = None,
            Column::Where => self.place = None,
        }
        match choice {
            Some(Choice::Who(who)) => self.who = Some(who),
            Some(Choice::What(topic)) => self.what = Some(topic),
            Some(Choice::Where(place)) => self.place = Some(place),
            None => {}
        }
    }

    /// The choices of `column` over `entries`, at the one that I made before.
    pub(crate) fn menu<'a>(
        &self,
        column: Column,
        entries: impl Iterator<Item = &'a Entry>,
    ) -> Menu {
        let entries = entries.filter(|it| self.shown().has(it));
        let chosen = self.chosen(column);
        let mut choices: Vec<Choice> = match column {
            Column::What => Topic::ALL
                .into_iter()
                .filter(|it| it.is_in(self.shown()))
                .map(Choice::What)
                .collect(),
            Column::Who => each(
                entries.filter_map(|it| match words::who(it.actor.as_ref()) {
                    Who::NotSaid => None,
                    who => Some(Choice::Who(who)),
                }),
            ),
            Column::Where => each(entries.filter_map(Within::of).map(Choice::Where)),
        };
        // Its last entry may have fallen out of the tail.
        choices.extend(chosen.clone().filter(|it| !choices.contains(it)));
        match column {
            Column::What => {}
            Column::Who | Column::Where => choices.sort_by_key(|it| match it {
                Choice::Who(Who::Me) => (0, String::new()),
                it => (1, words::choice(it)),
            }),
        }
        let lines: Vec<_> = [None]
            .into_iter()
            .chain(choices.into_iter().map(Some))
            .collect();
        Menu {
            column,
            at: lines.iter().position(|it| *it == chosen).unwrap_or(0),
            lines,
        }
    }
}

fn each(choices: impl Iterator<Item = Choice>) -> Vec<Choice> {
    choices.fold(Vec::new(), |mut all, it| {
        if !all.contains(&it) {
            all.push(it);
        }
        all
    })
}
