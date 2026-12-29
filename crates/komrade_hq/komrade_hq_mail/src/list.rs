//! One list of safehouses: which of them it has, in which order, and which one is selected.

use std::cmp::Reverse;

use komrade_hq_shell::{Timestamp, Within};
use komrade_kernel::SafehouseId;
use komrade_walkie_talkie_api::{LastMessage, ListedSafehouse, MyMail};

use crate::view::{AsksView, Empty, FilterView, ListView, Older, RowView, Shown};

/// What has to be left for me in a safehouse for it to be listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// What is unread, and what waits for me though I read it.
    Unread,
    WaitsForMe,
    All,
}

impl Filter {
    pub const ALL: [Self; 3] = [Self::Unread, Self::WaitsForMe, Self::All];
}

/// What is left for me in a safehouse.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Left {
    unread: usize,
    waits: bool,
}

impl Left {
    fn is_something(self) -> bool {
        self.unread > 0 || self.waits
    }

    /// As my mailbox has it, which has every safehouse with something left in it. The list of a workspace is as of its last
    /// message, and I may have read some since.
    fn in_mine(mine: &MyMail, id: &SafehouseId) -> Self {
        let listed = mine.safehouses.iter().find(|it| it.id == *id);
        Self {
            unread: listed.map_or(0, |it| it.unread),
            waits: mine.waits.iter().any(|it| it.safehouse == *id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    safehouse: ListedSafehouse,
    left: Left,
    asks: Option<AsksView>,
}

impl Row {
    fn new(safehouse: &ListedSafehouse, mine: Option<&MyMail>) -> Self {
        let left = mine.map_or_else(
            || Left {
                unread: safehouse.unread,
                waits: safehouse.open_question.is_some(),
            },
            |mine| Left::in_mine(mine, &safehouse.id),
        );
        let waits = mine.into_iter().flat_map(|it| &it.waits);
        let waits = waits.filter(|it| it.safehouse == safehouse.id);
        let asks = waits.min_by_key(|it| it.sent_at).map(|it| AsksView {
            kind: it.kind,
            subject: it.subject.as_ref().unwrap_or(&it.body).clone(),
        });
        Self {
            safehouse: safehouse.clone(),
            left,
            asks,
        }
    }

    /// Whether somebody of what the list is about is in it. What waits for me is, wherever it is from.
    fn is_within(&self, within: &Within) -> bool {
        let mut with = self.safehouse.with.iter();
        *within == Within::Everything || self.left.waits || with.any(|it| within.has(it.project()))
    }

    fn passes(&self, filter: Filter) -> bool {
        match filter {
            Filter::Unread => self.left.is_something(),
            Filter::WaitsForMe => self.left.waits,
            Filter::All => true,
        }
    }

    /// Whether each of `words` is in its subject, in an address or in what is shown of its last message.
    fn has(&self, words: &[String]) -> bool {
        let last = match &self.safehouse.last {
            Some(LastMessage::Read { text, .. }) => text.as_str(),
            Some(LastMessage::Unreadable | LastMessage::Unknown) | None => "",
        };
        let mut texts = vec![self.safehouse.subject.as_str().to_lowercase()];
        texts.push(last.to_lowercase());
        texts.extend(self.safehouse.with.iter().map(ToString::to_string));
        words
            .iter()
            .all(|word| texts.iter().any(|it| it.contains(word)))
    }
}

/// How a safehouse came to be the selected one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chosen {
    ByMe,
    /// A key brought me there, and I chose it when I am still there at `rests_at`.
    Passing {
        rests_at: Timestamp,
    },
    /// It is the first of the list, and I chose nothing yet.
    ByItself,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Selected {
    /// As it was last listed. It stays in the list though nothing is left in it any more, until I select another one.
    row: Row,
    /// Whether something was left in it since I selected it, by which it keeps its place.
    had_something_left: bool,
    chosen: Chosen,
}

impl Selected {
    fn new(row: Row, chosen: Chosen) -> Self {
        Self {
            had_something_left: row.left.is_something(),
            row,
            chosen,
        }
    }

    pub(crate) fn id(&self) -> &SafehouseId {
        &self.row.safehouse.id
    }

    pub(crate) fn safehouse(&self) -> &ListedSafehouse {
        &self.row.safehouse
    }

    pub(crate) fn unread(&self) -> usize {
        self.row.left.unread
    }

    /// How many messages in it I read by looking at them: none before I chose it.
    pub(crate) fn unread_that_i_look_at(&self) -> usize {
        match self.chosen {
            Chosen::ByMe => self.row.left.unread,
            Chosen::Passing { .. } | Chosen::ByItself => 0,
        }
    }
}

/// What a list is made of.
pub(crate) struct Listed<'a> {
    /// Missing while the daemon said nothing.
    pub(crate) safehouses: Option<&'a [ListedSafehouse]>,
    pub(crate) unreadable: &'a [SafehouseId],
    pub(crate) older: Older,
    pub(crate) mine: Option<&'a MyMail>,
    pub(crate) within: &'a Within,
}

/// The safehouse after the selected one, or before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Toward {
    Next,
    Previous,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct List {
    filter: Filter,
    search: Option<String>,
    /// Everything there is to list, in its order, before the filter and the search.
    rows: Vec<Row>,
    selected: Option<Selected>,
}

impl List {
    pub(crate) fn new(shown: &Shown) -> Self {
        Self {
            filter: match shown {
                Shown::Place => Filter::Unread,
                // Its sessions mail each other, which is never unread for me.
                Shown::Workspace(_) => Filter::All,
            },
            search: None,
            rows: Vec::new(),
            selected: None,
        }
    }

    /// Takes in what there is to list now. The selected one stays, wherever it went.
    pub(crate) fn take(&mut self, listed: &Listed<'_>) {
        let rows = listed.safehouses.unwrap_or_default().iter();
        let rows = rows.map(|it| Row::new(it, listed.mine));
        self.rows = rows.filter(|it| it.is_within(listed.within)).collect();
        if let Some(selected) = &mut self.selected {
            let id = selected.id().clone();
            match self.rows.iter().find(|it| it.safehouse.id == id) {
                Some(row) => selected.row = row.clone(),
                None => {
                    selected.row = Row::new(&selected.row.safehouse, listed.mine);
                    self.rows.push(selected.row.clone());
                }
            }
            selected.had_something_left |= selected.row.left.is_something();
        }
        let keeps_its_place = self.selected.as_ref().filter(|it| it.had_something_left);
        let keeps_its_place = keeps_its_place.map(|it| it.id().clone());
        self.rows.sort_by_cached_key(|row| {
            let id = &row.safehouse.id;
            let is_first = row.left.is_something() || keeps_its_place.as_ref() == Some(id);
            Reverse((is_first, row.safehouse.last_at, id.clone()))
        });
        self.select_something();
    }

    /// The safehouses in the list as it is drawn.
    fn drawn(&self) -> impl Iterator<Item = &Row> {
        let words = self.words();
        let selected = self.selected.as_ref().map(Selected::id);
        self.rows.iter().filter(move |row| {
            Some(&row.safehouse.id) == selected || (row.passes(self.filter) && row.has(&words))
        })
    }

    fn words(&self) -> Vec<String> {
        let search = self.search.as_deref().unwrap_or_default().to_lowercase();
        search.split_whitespace().map(str::to_owned).collect()
    }

    fn select_something(&mut self) {
        if self.selected.is_none() {
            let first = self.drawn().next().cloned();
            self.selected = first.map(|row| Selected::new(row, Chosen::ByItself));
        }
    }

    /// Keeps the selected one when it is among what I asked for just now, and goes to the first one otherwise.
    fn keep_the_selected_if(&mut self, is_asked_for: impl Fn(&Row) -> bool) {
        self.selected.take_if(|it| !is_asked_for(&it.row));
        self.select_something();
    }

    pub(crate) fn show(&mut self, filter: Filter) {
        // The one that I am at may have nothing left in it since I went there, and stays all the same.
        if filter != self.filter {
            self.filter = filter;
            self.keep_the_selected_if(|row| row.passes(filter));
        }
    }

    /// Has the search be `query`, or ends it with none.
    pub(crate) fn search(&mut self, query: Option<String>) {
        self.search = query;
        let words = self.words();
        self.keep_the_selected_if(|row| row.has(&words));
    }

    /// What the search lists stays, and a search without a word ends.
    pub(crate) fn keep_search(&mut self) {
        if self.words().is_empty() {
            self.search = None;
        }
    }

    /// The list is about these alone now, and so is the selection.
    pub(crate) fn lists_within(&mut self, within: &Within) {
        self.rows.retain(|it| it.is_within(within));
        if self
            .selected
            .as_ref()
            .is_some_and(|it| !it.row.is_within(within))
        {
            self.selected = None;
        }
    }

    pub(crate) fn is_searching(&self) -> bool {
        self.search.is_some()
    }

    pub(crate) fn go(&mut self, toward: Toward, rests_at: Timestamp) {
        let selected = self.selected.as_ref().map(Selected::id);
        let rows: Vec<_> = self.drawn().collect();
        let at = rows
            .iter()
            .position(|row| Some(&row.safehouse.id) == selected);
        let to = match (at, toward) {
            (Some(at), Toward::Next) => at + 1,
            (Some(at), Toward::Previous) => match at.checked_sub(1) {
                Some(to) => to,
                None => return,
            },
            (None, _) => 0,
        };
        if let Some(row) = rows.get(to) {
            self.selected = Some(Selected::new((*row).clone(), Chosen::Passing { rests_at }));
        }
    }

    /// Selects `id` as I do. What keeps it out of the list gives way.
    pub(crate) fn choose(&mut self, id: &SafehouseId) {
        let Some(row) = self.rows.iter().find(|it| it.safehouse.id == *id) else {
            return;
        };
        let row = row.clone();
        if !self.drawn().any(|it| it.safehouse.id == *id) {
            self.filter = Filter::All;
            self.search = None;
        }
        match &mut self.selected {
            Some(selected) if selected.id() == id => selected.chosen = Chosen::ByMe,
            _ => self.selected = Some(Selected::new(row, Chosen::ByMe)),
        }
    }

    pub(crate) fn choose_selected(&mut self) {
        if let Some(selected) = &mut self.selected {
            selected.chosen = Chosen::ByMe;
        }
    }

    /// The selected safehouse, once I do not only pass it.
    pub(crate) fn open(&self) -> Option<&Selected> {
        self.selected.as_ref().filter(|it| match it.chosen {
            Chosen::ByMe | Chosen::ByItself => true,
            Chosen::Passing { .. } => false,
        })
    }

    pub(crate) fn selected(&self) -> Option<&Selected> {
        self.selected.as_ref()
    }

    pub(crate) fn rests_at(&self) -> Option<Timestamp> {
        match self.selected.as_ref()?.chosen {
            Chosen::Passing { rests_at } => Some(rests_at),
            Chosen::ByMe | Chosen::ByItself => None,
        }
    }

    pub(crate) fn time_passed(&mut self, now: Timestamp) {
        if self.rests_at().is_some_and(|it| it <= now) {
            self.choose_selected();
        }
    }

    pub(crate) fn view(
        &self,
        shown: Shown,
        listed: &Listed<'_>,
        trouble: Option<String>,
    ) -> ListView {
        let selected = self.selected.as_ref().map(Selected::id);
        let rows: Vec<_> = self
            .drawn()
            .map(
                |Row {
                     safehouse,
                     left,
                     asks,
                 }| RowView {
                    id: safehouse.id.clone(),
                    subject: safehouse.subject.clone(),
                    opened_by: safehouse.opened_by.clone(),
                    with: safehouse.with.clone(),
                    unread: left.unread,
                    waits: left.waits,
                    last_at: safehouse.last_at,
                    last: safehouse.last.clone(),
                    asks: match self.filter {
                        Filter::WaitsForMe => asks.clone(),
                        Filter::Unread | Filter::All => None,
                    },
                    is_selected: Some(&safehouse.id) == selected,
                },
            )
            .collect();
        ListView {
            shown,
            filters: Filter::ALL.map(|filter| FilterView {
                filter,
                count: self.rows.iter().filter(|it| it.passes(filter)).count(),
                is_on: filter == self.filter,
            }),
            search: self.search.clone(),
            empty: rows.is_empty().then(|| self.empty(listed)),
            rows,
            unreadable: listed.unreadable.to_vec(),
            older: match self.filter {
                Filter::All if self.drawn().next().is_some() => listed.older,
                Filter::All | Filter::Unread | Filter::WaitsForMe => Older::None,
            },
            trouble,
        }
    }

    fn empty(&self, listed: &Listed<'_>) -> Empty {
        if listed.safehouses.is_none() {
            return Empty::NotRead;
        }
        if !self.words().is_empty() {
            return Empty::NotFound;
        }
        match self.filter {
            Filter::Unread => Empty::NothingUnread,
            Filter::WaitsForMe => Empty::NothingWaits,
            Filter::All => Empty::NoMail,
        }
    }
}
