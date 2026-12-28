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

    pub(crate) fn place(self) -> PanePlace {
        PanePlace {
            left: 0,
            top: 0,
            width: self.width,
            height: self.height,
        }
    }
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

    /// Where `at` is in it, from its top left, when it is in it.
    fn within(self, at: Pointer) -> Option<(u32, u32)> {
        let x = u32::try_from(at.x).ok()?.checked_sub(self.left)?;
        let y = u32::try_from(at.y).ok()?.checked_sub(self.top)?;
        (x < self.width && y < self.height).then_some((x, y))
    }

    /// The half of it on that side.
    fn half(self, way: Way) -> Self {
        let (width, height) = (self.width / 2, self.height / 2);
        match way {
            Way::Left => Self { width, ..self },
            Way::Right => Self {
                left: self.right() - width,
                width,
                ..self
            },
            Way::Up => Self { height, ..self },
            Way::Down => Self {
                top: self.bottom() - height,
                height,
                ..self
            },
        }
    }

    /// What is under its row of tabs.
    fn under_the_tabs(self) -> Self {
        Self {
            top: self.top + TABS_HEIGHT,
            height: self.height.saturating_sub(TABS_HEIGHT),
            ..self
        }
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

/// How the two sides of a split stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// The two sides stand next to each other.
    Across,
    /// One stands over the other.
    Down,
}

/// How much of the room of a split its first side has, in parts of a million.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Share(u32);

impl Share {
    const WHOLE: u32 = 1_000_000;
    const HALF: Self = Self(Self::WHOLE / 2);

    /// The least one that gives `points` of `all`.
    fn that_gives(points: u32, all: u32) -> Self {
        let parts = u64::from(points) * u64::from(Self::WHOLE);
        let parts = parts.div_ceil(u64::from(all.max(1)));
        Self(u32::try_from(parts).unwrap_or(Self::WHOLE).min(Self::WHOLE))
    }

