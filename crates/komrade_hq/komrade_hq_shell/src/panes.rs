//! The panes of the main area: a tree for each workspace, in which each pane has tabs of its own and shows one of them.
//!
//! A pane stands where the tree says, in the room that the main area has. When that is too little for all of them they
//! are folded: one pane with all the tabs is shown, and the tree waits for more room.

use std::collections::BTreeMap;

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
    /// Its number, to tell what is drawn of it from what is drawn of the others.
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

/// What names a line between two panes, for as long as the window is open. No two lines of the window have one name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineId(u64);

impl LineId {
    /// Its number, to tell what is drawn of it from what is drawn of the others.
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

/// Gives each pane and each line of the window its name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Names {
    last: u64,
}

impl Names {
    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    pub fn pane(&mut self) -> PaneId {
        PaneId(self.next())
    }

    pub fn line(&mut self) -> LineId {
        LineId(self.next())
    }

    /// Those of a pane that a tab may get for itself.
    pub fn new_pane(&mut self) -> NewPane {
        NewPane {
            pane: self.pane(),
            line: self.line(),
        }
    }
}

/// What a pane is called that a tab gets for itself, with the line between it and what it stands beside.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NewPane {
    pub pane: PaneId,
    pub line: LineId,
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

/// A pane of the tree, with its tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pane {
    pub id: PaneId,
    pub tabs: Vec<Tab>,
}

impl Pane {
    fn place_of(&self, tab: &Tab) -> Option<usize> {
        self.tabs.iter().position(|it| it == tab)
    }

