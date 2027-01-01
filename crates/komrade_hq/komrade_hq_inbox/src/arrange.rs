//! How the inbox is listed: which rows a filter and a search keep, and in which order they come.
//!
//! An item is a row of a group, with everything under it: a worktree with its stack. It stands under the heading of the
//! folder it is in.
//! A filter and a search keep an item whole or leave it out whole, so a stack is never torn.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use komrade_hq_shell::{ChangeRef, Timestamp, UnreadCounts, Within, by_number, by_path};
use komrade_kernel::{FolderName, ProjectName, SessionId};
use komrade_review_api::{Attachment, Group, Inbox, PullRequest, ReadState, Row};
use komrade_sessions_api::Session;

use crate::sessions::{AgentsAre, Sessions};
use crate::signs::{self, RollUps};
use crate::tiles;

/// Which items are listed: two views of the same list, "Workspaces" and "Inbox".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    /// Every item.
    #[default]
    All,
    /// What needs me: the items that have a row, themselves or under them, that is unread, whose checks failed or with a
    /// session that cannot go on without me, and the pull requests that have no workspace here.
    Inbox,
}

/// Which items are listed at all, whatever the filter: the line "Show" of Display options.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Show {
    #[default]
    Everything,
    /// Only the items that have a pull request, on their own row or on one under it.
    WithPullRequest,
}

/// How recent the last activity of an item is for it to be listed: the line "Changed in" of Display options.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChangedIn {
    /// The last 24 hours.
    LastDay,
    /// The last 7 days.
    LastWeek,
    /// The last 30 days.
    LastMonth,
    /// Any time: nothing is left out.
    #[default]
    AnyTime,
}

impl ChangedIn {
    /// How far back the window reaches, or `None` when it leaves nothing out.
    pub fn reach(self) -> Option<chrono::TimeDelta> {
        match self {
            Self::LastDay => Some(chrono::TimeDelta::days(1)),
            Self::LastWeek => Some(chrono::TimeDelta::days(7)),
            Self::LastMonth => Some(chrono::TimeDelta::days(30)),
            Self::AnyTime => None,
        }
    }

    /// The window one step wider, or `None` from any time.
    pub fn wider(self) -> Option<Self> {
        match self {
            Self::LastDay => Some(Self::LastWeek),
            Self::LastWeek => Some(Self::LastMonth),
            Self::LastMonth => Some(Self::AnyTime),
            Self::AnyTime => None,
        }
    }

    /// Whether an item whose last activity is `changed_at` is in the window at `now`.
    /// An item of which nothing is known counts as old.
    pub fn keeps(self, changed_at: Option<Timestamp>, now: Timestamp) -> bool {
        match self.reach() {
            None => true,
            Some(reach) => changed_at.is_some_and(|at| at >= now - reach),
        }
    }
}

/// Whether `group` is among those that the list is about.
pub(crate) fn is_within(group: &Group, within: &Within) -> bool {
    within.has(project_of(&group.id).as_ref())
}

/// The lines of Display options: settings of the app, which it keeps from one run to the next.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DisplayOptions {
    /// How recent an item is for it to be listed. It stays in the app: review knows no window of time.
    pub changed_in: ChangedIn,
    /// Which head of a change the read state of each item is worked out against. It travels to the back end.
    pub unread_counts: UnreadCounts,
    pub show: Show,
}

/// What a row has attached, by kind. A row may have none of them.
pub(crate) trait Attached {
    fn pull_request(&self) -> Option<&PullRequest>;
    /// The change it names: the repository and the branch that are attached to it. A row that names no branch
    /// names no change.
    fn change_ref(&self) -> Option<ChangeRef>;
    /// The first session it names, with the name of its tmux session when its source said one.
    fn session(&self) -> Option<(&SessionId, Option<&str>)> {
        self.sessions().next()
    }
    /// Every session it names, in the order of its source.
    fn sessions(&self) -> impl Iterator<Item = (&SessionId, Option<&str>)>;
    fn worktree(&self) -> Option<&str>;
    /// The branch it names, and the branch that one is compared with.
    fn branch(&self) -> Option<(&str, Option<&str>)>;
    /// The place of its branch in its stack, and how many branches that stack has.
    fn stack(&self) -> Option<(u32, u32)>;
}

