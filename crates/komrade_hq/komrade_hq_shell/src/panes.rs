//! The panes of the main area: a tree for each workspace, in which each pane has tabs of its own and shows one of them.
//!
//! A pane stands where the tree says, in the room that the main area has. When that is too little for all of them they
//! are folded: one pane with all the tabs is shown, and the tree waits for more room.

use std::collections::BTreeSet;

use komrade_kernel::SessionId;

use crate::tabs::Tab;

/// How narrow and how low a pane gets, and no smaller, in points.
const NARROWEST: u32 = 320;
const LOWEST: u32 = 170;

/// How wide the line between two panes is.
const LINE: u32 = 1;

/// What names a pane, for as long as the window is open. No two panes of the window have one name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PaneId(u64);

impl PaneId {
    /// The one that is made after this one.
    pub(crate) fn next(self) -> Self {
        Self(self.0 + 1)
    }

    /// Its number, to tell what is drawn of it from what is drawn of the others.
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

/// Where I go from a pane, or where a tab goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// How large the main area is, in points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    pub width: u32,
    pub height: u32,
}

impl Room {
    /// The main area of a window of the usual size, for as long as the app did not say how large it is.
    pub(crate) const UNTIL_TOLD: Self = Self {
        width: 834,
        height: 900,
    };
}

/// Where a pane or a line between two is drawn, in points from the top left of the main area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanePlace {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

impl PanePlace {
    fn right(self) -> u32 {
        self.left + self.width
    }

    fn bottom(self) -> u32 {
        self.top + self.height
    }

    /// Whether `other` is on that side of it, next to some of it.
    fn has_on_its(self, way: Way, other: Self) -> bool {
        let is_level = other.top < self.bottom() && self.top < other.bottom();
        let is_in_line = other.left < self.right() && self.left < other.right();
        match way {
            Way::Left => other.right() <= self.left && is_level,
            Way::Right => other.left >= self.right() && is_level,
            Way::Up => other.bottom() <= self.top && is_in_line,
            Way::Down => other.top >= self.bottom() && is_in_line,
        }
    }

    /// How far `other` is that way: the gap between the edges that face each other, and then how far apart the two
    /// begin along that edge.
    fn distance(self, way: Way, other: Self) -> (u32, u32) {
        let gap = match way {
            Way::Left => self.left.saturating_sub(other.right()),
            Way::Right => other.left.saturating_sub(self.right()),
            Way::Up => self.top.saturating_sub(other.bottom()),
            Way::Down => other.top.saturating_sub(self.bottom()),
        };
        let along = match way {
            Way::Left | Way::Right => self.top.abs_diff(other.top),
            Way::Up | Way::Down => self.left.abs_diff(other.left),
        };
        (gap, along)
    }
}

/// A pane of the tree: its tabs, and the one of them that it shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Pane {
    id: PaneId,
    tabs: Vec<Tab>,
    front: Option<Tab>,
}

impl Pane {
    fn place_of(&self, tab: &Tab) -> Option<usize> {
        self.tabs.iter().position(|it| it == tab)
    }

    /// Takes `tab` out. When it was in front, the one that comes to its place is, or the last one.
    fn remove(&mut self, tab: &Tab) {
        let Some(at) = self.place_of(tab) else {
            return;
        };
        self.tabs.remove(at);
        if self.front.as_ref() == Some(tab) {
            self.front = self.tabs.get(at).or(self.tabs.last()).cloned();
        }
    }