    fn of(self, all: u32) -> u32 {
        let points = u64::from(all) * u64::from(self.0) / u64::from(Self::WHOLE);
        u32::try_from(points).unwrap_or(all)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Split {
    direction: Direction,
    /// How much of the room `first` has, as far as no pane gets too small.
    share: Share,
    /// The left side, or the upper one.
    first: Node,
    second: Node,
}

impl Split {
    /// Two halves.
    fn even(direction: Direction, first: Node, second: Node) -> Self {
        Self {
            direction,
            share: Share::HALF,
            first,
            second,
        }
    }

    /// `new` on that side of `node`.
    fn with(new: Node, node: Node, way: Way) -> Self {
        match way {
            Way::Left => Self::even(Direction::Across, new, node),
            Way::Right => Self::even(Direction::Across, node, new),
            Way::Up => Self::even(Direction::Down, new, node),
            Way::Down => Self::even(Direction::Down, node, new),
        }
    }

    fn line(&self) -> LineId {
        LineId(self.second.first_pane())
    }

    /// The room that the two sides share when it is drawn at `place`, and the least that each of them needs.
    fn shares(&self, place: PanePlace) -> (u32, u32, u32) {
        let (first, second) = (self.first.needs(), self.second.needs());
        let (all, first, second) = match self.direction {
            Direction::Across => (place.width, first.width, second.width),
            Direction::Down => (place.height, first.height, second.height),
        };
        (all.saturating_sub(LINE), first, second)
    }

    /// Where its first side, the line and its second side are when it is drawn at `place`.
    fn sides(&self, place: PanePlace) -> (PanePlace, PanePlace, PanePlace) {
        let (all, first, second) = self.shares(place);
        let first = self
            .share
            .of(all)
            .max(first)
            .min(all.saturating_sub(second));
        let at = |from: u32, size: u32| match self.direction {
            Direction::Across => PanePlace {
                left: place.left + from,
                width: size,
                ..place
            },
            Direction::Down => PanePlace {
                top: place.top + from,
                height: size,
                ..place
            },
        };
        (at(0, first), at(first, LINE), at(first + LINE, all - first))
    }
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

    /// The tabs of all its panes, as the one row that folded panes have.
    fn tabs(&self) -> Vec<&Tab> {
        self.panes()
            .into_iter()
            .flat_map(|pane| &pane.tabs)
            .collect()
    }

    /// How its panes stand, whatever room each of them has.
    fn arranged(&self) -> Arranged<'_> {
        let split = match self {
            Self::Pane(pane) => return Arranged::Pane(&pane.tabs),
            Self::Split(split) => split,
        };
        let sides = [&split.first, &split.second].into_iter();
        let sides = sides.flat_map(|side| match side.arranged() {
            // Three next to each other look the same, whichever two of them were split first.
            Arranged::Split(direction, sides) if direction == split.direction => sides,
            other => vec![other],
        });
        Arranged::Split(split.direction, sides.collect())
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

    /// Puts it at `place`.
    fn lay_out(&self, place: PanePlace, laid: &mut LaidOut) {
        let split = match self {
            Self::Pane(pane) => return laid.panes.push((pane.id, place)),
            Self::Split(split) => split,
        };
        let (first, line, second) = split.sides(place);
        split.first.lay_out(first, laid);
        laid.lines.push(LineView {
            id: split.line(),
            direction: split.direction,
            place: line,
        });
        split.second.lay_out(second, laid);
    }

    /// The pane at its top left.
    fn first_pane(&self) -> PaneId {
        match self {
            Self::Pane(pane) => pane.id,
            Self::Split(split) => split.first.first_pane(),
        }
    }

    /// Finds the split that `line` is drawn in, and where that is when this is drawn at `place`.
    fn split_at(&mut self, line: LineId, place: PanePlace) -> Option<(&mut Split, PanePlace)> {
        let Self::Split(split) = self else {
            return None;
        };
        if split.line() == line {
            return Some((split.as_mut(), place));
        }
        let (first, _, second) = split.sides(place);
        match split.first.has(line.0) {
            true => split.first.split_at(line, first),
            false => split.second.split_at(line, second),
        }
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
                    share,
                    first,
                    second,
                } = *split;
                match (first.without_the_empty(), second.without_the_empty()) {
                    (Some(first), Some(second)) => Some(Self::Split(Box::new(Split {
                        direction,
                        share,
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
            Self::Pane(pane) if pane.id == beside => Self::Split(Box::new(Split::with(
                Self::Pane(new),
                Self::Pane(pane),
                way,
            ))),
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

/// How panes stand next to each other and over each other.
#[derive(Debug, PartialEq, Eq)]
enum Arranged<'a> {
    Pane(&'a [Tab]),
    Split(Direction, Vec<Arranged<'a>>),
}

/// Where each pane is drawn, and each line between two.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LaidOut {
    pub panes: Vec<(PaneId, PanePlace)>,
    pub lines: Vec<LineView>,
}

/// What names a line between two panes: the pane at the top left of what is right of it or under it. No two lines have
/// the same one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineId(PaneId);

impl LineId {
    /// Its number, to tell what is drawn of it from what is drawn of the others.
    pub fn as_u64(self) -> u64 {
        self.0.as_u64()
    }
}

/// A line between two sides of a split, which can be dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineView {
    pub id: LineId,
    pub direction: Direction,
    pub place: PanePlace,
}

/// Where the mouse is, in points from the top left of the main area. It may be outside of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pointer {
    pub x: i32,
    pub y: i32,
}

/// Where a tab is drawn in its row, in points from the left of the main area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabPlace {
    pub tab: Tab,
    pub left: u32,
    pub width: u32,
}

/// Where a tab that I drag lands when I let go of it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Landing {
    /// In the row of this pane, before this tab or after the last one.
    InTheRow { pane: PaneId, before: Option<Tab> },
    /// In this pane, after its tabs.
    InThePane(PaneId),
    /// In a new pane, on that side of this one.
    Beside { pane: PaneId, way: Way },
    /// In a new pane on that side of all of them.
    BesideAll(Way),
}

/// What is drawn where a tab lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandsAt {
    /// A line in a row of tabs.
    Line(PanePlace),
    /// The room that the tab gets.
    Room(PanePlace),
}

/// How high the row of tabs of a pane is.
pub const TABS_HEIGHT: u32 = 46;

/// How far from an edge of the main area a tab lands beside all panes.
const EDGE: u32 = 22;

/// How far from an edge of a pane a tab lands beside that one, in parts of a thousand of its size.
const NEAR_AN_EDGE: u32 = 300;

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
        let all = room.place();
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
            true => self.root.tabs(),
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
        self.put_in_a_pane(tab, new, |root, pane| root.with_a_pane(pane, beside, way));
        true
    }

    /// Puts `tab`, which no pane has, alone in the pane `new`, which `join` puts among the others, and goes there.
    fn put_in_a_pane(&mut self, tab: Tab, new: PaneId, join: impl FnOnce(Node, Pane) -> Node) {
        let pane = Pane {
            id: new,
            front: Some(tab.clone()),
            tabs: vec![tab],
        };
        let one = Node::Pane(Pane::default());
        self.root = join(std::mem::replace(&mut self.root, one), pane);
        self.at = new;
    }

    /// Where `tab` lands when I let go of it at `at`, with the tabs drawn at `tabs`, and what is drawn there. It lands
    /// nowhere when that changes nothing or no pane fits.
    fn landing(
        &self,
        tab: &Tab,
        at: Pointer,
        tabs: &[TabPlace],
        room: Room,
    ) -> Option<(Landing, LandsAt)> {
        let panes = self.laid_out(room).panes;
        let mut under = panes.iter().filter(|(_, place)| place.within(at).is_some());
        let (pane, place) = *under.next()?;
        let landing = if place.under_the_tabs().within(at).is_none() {
            self.in_the_row(pane, place, at, tabs, room)
        } else if self.is_folded(room) {
            return None;
        } else {
            let beside_all = self.beside_all(at, room);
            beside_all.or_else(|| self.in_the_pane(pane, place, at, room))?
        };
        self.may_land(tab, &landing.0, room).then_some(landing)
    }

    fn in_the_row(
        &self,
        pane: PaneId,
        place: PanePlace,
        at: Pointer,
        tabs: &[TabPlace],
        room: Room,
    ) -> (Landing, LandsAt) {
        let row = self.row_of(pane, room);
        let in_it = || tabs.iter().filter(|it| row.contains(&&it.tab));
        let x = u32::try_from(at.x).unwrap_or_default();
        let before = in_it().find(|it| x < it.left + it.width / 2);
        let left = match (before, in_it().next_back()) {
            (Some(before), _) => before.left.saturating_sub(2),
            (None, Some(last)) => last.left + last.width + 1,
            (None, None) => place.left + 8,
        };
        let before = before.map(|it| it.tab.clone());
        // Folded panes show the tabs of all of them in one row.
        let pane = match &before {
            Some(before) => self.holder_of(before).unwrap_or(pane),
            None if self.is_folded(room) => self.root.panes().last().map_or(pane, |it| it.id),
            None => pane,
        };
        let line = PanePlace {
            left,
            top: place.top + 9,
            width: 2,
            height: 28,
        };
        (Landing::InTheRow { pane, before }, LandsAt::Line(line))
    }

    /// Beside all the panes, near an edge of the main area: not at its top, where a row of tabs is.
    fn beside_all(&self, at: Pointer, room: Room) -> Option<(Landing, LandsAt)> {
        if !matches!(self.root, Node::Split(_)) {
            return None;
        }
        let (x, y) = room.place().within(at)?;
        let way = if x < EDGE {
            Way::Left
        } else if room.width - x <= EDGE {
            Way::Right
        } else if room.height - y <= EDGE {
            Way::Down
        } else {
            return None;
        };
        let needs = self.root.needs();
        let fits = match way {
            Way::Left | Way::Right => needs.width + LINE + NARROWEST <= room.width,
            Way::Up | Way::Down => needs.height + LINE + LOWEST <= room.height,
        };
        let drawn = LandsAt::Room(room.place().half(way));
        fits.then_some((Landing::BesideAll(way), drawn))
    }

    /// Beside the pane when that is near an edge of it where another one fits, and in it otherwise.
    fn in_the_pane(
        &self,
        pane: PaneId,
        place: PanePlace,
        at: Pointer,
        room: Room,
    ) -> Option<(Landing, LandsAt)> {
        let body = place.under_the_tabs();
        let (x, y) = body.within(at)?;
        let near = |way: &Way| {
            let (far, all) = match way {
                Way::Left => (x, body.width),
                Way::Right => (body.width - x, body.width),
                Way::Up => (y, body.height),
                Way::Down => (body.height - y, body.height),
            };
            far * 1000 / all
        };
        let ways = [Way::Left, Way::Right, Way::Up, Way::Down].into_iter();
        let way = ways
            .filter(|way| near(way) < NEAR_AN_EDGE && self.has_room_in(pane, *way, room))
            .min_by_key(near);
        Some(match way {
            Some(way) => {
                let drawn = LandsAt::Room(place.half(way));
                (Landing::Beside { pane, way }, drawn)
            }
            None => (Landing::InThePane(pane), LandsAt::Room(body)),
        })
    }

    /// Whether I see the tabs in another order, or in other panes, once `tab` landed there.
    fn may_land(&self, tab: &Tab, landing: &Landing, room: Room) -> bool {
        let Some(from) = self.holder_of(tab).and_then(|id| self.pane(id)) else {
            return false;
        };
        let is_alone = from.tabs.len() == 1;
        let stays = match landing {
            Landing::InTheRow { before, .. } => before.as_ref() == Some(tab),
            Landing::InThePane(pane) => *pane == from.id,
            Landing::Beside { pane, .. } => is_alone && *pane == from.id,
            Landing::BesideAll(_) => false,
        };
        if stays {
            return false;
        }
        let mut after = self.clone();
        after.put(tab.clone(), landing.clone(), PaneId::default());
        // One row has the tabs of all panes while they are folded, and does not say whose they are.
        match self.is_folded(room) {
            true => after.root.tabs() != self.root.tabs(),
            false => after.root.arranged() != self.root.arranged(),
        }
    }

    /// What is drawn where `tab` lands when I let go of it at `at`.
    pub fn lands_at(
        &self,
        tab: &Tab,
        at: Pointer,
        tabs: &[TabPlace],
        room: Room,
    ) -> Option<LandsAt> {
        self.landing(tab, at, tabs, room).map(|(_, drawn)| drawn)
    }

    /// Lets `tab` land where I let go of it, and goes there. A pane that is made for it is `new`. Returns whether it
    /// landed.
    pub fn land(
        &mut self,
        tab: Tab,
        at: Pointer,
        tabs: &[TabPlace],
        room: Room,
        new: PaneId,
    ) -> bool {
        let landing = self.landing(&tab, at, tabs, room);
        let lands = landing.is_some();
        if let Some((landing, _)) = landing {
            self.put(tab, landing, new);
        }
        lands
    }

    /// Takes `tab` from where it is to where it lands, and goes there.
    fn put(&mut self, tab: Tab, landing: Landing, new: PaneId) {
        self.remove(&tab);
        let (pane, before) = match landing {
            Landing::InTheRow { pane, before } => (pane, before),
            Landing::InThePane(pane) => (pane, None),
            Landing::Beside { pane, way } => {
                self.put_in_a_pane(tab, new, |root, it| root.with_a_pane(it, pane, way));
                return;
            }
            Landing::BesideAll(way) => {
                let beside =
                    |root, it| Node::Split(Box::new(Split::with(Node::Pane(it), root, way)));
                self.put_in_a_pane(tab, new, beside);
                return;
            }
        };
        self.at = pane;
        if let Some(pane) = self.pane_mut(pane) {
            let before = before.and_then(|before| pane.place_of(&before));
            pane.tabs
                .insert(before.unwrap_or(pane.tabs.len()), tab.clone());
            pane.front = Some(tab);
        }
    }

    /// Draws the line `line` at `at`, or as near to it as the panes on both sides allow.
    pub fn drag_the_line(&mut self, line: LineId, at: Pointer, room: Room) {
        if self.is_folded(room) {
            return;
        }
        let Some((split, place)) = self.root.split_at(line, room.place()) else {
            return;
        };
        let (all, first, second) = split.shares(place);
        let (at, from) = match split.direction {
            Direction::Across => (at.x, place.left),
            Direction::Down => (at.y, place.top),
        };
        let points = u32::try_from(at).unwrap_or_default().saturating_sub(from);
        let points = points.max(first).min(all.saturating_sub(second));
        split.share = Share::that_gives(points, all);
    }

    /// Gives both sides of the line `line` a half.
    pub fn halve(&mut self, line: LineId, room: Room) {
        if let Some((split, _)) = self.root.split_at(line, room.place()) {
            split.share = Share::HALF;
        }
    }
}