impl Attached for Row {
    fn pull_request(&self) -> Option<&PullRequest> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::PullRequest(pull_request) => Some(pull_request),
                _ => None,
            })
    }

    fn change_ref(&self) -> Option<ChangeRef> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Branch {
                    repository, branch, ..
                } => Some(ChangeRef {
                    repository: repository.clone(),
                    branch: branch.clone(),
                }),
                _ => None,
            })
    }

    fn sessions(&self) -> impl Iterator<Item = (&SessionId, Option<&str>)> {
        self.attachments
            .iter()
            .filter_map(|attachment| match attachment {
                Attachment::Session { id, name } => Some((id, name.as_deref())),
                _ => None,
            })
    }

    fn worktree(&self) -> Option<&str> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Worktree { path } => Some(path.as_str()),
                _ => None,
            })
    }

    fn branch(&self) -> Option<(&str, Option<&str>)> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Branch { branch, base, .. } => Some((branch.as_str(), base.as_deref())),
                _ => None,
            })
    }

    fn stack(&self) -> Option<(u32, u32)> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Stack { position, size, .. } => Some((*position, *size)),
                _ => None,
            })
    }
}

/// How a pull request is called: `kp#13` with the code of its repository, and `#13` when that has none.
pub(crate) fn reference(pull_request: &PullRequest) -> String {
    let code = pull_request.code.as_ref();
    let code = code.map(ToString::to_string).unwrap_or_default();
    format!("{code}#{}", pull_request.number)
}

/// Whether `item` needs me: a row of it is unread, or has a pull request with a failed check or one that no workspace
/// has, or one of its `sessions` cannot go on without me.
pub(crate) fn needs_me(item: &Row, sessions: &Sessions) -> bool {
    let waits = |row: &Row| {
        let of_its_pull_request = |pull_request: &PullRequest| {
            let failed = pull_request.checks.is_some_and(|checks| checks.failed > 0);
            failed || tiles::has_no_workspace(row)
        };
        is_unread(row) || row.pull_request().is_some_and(of_its_pull_request)
    };
    with_rows_under(item).into_iter().any(waits) || signs::waits_for_me(item, sessions)
}

/// Whether review says that the change of `row` is unread, for the head that counts.
pub(crate) fn is_unread(row: &Row) -> bool {
    matches!(row.state, Some(ReadState::Unread { .. }))
}

/// A row and every row under it, the row first and each row before the ones under it.
pub(crate) fn with_rows_under(row: &Row) -> Vec<&Row> {
    let mut rows = vec![row];
    for child in &row.children {
        rows.extend(with_rows_under(child));
    }
    rows
}

/// The words of a search, in lower case. A search with no word keeps every item.
pub(crate) fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// What the sessions of the daemon's machine say of the ones that `row` names.
pub(crate) fn sessions_of<'a>(
    row: &'a Row,
    sessions: &'a Sessions,
) -> impl Iterator<Item = &'a Session> {
    row.sessions().filter_map(|(id, _)| sessions.get(id))
}

