//! What the place lists while I am there. No row moves then: what is over stays where it is, and what comes joins at the
//! end.

use komrade_walkie_talkie_api::Kind;

use crate::item::{Item, ItemId};
use crate::order::{self, Group};
use crate::state::{Left, RowView, Version};

/// The rows of the place, and the one that I am at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Place {
    rows: Vec<RowView>,
    selected: Option<ItemId>,
    chosen: Chosen,
    /// The escalations and the questions that I opened from their rows since I came in.
    opened: Vec<ItemId>,
    silence: Silence,
}

/// Who chose the row that I am at. One that nobody chose gives way to the first one while the rows are made anew: my mailbox
/// and the sessions arrive one after the other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Chosen {
    #[default]
    ByItself,
    ByMe,
}

/// Whether everything on the list is over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Silence {
    #[default]
    None,
    /// So many came since, and wait until I ask for them: the key that I press may be meant to go back.
    Since { came: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Toward {
    Next,
    Previous,
}

impl Place {
    /// The rows in their order, with everything that came and went before. That is as I come in, and while nobody says
    /// what waits.
    pub(crate) fn anew(&mut self, mut rows: Vec<RowView>, waits: Waits) {
        rows.sort_by(order::compare);
        self.rows = rows;
        if self.chosen == Chosen::ByItself {
            self.selected = None;
        }
        self.opened.clear();
        self.silence = match (self.rows.is_empty(), waits) {
            (true, Waits::Known) => Silence::Since { came: 0 },
            (true, Waits::NotKnown) | (false, _) => Silence::None,
        };
        self.stay_at_something();
    }

    /// I went away: the next time I begin at the first row.
    pub(crate) fn leaves(&mut self) {
        self.chosen = Chosen::ByItself;
    }

    /// Takes in what waits `now`, and leaves every row where it is.
    pub(crate) fn go_on(&mut self, now: Vec<RowView>, permissions: Waits) {
        let mut now: Vec<_> = now.into_iter().map(Some).collect();
        for row in &mut self.rows {
            let id = row.item.id();
            let another = take(&mut now, |it| stands_for(&it.item, &id));
            if let Some(another) = another {
                if self.selected.as_ref() == Some(&id) {
                    self.selected = Some(another.item.id());
                }
                *row = RowView {
                    group: row.group,
                    version: Version::InPlaceOfAnother,
                    ..another
                };
                continue;
            }
            match take(&mut now, |it| it.item.id() == id) {
                Some(same) => {
                    *row = RowView {
                        group: row.group,
                        version: row.version,
                        ..same
                    };
                }
                None => {
                    let is_read = self.opened.contains(&id) && is_over_once_read(&row.item);
                    let left = match (&row.item, permissions) {
                        (Item::Permission(_), Waits::NotKnown) => Left::NotKnown,
                        _ if is_read => Left::Read,
                        _ => Left::WaitsNoMore,
                    };
                    row.left.get_or_insert(left);
                }
            }
        }
        let came: Vec<_> = now.into_iter().flatten().collect();
        // One that was over may wait again, as after an older archive.
        if self.rows.iter().any(|it| it.left.is_none()) {
            self.silence = Silence::None;
        }
        // A session may wait for a permission, and nobody says so.
        if self.silence == (Silence::Since { came: 0 }) && permissions == Waits::NotKnown {
            self.silence = Silence::None;
        }
        match &mut self.silence {
            Silence::Since { came: so_many } => *so_many = came.len(),
            Silence::None => self.joins(came),
        }
        if self.silence == Silence::None
            && permissions == Waits::Known
            && self.rows.iter().all(|it| it.left.is_some())
        {
            self.silence = Silence::Since { came: 0 };
        }
        self.stay_at_something();
    }

    fn joins(&mut self, mut came: Vec<RowView>) {
        came.sort_by(order::compare);
        self.rows.extend(came.into_iter().map(|row| RowView {
            group: Group::JustCame,
            ..row
        }));
    }

    /// Lists what came since everything was over, out of all that waits `now`.
    pub(crate) fn show_what_came(&mut self, now: Vec<RowView>, permissions: Waits) {
        self.silence = Silence::None;
        self.selected = None;
        self.go_on(now, permissions);
    }

    fn stay_at_something(&mut self) {
        let is_there = self.at().is_some();
        if !is_there {
            let open = self.rows.iter().find(|it| it.left.is_none());
            self.selected = open.map(|it| it.item.id());
        }
    }

    fn at(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.rows.iter().position(|it| it.item.id() == *selected)
    }

    /// The row that I am at, unless it is over.
    pub(crate) fn selected(&self) -> Option<&RowView> {
        self.at()
            .map(|at| &self.rows[at])
            .filter(|it| it.left.is_none())
    }

    pub(crate) fn go(&mut self, toward: Toward) {
        let is_open = |row: &&RowView| row.left.is_none();
        let at = self.at();
        let to = match toward {
            Toward::Next => {
                let from = at.map_or(0, |at| at + 1);
                self.rows.iter().skip(from).find(is_open)
            }
            Toward::Previous => {
                let before = at.unwrap_or(0);
                self.rows.iter().take(before).rev().find(is_open)
            }
        };
        if let Some(to) = to {
            self.selected = Some(to.item.id());
            self.chosen = Chosen::ByMe;
        }
    }

    pub(crate) fn select(&mut self, id: &ItemId) {
        let mut open = self.rows.iter().filter(|it| it.left.is_none());
        if open.any(|it| it.item.id() == *id) {
            self.selected = Some(id.clone());
            self.chosen = Chosen::ByMe;
        }
    }

    /// Whether a row waits still.
    pub(crate) fn has_an_open_row(&self) -> bool {
        self.rows.iter().any(|it| it.left.is_none())
    }

    pub(crate) fn opens(&mut self, id: ItemId) {
        if !self.opened.contains(&id) {
            self.opened.push(id);
        }
    }

    pub(crate) fn rows(&self) -> &[RowView] {
        &self.rows
    }

    pub(crate) fn selected_id(&self) -> Option<&ItemId> {
        self.selected.as_ref()
    }

    /// How many came since everything was over, or none while something is not.
    pub(crate) fn came_since_the_silence(&self) -> Option<usize> {
        match self.silence {
            Silence::None => None,
            Silence::Since { came } => Some(came),
        }
    }
}

/// Whether the daemon said what waits for me, or for a permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Waits {
    Known,
    NotKnown,
}

/// Takes the first row out of `rows` that `is_it`.
fn take(rows: &mut [Option<RowView>], is_it: impl Fn(&RowView) -> bool) -> Option<RowView> {
    let mut rows = rows.iter_mut();
    rows.find(|it| it.as_ref().is_some_and(&is_it))?.take()
}

/// Whether `item` was asked in the place of the question `id`.
fn stands_for(item: &Item, id: &ItemId) -> bool {
    match (item, id) {
        (Item::Message(waiting), ItemId::Message(id)) => waiting.instead_of.as_ref() == Some(id),
        (Item::Message(_) | Item::WentOn(_) | Item::Permission(_), _) => false,
    }
}

/// Whether reading it ends it, where a question waits on.
fn is_over_once_read(item: &Item) -> bool {
    match item {
        Item::Message(waiting) => waiting.kind == Kind::Escalation,
        Item::WentOn(_) => true,
        Item::Permission(_) => false,
    }
}