    fn has_another_than(&self, tab: &Tab) -> bool {
        self.tabs.iter().any(|it| it != tab)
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

/// How much of the room of a split its first side has, in parts of a million: more than none, and less than all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Share(u32);

impl Share {
    const WHOLE: u32 = 1_000_000;
    pub const HALF: Self = Self(Self::WHOLE / 2);

    pub fn of_millionths(millionths: u32) -> Self {
        Self(millionths.clamp(1, Self::WHOLE - 1))
    }

    pub fn millionths(self) -> u32 {
        self.0
    }

    /// The least one that gives `points` of `all`.
    fn that_gives(points: u32, all: u32) -> Self {
        let parts = u64::from(points) * u64::from(Self::WHOLE);
        let parts = parts.div_ceil(u64::from(all.max(1)));
        Self::of_millionths(u32::try_from(parts).unwrap_or(Self::WHOLE))
    }

    fn of(self, all: u32) -> u32 {
        let points = u64::from(all) * u64::from(self.0) / u64::from(Self::WHOLE);
        u32::try_from(points).unwrap_or(all)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Split {
    /// The line between its two sides.
    pub line: LineId,
    pub direction: Direction,
    /// How much of the room `first` has, as far as no pane gets too small.
    pub share: Share,
    /// The left side, or the upper one.
    pub first: Node,
    pub second: Node,
}

impl Split {
    /// Two halves, with `new` on that side of `node`.
    fn with(new: Node, node: Node, way: Way, line: LineId) -> Self {
        let (direction, first, second) = match way {
            Way::Left => (Direction::Across, new, node),
            Way::Right => (Direction::Across, node, new),
            Way::Up => (Direction::Down, new, node),
            Way::Down => (Direction::Down, node, new),
        };
        Self {
            line,
            direction,
            share: Share::HALF,
            first,
            second,
        }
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
pub(crate) enum Node {
    Pane(Pane),
    Split(Box<Split>),
}

impl Node {
    /// The panes, from the top left on.
    pub fn panes(&self) -> Vec<&Pane> {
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

    /// The pane that has `tab`.
    pub fn holder_of(&self, tab: &Tab) -> Option<PaneId> {
        let panes = self.panes();
        let mut with_it = panes.iter().filter(|pane| pane.place_of(tab).is_some());
        with_it.next().map(|pane| pane.id)
    }

    pub fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.panes().into_iter().find(|pane| pane.id == id)
    }

    fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        self.panes_mut().into_iter().find(|pane| pane.id == id)
    }

    pub fn has(&self, id: PaneId) -> bool {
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
            id: split.line,
            direction: split.direction,
            place: line,
        });
        split.second.lay_out(second, laid);
    }

    /// The pane at its top left.
    pub fn first_pane(&self) -> PaneId {
        match self {
            Self::Pane(pane) => pane.id,
            Self::Split(split) => split.first.first_pane(),
        }
    }

    /// Finds the split that `line` is drawn in, and where that is when this is drawn at `place`.
    fn split_at(&self, line: LineId, place: PanePlace) -> Option<(&Split, PanePlace)> {
        let Self::Split(split) = self else {
            return None;
        };
        if split.line == line {
            return Some((split, place));
        }
        let (first, _, second) = split.sides(place);
        let in_the_first = split.first.split_at(line, first);
        in_the_first.or_else(|| split.second.split_at(line, second))
    }

    /// Gives the first side of the line `line` this share, when it is there.
    pub fn share(&mut self, line: LineId, share: Share) {
        if let Self::Split(split) = self {
            if split.line == line {
                split.share = share;
            }
            split.first.share(line, share);
            split.second.share(line, share);
        }
    }

    /// The panes that may take the room of `gone`, one of its own: those on the other side of the split that is closest
    /// to it first.
    fn heirs(&self, gone: PaneId) -> Vec<PaneId> {
        let Self::Split(split) = self else {
            return Vec::new();
        };
        let (its_side, other) = match split.first.has(gone) {
            true => (&split.first, &split.second),
            false => (&split.second, &split.first),
        };
        let mut heirs = its_side.heirs(gone);
        heirs.extend(other.panes().iter().map(|pane| pane.id));
        heirs
    }

    /// The same without the panes that have no tab, or none when no pane has one.
    fn without_the_empty(self) -> Option<Self> {
        match self {
            Self::Pane(pane) => (!pane.tabs.is_empty()).then_some(Self::Pane(pane)),
            Self::Split(split) => {
                let Split {
                    line,
                    direction,
                    share,
                    first,
                    second,
                } = *split;
                match (first.without_the_empty(), second.without_the_empty()) {
                    (Some(first), Some(second)) => Some(Self::Split(Box::new(Split {
                        line,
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

    /// Takes `tab` out of the pane that has it.
    fn take_out(&mut self, tab: &Tab) {
        for pane in self.panes_mut() {
            pane.tabs.retain(|it| it != tab);
        }
    }

    /// Lets go of the panes without a tab, but for the first one when none has any.
    fn drop_the_empty(&mut self) {
        let nothing = Self::Pane(Pane {
            id: self.first_pane(),
            tabs: Vec::new(),
        });
        let root = std::mem::replace(self, nothing);
        if let Some(root) = root.without_the_empty() {
            *self = root;
        }
    }

    /// Closes `tab`, and its pane too when that has no other one.
    pub fn close(&mut self, tab: &Tab) {
        self.take_out(tab);
        self.drop_the_empty();
    }

    /// Puts `tab`, wherever it is, at `place`. A pane that is made for it is `new`. It stays when the pane that `place`
    /// names is gone.
    pub fn put(&mut self, tab: &Tab, place: &Place, new: NewPane) {
        match place {
            Place::In { pane, before } if self.has(*pane) => {
                self.put_in(tab, *pane, before.as_ref());
            }
            Place::Beside { pane, way } if let Some(beside) = self.pane(*pane) => {
                if !beside.has_another_than(tab) {
                    return self.put_in(tab, *pane, None);
                }
                self.close(tab);
                if let Some(node) = self.node_mut(*pane) {
                    node.split_for(tab, *way, new);
                }
            }
            Place::BesideAll { way } => {
                if !self.panes().iter().any(|pane| pane.has_another_than(tab)) {
                    return self.put_in(tab, self.first_pane(), None);
                }
                self.close(tab);
                self.split_for(tab, *way, new);
            }
            Place::In { .. } | Place::Beside { .. } => {}
        }
    }

    /// Puts `tab`, which no pane has, alone in the pane `new` on that side of this.
    fn split_for(&mut self, tab: &Tab, way: Way, new: NewPane) {
        let pane = |tabs| Self::Pane(Pane { id: new.pane, tabs });
        let before = std::mem::replace(self, pane(Vec::new()));
        let split = Split::with(pane(vec![tab.clone()]), before, way, new.line);
        *self = Self::Split(Box::new(split));
    }

    fn put_in(&mut self, tab: &Tab, pane: PaneId, before: Option<&Tab>) {
        self.take_out(tab);
        if let Some(pane) = self.pane_mut(pane) {
            let before = before.and_then(|before| pane.place_of(before));
            let at = before.unwrap_or(pane.tabs.len());
            pane.tabs.insert(at, tab.clone());
        }
        self.drop_the_empty();
    }

    /// The part of it that is the pane `id`.
    fn node_mut(&mut self, id: PaneId) -> Option<&mut Self> {
        if matches!(self, Self::Pane(pane) if pane.id == id) {
            return Some(self);
        }
        match self {
            Self::Pane(_) => None,
            Self::Split(split) => {
                let Split { first, second, .. } = &mut **split;
                first.node_mut(id).or_else(|| second.node_mut(id))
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

/// Where a tab goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    /// Into this pane, before this tab or after the last one.
    In { pane: PaneId, before: Option<Tab> },
    /// Into a new pane, on that side of this one.
    Beside { pane: PaneId, way: Way },
    /// Into a new pane on that side of all of them.
    BesideAll { way: Way },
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

/// The panes of one workspace as they are drawn. A pane has a tab, but for the one of a workspace with none, and a tab is
/// in one pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Panes {
    root: Node,
    /// The pane that I am in.
    at: PaneId,
    /// The tab that each pane shows.
    fronts: BTreeMap<PaneId, Tab>,
}

impl Panes {
    /// One pane without a tab.
    pub fn empty(id: PaneId) -> Self {
        Self {
            root: Node::Pane(Pane {
                id,
                tabs: Vec::new(),
            }),
            at: id,
            fronts: BTreeMap::new(),
        }
    }

    /// Draws `root` from now on, with the tabs that `is_there` says alone. Each pane shows the tab that it showed, or the
    /// one that took its place, and I stay at my tab when it went to another pane. When my pane is gone I am in the one
    /// that takes its room.
    pub fn draw(&mut self, root: Node, is_there: impl Fn(&Tab) -> bool) {
        let mine = match root.has(self.at) {
            true => self.at,
            false => root.first_pane(),
        };
        let mut drawn = root;
        for pane in drawn.panes_mut() {
            pane.tabs.retain(&is_there);
        }
        let nothing = Self::empty(mine).root;
        let before = std::mem::replace(self, Self::empty(mine));
        self.root = drawn.without_the_empty().unwrap_or(nothing);
        let fronts = self.root.panes().into_iter().filter_map(|pane| {
            let front = before.front_in(pane)?;
            Some((pane.id, front.clone()))
        });
        self.fronts = fronts.collect();
        let my_tab = before.front().cloned();
        let went_to = my_tab.and_then(|tab| Some((self.root.holder_of(&tab)?, tab)));
        if let Some((pane, tab)) = went_to {
            self.at = pane;
            self.fronts.insert(pane, tab);
        } else if self.root.has(before.at) {
            self.at = before.at;
        } else {
            let mut heirs = before.root.heirs(before.at).into_iter();
            let heir = heirs.find(|heir| self.root.has(*heir));
            self.at = heir.unwrap_or(self.root.first_pane());
        }
    }

    /// The tab that `pane` shows after this one: the one that it showed, or else the one that comes to its place.
    fn front_in<'a>(&self, pane: &'a Pane) -> Option<&'a Tab> {
        let still_there = |tab: &Tab| pane.tabs.iter().find(|it| *it == tab);
        let showed = self.fronts.get(&pane.id).and_then(|front| {
            let before = &self.root.pane(pane.id)?.tabs;
            let at = before.iter().position(|it| it == front)?;
            let (left_of_it, from_it) = before.split_at(at);
            let mut closest = from_it.iter().chain(left_of_it.iter().rev());
            closest.find_map(still_there)
        });
        showed.or(pane.tabs.first())
    }

    pub fn at(&self) -> PaneId {
        self.at
    }

    /// The tab that the pane I am in shows.
    pub fn front(&self) -> Option<&Tab> {
        self.front_of(self.at)
    }

    /// The tab that this pane shows.
    pub fn front_of(&self, id: PaneId) -> Option<&Tab> {
        self.fronts.get(&id)
    }

    /// The tab that each pane shows, from the top left on, whether they are folded or not.
    pub fn fronts(&self) -> Vec<Tab> {
        let panes = self.root.panes().into_iter();
        panes
            .filter_map(|pane| self.front_of(pane.id).cloned())
            .collect()
    }

    pub fn tabs(&self) -> Vec<&Tab> {
        self.root.tabs()
    }

    /// The pane that has `tab`.
    pub fn holder_of(&self, tab: &Tab) -> Option<PaneId> {
        self.root.holder_of(tab)
    }

    pub fn has(&self, id: PaneId) -> bool {
        self.root.has(id)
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
                let pane = self.root.pane(id).into_iter();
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

    /// Goes to `tab` in the pane that has it, when one has.
    pub fn go_to(&mut self, tab: &Tab) {
        if let Some(pane) = self.holder_of(tab) {
            self.at = pane;
            self.fronts.insert(pane, tab.clone());
        }
    }

    /// The pane that has `tab` shows it. I stay where I am.
    pub fn show(&mut self, tab: &Tab) {
        if let Some(pane) = self.holder_of(tab) {
            self.fronts.insert(pane, tab.clone());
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

    /// Where the tab in front goes when I move it that way: to the pane there, or into a new one when there is none and
    /// one fits.
    pub fn goes(&self, way: Way, room: Room) -> Option<Place> {
        let (at, front) = (self.at, self.front()?);
        if let Some(pane) = self.neighbour(way, room) {
            return Some(Place::In { pane, before: None });
        }
        // A pane with one tab would only be made again.
        self.may_split(front, at, way, room)
            .then_some(Place::Beside { pane: at, way })
    }

    /// Whether `tab` can have a new pane on that side of `beside`: not when there is no room, and not when `beside` has
    /// nothing else.
    pub fn may_split(&self, tab: &Tab, beside: PaneId, way: Way, room: Room) -> bool {
        let pane = self.root.pane(beside);
        pane.is_some_and(|pane| pane.has_another_than(tab)) && self.has_room_in(beside, way, room)
    }

    /// Where `tab` lands when I let go of it at `at`, with the tabs drawn at `tabs`, and what is drawn there. It lands
    /// nowhere when that changes nothing or no pane fits.
    fn landing(
        &self,
        tab: &Tab,
        at: Pointer,
        tabs: &[TabPlace],
        room: Room,
    ) -> Option<(Place, LandsAt)> {
        let panes = self.laid_out(room).panes;
        let mut under = panes.iter().filter(|(_, place)| place.within(at).is_some());
        let (pane, place) = *under.next()?;
        let landing = if place.under_the_tabs().within(at).is_none() {
            self.in_the_row(pane, place, at, tabs, room)
        } else if self.is_folded(room) {
            return None;
        } else {
            let beside_all = self.beside_all(at, room);
            beside_all.or_else(|| self.in_the_pane(tab, pane, place, at, room))?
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
    ) -> (Place, LandsAt) {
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
        (Place::In { pane, before }, LandsAt::Line(line))
    }

    /// Beside all the panes, near an edge of the main area: not at its top, where a row of tabs is.
    fn beside_all(&self, at: Pointer, room: Room) -> Option<(Place, LandsAt)> {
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
        fits.then_some((Place::BesideAll { way }, drawn))
    }

    /// Beside the pane when that is near an edge of it where another one fits, and in it otherwise.
    fn in_the_pane(
        &self,
        tab: &Tab,
        pane: PaneId,
        place: PanePlace,
        at: Pointer,
        room: Room,
    ) -> Option<(Place, LandsAt)> {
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
                (Place::Beside { pane, way }, drawn)
            }
            // It is in it already, and would only go behind the others.
            None if self.holder_of(tab) == Some(pane) => return None,
            None => (Place::In { pane, before: None }, LandsAt::Room(body)),
        })
    }

    /// Whether I see the tabs in another order, or in other panes, once `tab` is at `place`.
    fn may_land(&self, tab: &Tab, place: &Place, room: Room) -> bool {
        let is_before_itself =
            matches!(place, Place::In { before, .. } if before.as_ref() == Some(tab));
        if self.holder_of(tab).is_none() || is_before_itself {
            return false;
        }
        let mut after = self.root.clone();
        after.put(tab, place, NewPane::default());
        // One row has the tabs of all panes while they are folded, and does not say whose they are.
        match self.is_folded(room) {
            true => after.tabs() != self.root.tabs(),
            false => after.arranged() != self.root.arranged(),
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

    /// Where `tab` goes when I let go of it at `at`.
    pub fn lands(&self, tab: &Tab, at: Pointer, tabs: &[TabPlace], room: Room) -> Option<Place> {
        self.landing(tab, at, tabs, room).map(|(place, _)| place)
    }

    /// The share that the line `line` gives when it is at `at`, or as near to it as the panes on both sides allow.
    pub fn share_at(&self, line: LineId, at: Pointer, room: Room) -> Option<Share> {
        if self.is_folded(room) {
            return None;
        }
        let (split, place) = self.root.split_at(line, room.place())?;
        let (all, first, second) = split.shares(place);
        let (at, from) = match split.direction {
            Direction::Across => (at.x, place.left),
            Direction::Down => (at.y, place.top),
        };
        let points = u32::try_from(at).unwrap_or_default().saturating_sub(from);
        let points = points.max(first).min(all.saturating_sub(second));
        Some(Share::that_gives(points, all))
    }

    /// Draws the line `line` where it gives this share.
    pub fn draw_the_line(&mut self, line: LineId, share: Share) {
        self.root.share(line, share);
    }
}