/// Whether one row has every word, in any order, in what a search reads of it:
/// its title, also as it is called alone, the number, the title and the author of its pull request, its branch, the
/// name of each of its `sessions` and what that is about, and the title of its group and the folders that its `item`
/// is in.
pub(crate) fn has_words(
    group: &Group,
    item: &Row,
    row: &Row,
    sessions: &Sessions,
    words: &[String],
) -> bool {
    // Every message comes by here, and mostly there is no search.
    if words.is_empty() {
        return true;
    }
    let mut read = vec![row.title.to_lowercase()];
    read.extend(row.full_title.as_deref().map(str::to_lowercase));
    read.extend(group.title.as_deref().map(str::to_lowercase));
    read.extend(item.folders.iter().map(|folder| folder.to_lowercase()));
    read.extend(row.branch().map(|(branch, _)| branch.to_lowercase()));
    if let Some(pull_request) = row.pull_request() {
        read.push(reference(pull_request));
        read.push(pull_request.title.to_lowercase());
        read.push(pull_request.author.to_lowercase());
    }
    for session in sessions_of(row, sessions) {
        read.push(session.name.to_lowercase());
        read.extend(session.prompt.as_deref().map(str::to_lowercase));
    }
    words
        .iter()
        .all(|word| read.iter().any(|text| text.contains(word.as_str())))
}

/// What decides which items are listed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Listing<'a> {
    pub(crate) within: &'a Within,
    pub(crate) filter: Filter,
    pub(crate) show: Show,
    pub(crate) changed_in: ChangedIn,
    pub(crate) words: &'a [String],
    /// The sessions as they were last said, which a search reads and which say what waits for me: nothing moves while
    /// their stream is away for a moment, and after that none has an agent.
    pub(crate) sessions: &'a Sessions,
    pub(crate) roll_ups: &'a RollUps,
    /// The same while their stream is open: without it a tile has no line of a session.
    pub(crate) said_sessions: Option<&'a Sessions>,
    /// The selected row: `Inbox` and the time filter keep the item it is in, so the item I am on does not leave
    /// under me.
    pub(crate) selected: Option<&'a str>,
    /// The headings whose items are not drawn. A search draws them all the same.
    pub(crate) collapsed: &'a BTreeSet<HeadingId>,
    /// The moment the app was handed with its last input, which the age of an item is judged at.
    pub(crate) now: Timestamp,
}

impl Listing<'_> {
    pub(crate) fn agents_are(&self) -> AgentsAre {
        match self.said_sessions {
            Some(_) => AgentsAre::Known,
            None => AgentsAre::NotSaid,
        }
    }
}

/// An item that Display options and the words of a search keep.
#[derive(Debug, Clone, Copy)]
struct Kept {
    /// Whether `Inbox` keeps it too.
    in_the_inbox: bool,
    /// Whether it needs me. `Inbox` keeps the selected item also when it does not.
    needs_me: bool,
    /// Whether the time filter keeps it too.
    in_time: bool,
}

impl Listing<'_> {
    /// What `Inbox` and the time filter do to `item` of `group`, or none when anything else leaves it out. A search
    /// looks past the time filter, and Display options leave out nothing with a session that waits for me.
    fn keeps(&self, group: &Group, item: &Row) -> Option<Kept> {
        let rows = with_rows_under(item);
        let waits_for_me = signs::waits_for_me(item, self.sessions);
        let shown = match self.show {
            _ if waits_for_me => true,
            Show::Everything => true,
            Show::WithPullRequest => rows.iter().any(|row| row.pull_request().is_some()),
        };
        let found = rows
            .iter()
            .any(|row| has_words(group, item, row, self.sessions, self.words));
        if !(shown && found) {
            return None;
        }
        let holds_the_selection = rows
            .iter()
            .any(|row| Some(row.id.as_str()) == self.selected);
        let searching = !self.words.is_empty();
        let needs_me = needs_me(item, self.sessions);
        Some(Kept {
            in_the_inbox: holds_the_selection || needs_me,
            needs_me,
            in_time: searching || self.is_in_time(item) || holds_the_selection,
        })
    }

    /// Whether `item` is listed only because a search looks past the time filter.
    pub(crate) fn found_outside(&self, item: &Row) -> bool {
        !self.words.is_empty() && !self.is_in_time(item)
    }

    fn is_in_time(&self, item: &Row) -> bool {
        self.changed_in.keeps(item.changed_at, self.now) || signs::waits_for_me(item, self.sessions)
    }
}