    /// Puts `tab` in front, after the others when it was not there.
    fn go_to(&mut self, tab: Tab) {
        if self.place_of(&tab).is_none() {
            self.tabs.push(tab.clone());
        }
        self.front = Some(tab);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    /// The two sides stand next to each other.
    Across,
    /// One stands over the other.
    Down,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Split {
    direction: Direction,
    /// The left side, or the upper one.
    first: Node,
    second: Node,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Pane(Pane),
    Split(Box<Split>),
}

impl Node {
    /// The panes, from the top left on.
    fn panes(&self) -> Vec<&Pane> {
        match self {
            Self::Pane(pane) => vec![pane],
            Self::Split(split) => {
                let mut panes = split.first.panes();
                panes.extend(split.second.panes());
                panes
            }
        }
    }

    fn panes_mut(&mut self) -> Vec<&mut Pane> {
        match self {
            Self::Pane(pane) => vec![pane],
            Self::Split(split) => {
                let mut panes = split.first.panes_mut();
                panes.extend(split.second.panes_mut());
                panes
            }
        }
    }

    fn has(&self, id: PaneId) -> bool {
        self.panes().iter().any(|pane| pane.id == id)
    }

    /// The room without which one of its panes would get too small.
    fn needs(&self) -> Room {
        let Self::Split(split) = self else {
            return Room {
                width: NARROWEST,
                height: LOWEST,
            };
        };
        let (first, second) = (split.first.needs(), split.second.needs());
        match split.direction {
            Direction::Across => Room {
                width: first.width + LINE + second.width,
                height: first.height.max(second.height),
            },
            Direction::Down => Room {
                width: first.width.max(second.width),
                height: first.height + LINE + second.height,
            },
        }
    }

    /// Puts it at `place`: each split makes two halves, or gives a side more when a pane of it would get too small.
    fn lay_out(&self, place: PanePlace, laid: &mut LaidOut) {
        let split = match self {
            Self::Pane(pane) => return laid.panes.push((pane.id, place)),
            Self::Split(split) => split,
        };
        let halved = |all: u32, first: u32, second: u32| {
            let all = all.saturating_sub(LINE);
            let half = (all / 2).max(first).min(all.saturating_sub(second));
            (half, all - half)
        };
        let (first, second) = (split.first.needs(), split.second.needs());
        let (first, line, second) = match split.direction {
            Direction::Across => {
                let (left, right) = halved(place.width, first.width, second.width);
                let at = |left, width| PanePlace {
                    left: place.left + left,
                    width,
                    ..place
                };
                (at(0, left), at(left, LINE), at(left + LINE, right))
            }
            Direction::Down => {
                let (upper, lower) = halved(place.height, first.height, second.height);
                let at = |top, height| PanePlace {
                    top: place.top + top,
                    height,
                    ..place
                };
                (at(0, upper), at(upper, LINE), at(upper + LINE, lower))
            }
        };
        split.first.lay_out(first, laid);
        laid.lines.push(line);
        split.second.lay_out(second, laid);
    }

    /// The pane that takes the room of `gone`, one of its own: the first one with a tab on the other side of the split
    /// that is closest to it.
    fn heir(&self, gone: PaneId) -> Option<PaneId> {
        let Self::Split(split) = self else {
            return None;
        };
        let (its_side, other) = match split.first.has(gone) {
            true => (&split.first, &split.second),
            false => (&split.second, &split.first),
        };
        its_side.heir(gone).or_else(|| {
            let panes = other.panes();
            let mut with_a_tab = panes.iter().filter(|pane| !pane.tabs.is_empty());
            with_a_tab.next().map(|pane| pane.id)
        })
    }

    /// The same without the panes that have no tab, or none when no pane has one.
    fn without_the_empty(self) -> Option<Self> {
        match self {
            Self::Pane(pane) => (!pane.tabs.is_empty()).then_some(Self::Pane(pane)),
            Self::Split(split) => {
                let Split {
                    direction,
                    first,
                    second,
                } = *split;
                match (first.without_the_empty(), second.without_the_empty()) {
                    (Some(first), Some(second)) => Some(Self::Split(Box::new(Split {
                        direction,
                        first,
                        second,
                    }))),
                    (first, second) => first.or(second),
                }
            }
        }
    }

    /// The same with `new` next to the pane `beside`, on that side of it.
    fn with_a_pane(self, new: Pane, beside: PaneId, way: Way) -> Self {
        match self {
            Self::Pane(pane) if pane.id == beside => {
                let (pane, new) = (Self::Pane(pane), Self::Pane(new));
                let (first, second) = match way {
                    Way::Left | Way::Up => (new, pane),
                    Way::Right | Way::Down => (pane, new),
                };
                let direction = match way {
                    Way::Left | Way::Right => Direction::Across,
                    Way::Up | Way::Down => Direction::Down,
                };
                Self::Split(Box::new(Split {
                    direction,
                    first,
                    second,
                }))
            }
            Self::Pane(pane) => Self::Pane(pane),
            Self::Split(split) => {
                let mut split = *split;
                if split.first.has(beside) {
                    split.first = split.first.with_a_pane(new, beside, way);
                } else {
                    split.second = split.second.with_a_pane(new, beside, way);
                }
                Self::Split(Box::new(split))
            }
        }
    }
}

/// Where each pane is drawn, and each line between two.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LaidOut {
    pub panes: Vec<(PaneId, PanePlace)>,
    pub lines: Vec<PanePlace>,
}

/// Where the tab in front goes when I move it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goes {
    To(PaneId),
    IntoANewPane,
}

