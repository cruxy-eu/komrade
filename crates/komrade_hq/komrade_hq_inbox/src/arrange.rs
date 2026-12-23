//! How the inbox is listed: which rows a filter and a search keep, and in which order they come.
//!
//! An item is a row of a group, with everything under it: a worktree with its stack.
//! A filter and a search keep an item whole or leave it out whole, so a stack is never torn.

use std::collections::BTreeSet;

use komrade_hq_shell::{ChangeRef, Timestamp, UnreadCounts};
use komrade_kernel::SessionId;
use komrade_review_api::{Attachment, Group, Inbox, PullRequest, ReadState, Row};

/// Which items of the inbox are listed: `Unread` and `All`, two views of the same list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    /// The items that are unread, or have a row under them that is.
    #[default]
    Unread,
    /// Every item.
    All,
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
    #[default]
    LastWeek,
    /// The last 30 days.
    LastMonth,
    /// Any time: nothing is left out.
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
    /// The session it names, with the name of its tmux session when its source said one.
    fn session(&self) -> Option<(&SessionId, Option<&str>)>;
    /// How many sessions it names.
    fn sessions(&self) -> usize;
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

    fn session(&self) -> Option<(&SessionId, Option<&str>)> {
        self.attachments
            .iter()
            .find_map(|attachment| match attachment {
                Attachment::Session { id, name } => Some((id, name.as_deref())),
                _ => None,
            })
    }

    fn sessions(&self) -> usize {
        let is_session = |it: &&Attachment| matches!(it, Attachment::Session { .. });
        self.attachments.iter().filter(is_session).count()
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

/// Whether one row has every word, in any order, in what a search reads of it:
/// its title, also as it is called alone, the number, the title and the author of its pull request, its branch, and
/// the title of its group and the folders that its `item` is in.
pub(crate) fn has_words(group: &Group, item: &Row, row: &Row, words: &[String]) -> bool {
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
    words
        .iter()
        .all(|word| read.iter().any(|text| text.contains(word.as_str())))
}

/// What decides which items are listed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Listing<'a> {
    pub(crate) filter: Filter,
    pub(crate) show: Show,
    pub(crate) changed_in: ChangedIn,
    pub(crate) words: &'a [String],
    /// The selected row: `Unread` and the time filter keep the item it is in, so the item I am on does not leave
    /// under me.
    pub(crate) selected: Option<&'a str>,
    /// The folders whose items are not drawn. A search draws them all the same.
    pub(crate) collapsed: &'a BTreeSet<FolderId>,
    /// The moment the app was handed with its last input, which the age of an item is judged at.
    pub(crate) now: Timestamp,
}

/// An item that Display options and the words of a search keep.
#[derive(Debug, Clone, Copy)]
struct Kept {
    /// Whether `Unread` keeps it too.
    under_unread: bool,
    /// Whether the time filter keeps it too.
    in_time: bool,
}

impl Listing<'_> {
    /// What `Unread` and the time filter do to `item` of `group`, or none when anything else leaves it out. A search
    /// looks past the time filter.
    fn keeps(&self, group: &Group, item: &Row) -> Option<Kept> {
        let rows = with_rows_under(item);
        let shown = match self.show {
            Show::Everything => true,
            Show::WithPullRequest => rows.iter().any(|row| row.pull_request().is_some()),
        };
        let found = rows
            .iter()
            .any(|row| has_words(group, item, row, self.words));
        if !(shown && found) {
            return None;
        }
        let holds_the_selection = rows
            .iter()
            .any(|row| Some(row.id.as_str()) == self.selected);
        let searching = !self.words.is_empty();
        let recent = self.changed_in.keeps(item.changed_at, self.now);
        Some(Kept {
            under_unread: holds_the_selection || rows.iter().any(|row| is_unread(row)),
            in_time: searching || recent || holds_the_selection,
        })
    }

    /// Whether `item` is listed only because a search looks past the time filter.
    pub(crate) fn found_outside(&self, item: &Row) -> bool {
        !self.words.is_empty() && !self.changed_in.keeps(item.changed_at, self.now)
    }
}

/// A group with its items that are listed.
pub(crate) type ListedGroup<'a> = (&'a Group, Vec<&'a Row>);

/// What a listing makes of the inbox.
#[derive(Debug)]
pub(crate) struct Arranged<'a> {
    /// The groups that are listed, each with the items that the filter, Display options and the words of a search
    /// keep, the newest first: in a group, the item that changed last is on top, and the group with the newest item
    /// comes first. Two items or groups that changed at the same moment are listed by their title, and one with no
    /// moment comes last. Under an item nothing is ordered by time. A group with no item left is not listed.
    pub(crate) listed: Vec<ListedGroup<'a>>,
    /// How many items the time filter leaves out, that every other part of the listing keeps, and how many of them
    /// are unread.
    pub(crate) left_out: (usize, usize),
    /// How many items `Unread` lists, and how many `All` does, whichever is in effect.
    pub(crate) unread: usize,
    pub(crate) all: usize,
}