/// A group with its items that are listed.
pub(crate) type ListedGroup<'a> = (&'a Group, Vec<&'a Row>);

/// What a listing makes of the inbox.
#[derive(Debug)]
pub(crate) struct Arranged<'a> {
    /// The groups that are listed, each with the items that the filter, Display options and the words of a search
    /// keep, in the order of [`by_name`], so no heading moves by itself. In a group, what needs me comes first, then
    /// what is done, then what works. Among those of one place the item that changed last is on top. Two that changed at
    /// the same moment are listed by their title, and one with no moment comes last. Under an item nothing is ordered.
    /// A group with no item left is not listed.
    pub(crate) listed: Vec<ListedGroup<'a>>,
    /// How many items the time filter leaves out, that every other part of the listing keeps, and how many of them
    /// are unread.
    pub(crate) left_out: (usize, usize),
    /// How many of the items that `All` lists need me, whichever filter is in effect.
    pub(crate) need_me: usize,
    /// How many items `All` lists, whichever filter is in effect.
    pub(crate) all: usize,
}

/// Goes through the inbox once, and says what `listing` makes of it.
pub(crate) fn arranged<'a>(inbox: &'a Inbox, listing: Listing<'_>) -> Arranged<'a> {
    let mut arranged = Arranged {
        listed: Vec::new(),
        left_out: (0, 0),
        need_me: 0,
        all: 0,
    };
    for group in inbox
        .groups
        .iter()
        .filter(|it| is_within(it, listing.within))
    {
        let mut items: Vec<&Row> = Vec::new();
        for item in &group.rows {
            let Some(kept) = listing.keeps(group, item) else {
                continue;
            };
            let filtered = listing.filter == Filter::All || kept.in_the_inbox;
            if kept.in_time {
                arranged.all += 1;
                arranged.need_me += usize::from(kept.needs_me);
                if filtered {
                    items.push(item);
                }
            } else if filtered {
                arranged.left_out.0 += 1;
                let is_unread = with_rows_under(item).iter().any(|row| is_unread(row));
                arranged.left_out.1 += usize::from(is_unread);
            }
        }
        items.sort_by(|one, other| {
            let place = |item| listing.roll_ups.of(item);
            place(one)
                .cmp(&place(other))
                .then_with(|| newest_first(one.changed_at, other.changed_at))
                .then_with(|| one.title.cmp(&other.title))
        });
        if !items.is_empty() {
            arranged.listed.push((group, items));
        }
    }
    arranged
        .listed
        .sort_by(|(one, _), (other, _)| by_name(one, other));
    arranged
}

/// How many items need me, whatever the list is about: what `Inbox` says without a search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Waiting {
    /// All of them, also those in no project.
    pub everywhere: usize,
    /// Those of each project that has one.
    pub in_projects: BTreeMap<ProjectName, usize>,
}

/// Counts what needs me in every project, with Display options as `listing` has them.
pub(crate) fn waiting(inbox: &Inbox, listing: Listing<'_>) -> Waiting {
    let listing = Listing {
        words: &[],
        ..listing
    };
    let mut waiting = Waiting::default();
    for group in &inbox.groups {
        let kept = group
            .rows
            .iter()
            .filter_map(|item| listing.keeps(group, item));
        let need_me = kept.filter(|it| it.in_time && it.needs_me).count();
        waiting.everywhere += need_me;
        if need_me > 0
            && let Some(project) = project_of(&group.id)
        {
            waiting.in_projects.insert(project, need_me);
        }
    }
    waiting
}