/// The panes of one workspace. A pane has a tab, but for the one of a workspace with none, and a tab is in one pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Panes {
    root: Node,
    /// The pane that I am in.
    at: PaneId,
}

impl Panes {
    /// One pane with these tabs.
    pub fn of(id: PaneId, tabs: Vec<Tab>) -> Self {
        let front = tabs.first().cloned();
        Self {
            root: Node::Pane(Pane { id, tabs, front }),
            at: id,
        }
    }

    pub fn at(&self) -> PaneId {
        self.at
    }

    fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.root.panes().into_iter().find(|pane| pane.id == id)
    }

    fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        self.root.panes_mut().into_iter().find(|pane| pane.id == id)
    }

    /// The tab that the pane I am in shows.
    pub fn front(&self) -> Option<&Tab> {
        self.front_of(self.at)
    }

    /// The tab that this pane shows.
    pub fn front_of(&self, id: PaneId) -> Option<&Tab> {
        self.pane(id)?.front.as_ref()
    }

    /// The pane that has `tab`.
    pub fn holder_of(&self, tab: &Tab) -> Option<PaneId> {
        let panes = self.root.panes();
        let mut with_it = panes.iter().filter(|pane| pane.place_of(tab).is_some());
        with_it.next().map(|pane| pane.id)
    }

    /// Whether `room` is too little for the panes, so that one is shown with all the tabs.
    fn is_folded(&self, room: Room) -> bool {
        let needs = self.root.needs();
        let is_split = matches!(self.root, Node::Split(_));
        is_split && (needs.width > room.width || needs.height > room.height)
    }

    /// Where everything is drawn. Folded panes are drawn as the one I am in.
    pub fn laid_out(&self, room: Room) -> LaidOut {
        let all = PanePlace {
            left: 0,
            top: 0,
            width: room.width,
            height: room.height,
        };
        if self.is_folded(room) {
            return LaidOut {
                panes: vec![(self.at, all)],
                lines: Vec::new(),
            };
        }
        let mut laid = LaidOut::default();
        self.root.lay_out(all, &mut laid);
        laid
    }

    /// The tabs in the row of this pane: those of all of them while they are folded.
    pub fn row_of(&self, id: PaneId, room: Room) -> Vec<&Tab> {
        match self.is_folded(room) {
            true => {
                let panes = self.root.panes().into_iter();
                panes.flat_map(|pane| &pane.tabs).collect()
            }
            false => {
                let pane = self.pane(id).into_iter();
                pane.flat_map(|pane| &pane.tabs).collect()
            }
        }
    }

    /// The tabs that I can see: the one that each pane shows.
    pub fn in_sight(&self, room: Room) -> Vec<Tab> {
        let panes = self.laid_out(room).panes.into_iter();
        panes
            .filter_map(|(id, _)| self.front_of(id).cloned())
            .collect()
    }

    /// Goes to the pane `id`.
    pub fn enter(&mut self, id: PaneId) {
        if self.root.has(id) {
            self.at = id;
        }
    }

    /// Goes to `tab` in the pane that has it. One that no pane has comes to the pane I am in.
    pub fn go_to(&mut self, tab: Tab) {
        self.at = self.holder_of(&tab).unwrap_or(self.at);
        if let Some(pane) = self.pane_mut(self.at) {
            pane.go_to(tab);
        }
    }

    /// Takes `tab` out, and its pane too when that has no other one.
    pub fn remove(&mut self, tab: &Tab) {
        for pane in self.root.panes_mut() {
            pane.remove(tab);
        }
        self.drop_the_empty();
    }

    /// Drops the panes without a tab. When I was in one of them, I am in the one that takes its room.
    fn drop_the_empty(&mut self) {
        let is_empty = |pane: &Pane| pane.tabs.is_empty();
        if self.pane(self.at).is_some_and(is_empty)
            && let Some(heir) = self.root.heir(self.at)
        {
            self.at = heir;
        }
        // The one I am in stays when none has a tab.
        let empty = Node::Pane(Pane {
            id: self.at,
            ..Pane::default()
        });
        let root = std::mem::replace(&mut self.root, empty);
        if let Some(root) = root.without_the_empty() {
            self.root = root;
        }
    }

    /// Goes by the sessions that the workspace has: one that is new has a tab in the pane I am in unless I `closed` it,
    /// and one that is not there any more has none.
    pub fn follow(&mut self, sessions: &[&SessionId], closed: &BTreeSet<SessionId>) {
        for pane in self.root.panes_mut() {
            let is_gone = |tab: &&Tab| match tab {
                Tab::Session(id) => !sessions.contains(&id),
                Tab::Changes => false,
            };
            let gone: Vec<Tab> = pane.tabs.iter().filter(is_gone).cloned().collect();
            for tab in &gone {
                pane.remove(tab);
            }
        }
        let new = sessions.iter().filter(|id| !closed.contains(**id));
        let new = new.map(|id| Tab::Session((*id).clone()));
        let new: Vec<Tab> = new.filter(|tab| self.holder_of(tab).is_none()).collect();
        self.drop_the_empty();
        if let Some(pane) = self.pane_mut(self.at) {
            pane.tabs.extend(new);
            if pane.front.is_none() {
                pane.front = pane.tabs.first().cloned();
            }
        }
    }

    /// The tab `by` places after the one in front, around the ends of its row.
    pub fn beside(&self, by: isize, room: Room) -> Option<Tab> {
        let tabs = self.row_of(self.at, room);
        let front = self.front()?;
        let at = tabs.iter().position(|it| *it == front)?;
        let next = at.checked_add_signed(by).unwrap_or(tabs.len() - 1);
        tabs.get(next).or(tabs.first()).map(|tab| (*tab).clone())
    }

    /// The pane that way from the one I am in, by where they are drawn: of several, the closest one.
    pub fn neighbour(&self, way: Way, room: Room) -> Option<PaneId> {
        let panes = self.laid_out(room).panes;
        let (_, mine) = *panes.iter().find(|(id, _)| *id == self.at)?;
        panes
            .iter()
            .filter(|(_, place)| mine.has_on_its(way, *place))
            .min_by_key(|(_, place)| mine.distance(way, *place))
            .map(|(id, _)| *id)
    }

    /// Whether another pane fits in the pane `id`, on that side.
    pub fn has_room_in(&self, id: PaneId, way: Way, room: Room) -> bool {
        if self.is_folded(room) {
            return false;
        }
        let panes = self.laid_out(room).panes;
        let mut place = panes.iter().filter(|(it, _)| *it == id);
        place.next().is_some_and(|(_, place)| match way {
            Way::Left | Way::Right => place.width >= NARROWEST * 2 + LINE,
            Way::Up | Way::Down => place.height >= LOWEST * 2 + LINE,
        })
    }

    fn goes(&self, way: Way, room: Room) -> Option<Goes> {
        let pane = self.pane(self.at)?;
        pane.front.as_ref()?;
        if let Some(neighbour) = self.neighbour(way, room) {
            return Some(Goes::To(neighbour));
        }
        // A pane with one tab would only be made again.
        let can_split = pane.tabs.len() > 1 && self.has_room_in(self.at, way, room);
        can_split.then_some(Goes::IntoANewPane)
    }

    pub fn can_move(&self, way: Way, room: Room) -> bool {
        self.goes(way, room).is_some()
    }

    /// Moves the tab in front that way, and me with it: to the pane there, or into the pane `new` when there is none.
    pub fn move_the_front(&mut self, way: Way, room: Room, new: PaneId) {
        let (Some(goes), Some(tab)) = (self.goes(way, room), self.front().cloned()) else {
            return;
        };
        match goes {
            Goes::IntoANewPane => {
                self.split_off(tab, self.at, way, room, new);
            }
            Goes::To(pane) => {
                self.remove(&tab);
                self.at = pane;
                self.go_to(tab);
            }
        }
    }

    /// Puts `tab`, wherever it is, alone in the pane `new` on that side of `beside`, and goes there. Returns whether it
    /// did: not when there is no room, and not when `beside` has nothing else.
    pub fn split_off(
        &mut self,
        tab: Tab,
        beside: PaneId,
        way: Way,
        room: Room,
        new: PaneId,
    ) -> bool {
        let has_another = |pane: &Pane| pane.tabs.iter().any(|it| *it != tab);
        if !self.pane(beside).is_some_and(has_another) || !self.has_room_in(beside, way, room) {
            return false;
        }
        self.remove(&tab);
        let pane = Pane {
            id: new,
            front: Some(tab.clone()),
            tabs: vec![tab],
        };
        let one = Node::Pane(Pane::default());
        self.root = std::mem::replace(&mut self.root, one).with_a_pane(pane, beside, way);
        self.at = new;
        true
    }
}