/// Goes through the inbox once, and says what `listing` makes of it.
pub(crate) fn arranged<'a>(inbox: &'a Inbox, listing: Listing<'_>) -> Arranged<'a> {
    let mut arranged = Arranged {
        listed: Vec::new(),
        left_out: (0, 0),
        unread: 0,
        all: 0,
    };
    for group in &inbox.groups {
        let mut items: Vec<&Row> = Vec::new();
        for item in &group.rows {
            let Some(kept) = listing.keeps(group, item) else {
                continue;
            };
            let filtered = listing.filter == Filter::All || kept.under_unread;
            let unread = usize::from(kept.under_unread);
            if kept.in_time {
                arranged.all += 1;
                arranged.unread += unread;
                if filtered {
                    items.push(item);
                }
            } else if filtered {
                arranged.left_out.0 += 1;
                arranged.left_out.1 += unread;
            }
        }
        items.sort_by(|one, other| {
            newest_first(one.changed_at, other.changed_at).then_with(|| one.title.cmp(&other.title))
        });
        if !items.is_empty() {
            arranged.listed.push((group, items));
        }
    }
    let newest = |items: &[&Row]| items.iter().filter_map(|item| item.changed_at).max();
    arranged.listed.sort_by(|(one, its), (other, theirs)| {
        newest_first(newest(its), newest(theirs)).then_with(|| one.title.cmp(&other.title))
    });
    arranged
}

/// What names a folder of the list: the group it is in, and its path in that group, the outermost folder first.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FolderId {
    pub group: String,
    pub path: Vec<String>,
}

/// Whether the items in a folder are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folding {
    Expanded,
    Collapsed,
}

/// A line that stands directly in a group: a folder, or an item. Each is in `depth` folders.
#[derive(Debug)]
pub(crate) enum Line<'a> {
    Folder {
        id: FolderId,
        depth: usize,
        folding: Folding,
        /// The listed items that are in it, at any depth.
        items: Vec<&'a Row>,
    },
    Item {
        item: &'a Row,
        depth: usize,
    },
}

/// The listed `items` of `group` in their folders, each folder once, where the first of its items is: so a folder
/// stands where its newest item does. A folder with no listed item has no line.
pub(crate) fn lines<'a>(group: &Group, items: &[&'a Row], listing: Listing<'_>) -> Vec<Line<'a>> {
    let mut lines = Vec::new();
    add_lines(group, items, &[], listing, &mut lines);
    lines
}

/// Adds the lines of `items`, which are in the folder `path` of `group`, at any depth.
fn add_lines<'a>(
    group: &Group,
    items: &[&'a Row],
    path: &[String],
    listing: Listing<'_>,
    lines: &mut Vec<Line<'a>>,
) {
    let depth = path.len();
    let mut drawn: BTreeSet<&str> = BTreeSet::new();
    for item in items {
        let Some(folder) = item.folders.get(depth) else {
            lines.push(Line::Item { item, depth });
            continue;
        };
        if !drawn.insert(folder) {
            continue;
        }
        let in_it: Vec<&Row> = items
            .iter()
            .filter(|item| item.folders.get(depth) == Some(folder))
            .copied()
            .collect();
        let id = FolderId {
            group: group.id.clone(),
            path: [path, std::slice::from_ref(folder)].concat(),
        };
        let folding = if listing.words.is_empty() && listing.collapsed.contains(&id) {
            Folding::Collapsed
        } else {
            Folding::Expanded
        };
        let path = id.path.clone();
        lines.push(Line::Folder {
            id,
            depth,
            folding,
            items: in_it.clone(),
        });
        if folding == Folding::Expanded {
            add_lines(group, &in_it, &path, listing, lines);
        }
    }
}

/// The newest moment first, and no moment last.
fn newest_first(one: Option<Timestamp>, other: Option<Timestamp>) -> std::cmp::Ordering {
    other.cmp(&one)
}

/// The folders around the row `row`, the outermost first: the ones of the item it is, or is under.
pub(crate) fn folders_around(inbox: &Inbox, row: &str) -> Vec<FolderId> {
    let items = inbox
        .groups
        .iter()
        .flat_map(|group| group.rows.iter().map(move |item| (group, item)));
    items
        .into_iter()
        .find(|(_, item)| with_rows_under(item).iter().any(|it| it.id == row))
        .map(|(group, item)| {
            let paths = (1..=item.folders.len()).map(|depth| item.folders[..depth].to_vec());
            paths
                .map(|path| FolderId {
                    group: group.id.clone(),
                    path,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every row of the inbox, listed or not.
pub(crate) fn every_row(inbox: &Inbox) -> impl Iterator<Item = &Row> {
    inbox
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .flat_map(with_rows_under)
}