/// The order of two groups: the projects first, then the configured projects, then those of what is in neither, and
/// each by its name, in which a number counts as one.
pub(crate) fn by_name(one: &Group, other: &Group) -> Ordering {
    let kind = |group: &Group| match group.id.split_once(':') {
        Some(("project", _)) => 0,
        Some(("configured-project", _)) => 1,
        _ => 2,
    };
    let name = |group: &Group| group.title.clone().unwrap_or_default();
    kind(one)
        .cmp(&kind(other))
        .then_with(|| by_number(&name(one), &name(other)))
        .then_with(|| one.id.cmp(&other.id))
}

/// What names a heading of the list: a group, and the folders below it as one path. The one of the group itself has no
/// folder.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct HeadingId {
    pub group: String,
    pub path: Vec<String>,
}

/// The project that the group `id` is of, when it is one's. The daemon names the group of a project after it.
pub(crate) fn project_of(id: &str) -> Option<ProjectName> {
    ProjectName::new(id.strip_prefix("project:")?).ok()
}

/// The project that `heading` is of, and the folders of it that lead there, or none when it is of a configured project
/// or of a repository.
pub(crate) fn place_of(heading: &HeadingId) -> Option<(ProjectName, Vec<FolderName>)> {
    let folders = heading.path.iter().map(|name| FolderName::new(name));
    Some((
        project_of(&heading.group)?,
        folders.collect::<Result<_, _>>().ok()?,
    ))
}

/// Whether the items under a heading are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folding {
    Expanded,
    Collapsed,
}

impl Folding {
    pub(crate) fn is_collapsed(self) -> bool {
        match self {
            Self::Expanded => false,
            Self::Collapsed => true,
        }
    }
}

/// A heading with the listed items that are directly in its folder. The ones in a folder below that have a heading of
/// their own.
#[derive(Debug, Clone)]
pub(crate) struct Section<'a> {
    pub(crate) heading: HeadingId,
    pub(crate) folding: Folding,
    pub(crate) items: Vec<&'a Row>,
}

/// The listed `items` of `group` under their headings: the items in no folder first, and then each folder by its path,
/// in which a number counts as one. A folder with no item directly in it has no heading.
pub(crate) fn sections<'a>(
    group: &Group,
    items: &[&'a Row],
    listing: Listing<'_>,
) -> Vec<Section<'a>> {
    let mut sections: Vec<Section<'a>> = Vec::new();
    for item in items {
        if let Some(section) = sections
            .iter_mut()
            .find(|section| section.heading.path == item.folders)
        {
            section.items.push(item);
            continue;
        }
        let heading = heading_of(group, item);
        let is_collapsed = listing.words.is_empty() && listing.collapsed.contains(&heading);
        sections.push(Section {
            folding: match is_collapsed {
                true => Folding::Collapsed,
                false => Folding::Expanded,
            },
            heading,
            items: vec![item],
        });
    }
    sections.sort_by(|one, other| {
        by_path(
            one.heading.path.iter().map(String::as_str),
            other.heading.path.iter().map(String::as_str),
        )
    });
    sections
}

/// The heading that `item` of `group` is under.
pub(crate) fn heading_of(group: &Group, item: &Row) -> HeadingId {
    HeadingId {
        group: group.id.clone(),
        path: item.folders.clone(),
    }
}

/// The newest moment first, and no moment last.
fn newest_first(one: Option<Timestamp>, other: Option<Timestamp>) -> Ordering {
    other.cmp(&one)
}

/// The heading over the row `row`: the one of the item that it is, or is under.
pub(crate) fn heading_over(inbox: &Inbox, row: &str) -> Option<HeadingId> {
    inbox.groups.iter().find_map(|group| {
        let mut items = group.rows.iter();
        let item = items.find(|item| with_rows_under(item).iter().any(|it| it.id == row))?;
        Some(heading_of(group, item))
    })
}

/// Every row of the inbox, listed or not.
pub(crate) fn every_row(inbox: &Inbox) -> impl Iterator<Item = &Row> {
    inbox
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .flat_map(with_rows_under)
}
