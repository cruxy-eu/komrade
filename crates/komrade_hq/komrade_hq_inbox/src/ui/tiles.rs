//! The tiles of the list under their headings.
//!
//! Tiles have different heights, and each follows from what the tile holds. So where everything is, is worked out
//! before anything is drawn, and only what is in sight is.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, Div, FontWeight, Hsla, IntoElement, MouseButton, ScrollHandle, SharedString,
    Stateful, Svg, div, point, prelude::*, px,
};
use gpui_component::tooltip::Tooltip;
use komrade_hq_shell::{Area, MenuAt, RowId, Timestamp};
use komrade_hq_theme::bits::{kbd, letter_mark, turning};
use komrade_hq_theme::{Icon, Theme};

use super::list::{ROW_HEIGHT, checks_icon, last_line, row_icon};
use super::{Around, Run};
use crate::signs::Sign;
use crate::state::InboxCommand;
use crate::tiles::Under;
use crate::view::{
    ChangeLine, ChecksMark, Dot, Hangs, HeadingView, InboxView, LeftOut, LineView, NotAdoptedView,
    TileKind, TileSession, TileView, Tone, UnderView,
};
use crate::{ChangedIn, Filter, Folding, HeadingId, Show, words};

/// The room at both sides of the list, and between its last line and the end.
const ROOM: f32 = 8.;

/// The height of a heading and of the line of a project that its worktrees are behind, and the room above and below a
/// heading.
const HEADING_HEIGHT: f32 = 26.;
const ABOVE_A_HEADING: f32 = 6.;
const BELOW_A_HEADING: f32 = 2.;

/// How far a tile that is under another is to the right of it, and where in that the line between them runs.
const UNDER_INDENT: f32 = 15.;
const UNDER_LINE: f32 = 7.;

/// The room between two tiles.
const BETWEEN: f32 = 4.;

/// What is around the lines of a tile: its border and its padding, on one side.
const AROUND: f32 = 8.;

/// The height of a line of a tile, and the room between two.
const LINE: f32 = 19.;
const BETWEEN_LINES: f32 = 3.;

/// At least this much of the list is drawn, whatever is in sight: before the first frame nobody knows how high the
/// list is, and no window is much higher.
const DRAWN_AT_LEAST: f32 = 2000.;

/// What is drawn at one place of the list, with the room above it.
struct Slot<'a> {
    top: f32,
    above: f32,
    height: f32,
    what: What<'a>,
}

#[derive(Clone, Copy)]
enum What<'a> {
    Heading(&'a HeadingView),
    Tile(&'a TileView),
    NotAdopted(&'a str, &'a NotAdoptedView),
    LeftOut(LeftOut),
}

impl What<'_> {
    fn height(self) -> f32 {
        match self {
            Self::Heading(_) | Self::NotAdopted(..) => HEADING_HEIGHT,
            Self::Tile(tile) => height_of(tile),
            Self::LeftOut(_) => ROW_HEIGHT,
        }
    }

    /// The room between `before` and this.
    fn room_after(self, before: Option<Self>) -> f32 {
        match (before, self) {
            (None, Self::Tile(_)) => ROOM,
            (None, _) => 0.,
            (Some(Self::Heading(_)), Self::Heading(_)) => ABOVE_A_HEADING + BELOW_A_HEADING,
            (Some(Self::Heading(_)), _) => BELOW_A_HEADING,
            // The room under the last tile adds up with the one over the heading.
            (Some(Self::Tile(_)), Self::Heading(_)) => BETWEEN + ABOVE_A_HEADING,
            (Some(_), Self::Heading(_) | Self::LeftOut(_)) => ABOVE_A_HEADING,
            (Some(_), Self::Tile(_) | Self::NotAdopted(..)) => BETWEEN,
        }
    }
}

fn height_of(tile: &TileView) -> f32 {
    // A tile with no workspace says so on its second line, with the number of its pull request.
    let of_changes = match tile.kind {
        TileKind::NoWorkspace => 1,
        TileKind::Workspace | TileKind::NotAdopted | TileKind::Adopting => tile.lines.len(),
    };
    let lines = 1 + of_changes + usize::from(tile.branch.is_some()) + tile.sessions.len();
    // A tile has a few lines, which a float holds as they are.
    let lines = lines as f32;
    2. * AROUND + lines * LINE + (lines - 1.) * BETWEEN_LINES
}

/// Where everything of the list is, from its top down.
fn slots(inbox: &InboxView) -> Vec<Slot<'_>> {
    let groups = inbox.groups.iter().flat_map(|group| {
        let lines = group.lines.iter().map(|line| match line {
            LineView::Heading(heading) => What::Heading(heading),
            LineView::Tile(tile) => What::Tile(tile),
        });
        let not_adopted = group.not_adopted.as_ref();
        let not_adopted = not_adopted.map(|line| What::NotAdopted(&group.id, line));
        lines.chain(not_adopted)
    });
    let left_out = inbox.left_out.map(What::LeftOut);
    let mut top = 0.;
    let mut before = None;
    groups
        .chain(left_out)
        .map(|what| {
            let slot = Slot {
                top,
                above: what.room_after(before),
                height: what.height(),
                what,
            };
            top += slot.above + slot.height;
            before = Some(what);
            slot
        })
        .collect()
}

/// How high the whole list is.
fn height(slots: &[Slot<'_>]) -> f32 {
    slots
        .last()
        .map_or(0., |slot| slot.top + slot.above + slot.height + ROOM)
}

/// The slots that show something between `from` and `to`.
fn in_sight<'a>(slots: &'a [Slot<'a>], from: f32, to: f32) -> &'a [Slot<'a>] {
    let first = slots.partition_point(|slot| slot.top + slot.above + slot.height < from);
    let end = slots.partition_point(|slot| slot.top < to);
    &slots[first..end.max(first)]
}

/// Scrolls `scroll` as little as it takes to have the line in sight that the keys are at: a heading, or the selected
/// tile.
pub(super) fn show_the_selected(scroll: &ScrollHandle, inbox: &InboxView) {
    let slots = slots(inbox);
    if let Some(slot) = slot_of_the_keys(&slots) {
        bring_in_sight(scroll, slot);
    }
}

/// The line that the keys are at.
fn slot_of_the_keys<'a, 'v>(slots: &'a [Slot<'v>]) -> Option<&'a Slot<'v>> {
    let heading = slots
        .iter()
        .find(|slot| matches!(slot.what, What::Heading(heading) if heading.selected));
    heading.or_else(|| {
        slots.iter().find(|slot| match slot.what {
            What::Tile(tile) => tile.selected,
            What::LeftOut(left_out) => left_out.selected,
            What::Heading(_) | What::NotAdopted(..) => false,
        })
    })
}

/// What was listed, and where the keys were, before a command.
#[derive(Debug, Clone, PartialEq)]
pub struct BeforeACommand {
    keys: Option<KeysAt>,
    listed: ListedBy,
    headings: Vec<Foldable>,
    in_sight: InSight,
}

/// The line that the keys are at, a tile by the row it is at.
#[derive(Debug, Clone, PartialEq)]
enum KeysAt {
    Heading(HeadingId),
    Row(RowId),
    LeftOut,
}

/// What decides which tiles the list has.
#[derive(Debug, Clone, PartialEq)]
struct ListedBy {
    query: String,
    filter: Filter,
    show: Show,
    changed_in: ChangedIn,
}

/// A heading that can be folded.
#[derive(Debug, Clone, PartialEq)]
struct Foldable {
    heading: HeadingId,
    folding: Folding,
    place: Place,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    InSight,
    OutOfSight,
}

/// How the list is scrolled after a command.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Scrolling {
    /// To the line that the keys are at.
    ToTheKeys,
    /// Not at all: a heading was folded, and what is above it did not move.
    Stays,
    /// As far as it takes to keep what was in sight where it was.
    KeepsInSight,
}

impl BeforeACommand {
    pub(super) fn of(scroll: &ScrollHandle, inbox: &InboxView) -> Self {
        let room = f32::from(scroll.bounds().size.height);
        Self::seen(inbox, -f32::from(scroll.offset().y), room)
    }

    fn seen(inbox: &InboxView, scrolled: f32, room: f32) -> Self {
        let slots = slots(inbox);
        let foldable = |slot: &Slot<'_>| {
            let What::Heading(heading) = slot.what else {
                return None;
            };
            let top = slot.top + slot.above;
            let is_in_sight = top < scrolled + room && top + slot.height > scrolled;
            Some(Foldable {
                heading: heading.id.clone(),
                folding: heading.folding?,
                place: match is_in_sight {
                    true => Place::InSight,
                    false => Place::OutOfSight,
                },
            })
        };
        Self {
            keys: keys_at(&slots),
            listed: listed_by(inbox),
            headings: slots.iter().filter_map(foldable).collect(),
            in_sight: seen(inbox, scrolled, room),
        }
    }

    /// How the list is scrolled now that it is `inbox`.
    fn scrolling(&self, inbox: &InboxView) -> Scrolling {
        if self.listed != listed_by(inbox) {
            return Scrolling::ToTheKeys;
        }
        let headings = inbox.groups.iter().flat_map(|group| group.headings());
        let folding: BTreeMap<&HeadingId, Option<Folding>> =
            headings.map(|it| (&it.id, it.folding)).collect();
        let is_folded = |it: &&Foldable| {
            let now = folding.get(&it.heading).copied().flatten();
            now.is_some_and(|now| now != it.folding)
        };
        match self.headings.iter().find(is_folded).map(|it| it.place) {
            Some(Place::InSight) => Scrolling::Stays,
            Some(Place::OutOfSight) => Scrolling::ToTheKeys,
            None if self.keys != keys_at(&slots(inbox)) => Scrolling::ToTheKeys,
            None => Scrolling::KeepsInSight,
        }
    }
}

fn keys_at(slots: &[Slot<'_>]) -> Option<KeysAt> {
    match slot_of_the_keys(slots)?.what {
        What::Heading(heading) => Some(KeysAt::Heading(heading.id.clone())),
        What::Tile(tile) => {
            let opened = tile.lines.iter().find(|line| line.opened);
            Some(KeysAt::Row(
                opened.map_or(&tile.id, |line| &line.id).clone(),
            ))
        }
        What::LeftOut(_) => Some(KeysAt::LeftOut),
        What::NotAdopted(..) => None,
    }
}

fn listed_by(inbox: &InboxView) -> ListedBy {
    let query = inbox.search.as_ref().map(|search| search.query.clone());
    ListedBy {
        query: query.unwrap_or_default(),
        filter: inbox.filter,
        show: inbox.display.show,
        changed_in: inbox.display.changed_in,
    }
}

/// Scrolls `scroll` as the command asks for that made the list `inbox`.
pub(super) fn scroll_after(scroll: &ScrollHandle, before: &BeforeACommand, inbox: &InboxView) {
    match before.scrolling(inbox) {
        Scrolling::ToTheKeys => show_the_selected(scroll, inbox),
        Scrolling::Stays => {}
        Scrolling::KeepsInSight => keep_in_sight(scroll, &before.in_sight, inbox),
    }
}

fn bring_in_sight(scroll: &ScrollHandle, slot: &Slot<'_>) {
    let room = f32::from(scroll.bounds().size.height);
    if room <= 0. {
        return;
    }
    let offset = scroll.offset();
    // The first tile of the list brings its heading with it.
    let top = if slot.top <= HEADING_HEIGHT {
        0.
    } else {
        slot.top
    };
    let bottom = slot.top + slot.above + slot.height + ROOM;
    let scrolled = (-f32::from(offset.y)).max(bottom - room).min(top);
    scroll.set_offset(point(offset.x, px(-scrolled)));
}

/// What was in sight of the list before it changed.
#[derive(Debug, Clone, PartialEq)]
pub struct InSight {
    /// Every tile of the list, in its order.
    order: Vec<RowId>,
    tiles: Vec<(RowId, f32)>,
}

impl InSight {
    /// The tiles in sight, each with how far its top is below the top of the list as it is seen, the first one first.
    /// There is none before the list was drawn.
    pub fn tiles(&self) -> &[(RowId, f32)] {
        &self.tiles
    }
}

/// What is in sight of `inbox`.
pub(super) fn what_is_in_sight(scroll: &ScrollHandle, inbox: &InboxView) -> InSight {
    let room = f32::from(scroll.bounds().size.height);
    seen(inbox, -f32::from(scroll.offset().y), room)
}

/// Scrolls `scroll` so that a tile that was in sight is where it was, now that the list is `inbox`: the first of those
/// that moved up past the fewest others. At the top of the list it stays at the top, so what comes there is seen.
pub(super) fn keep_in_sight(scroll: &ScrollHandle, before: &InSight, inbox: &InboxView) {
    let scrolled = -f32::from(scroll.offset().y);
    let room = f32::from(scroll.bounds().size.height);
    if let Some(scrolled) = scrolled_to_keep(before, scrolled, inbox, room) {
        scroll.set_offset(point(scroll.offset().x, px(-scrolled)));
    }
}

fn seen(inbox: &InboxView, scrolled: f32, room: f32) -> InSight {
    let slots = slots(inbox);
    let in_sight = match room > 0. {
        true => in_sight(&slots, scrolled, scrolled + room),
        false => &[],
    };
    InSight {
        order: tiles_of(&slots).map(|(id, _)| id.clone()).collect(),
        tiles: tiles_of(in_sight)
            .map(|(id, top)| (id.clone(), top - scrolled))
            .collect(),
    }
}

/// The tiles of `slots`, each with where its top is in the list.
fn tiles_of<'a>(slots: &'a [Slot<'a>]) -> impl Iterator<Item = (&'a RowId, f32)> {
    slots.iter().filter_map(|slot| match slot.what {
        What::Tile(tile) => Some((&tile.id, slot.top + slot.above)),
        _ => None,
    })
}

/// How far the list is scrolled when it is `inbox` and the first tile in sight that did not move up stays where it
/// was, as far as the ends of the list allow. None at the top of the list, and when no tile in sight is there any more.
fn scrolled_to_keep(before: &InSight, scrolled: f32, inbox: &InboxView, room: f32) -> Option<f32> {
    if scrolled <= 0. || before.tiles.is_empty() {
        return None;
    }
    let slots = slots(inbox);
    let after: Vec<(&RowId, f32)> = tiles_of(&slots).collect();
    let place_of: HashMap<&RowId, usize> = after.iter().map(|(id, _)| *id).zip(0..).collect();
    let still_there = before.tiles.iter().filter_map(|(id, below)| {
        let passed = passed(id, &before.order, &place_of)?;
        Some((passed, after[place_of[id]].1 - below))
    });
    // The first of those that passed as few.
    let (_, scrolled) = still_there.min_by_key(|(passed, _)| *passed)?;
    Some(scrolled.min(height(&slots) - room).max(0.))
}

/// How many tiles were above `id` in the order of `before` and are below it now, or none when it is gone itself.
///
/// A tile, or its whole group, moves up when something happens in it, and passes the ones that were above it. The ones
/// that it passes did not move by themselves.
fn passed(id: &RowId, before: &[RowId], place_of: &HashMap<&RowId, usize>) -> Option<usize> {
    let place = place_of.get(id)?;
    let above = before.iter().take_while(|other| *other != id);
    let places = above.filter_map(|other| place_of.get(other));
    Some(places.filter(|other| *other > place).count())
}

/// The list, of which only what is in sight is drawn.
pub(super) fn tiles(
    scroll: &ScrollHandle,
    inbox: &InboxView,
    around: Around<'_>,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let slots = slots(inbox);
    let height = height(&slots);
    let room = f32::from(scroll.bounds().size.height);
    // The list may have become shorter than it was scrolled.
    let from = (-f32::from(scroll.offset().y)).min((height - room).max(0.));
    let to = from + room.max(DRAWN_AT_LEAST);
    let in_sight = in_sight(&slots, from, to);
    let mut headings = inbox.groups.iter().flat_map(|group| group.headings());
    let keys = match around.keys {
        Area::Main => Keys::InTheMainArea,
        Area::List if headings.any(|heading| heading.selected) => Keys::AtAHeading,
        Area::List => Keys::AtTheTile,
    };
    let drawing = Drawing {
        keys,
        now: around.clock.now,
        theme,
        run,
    };
    div()
        .id("rows")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .child(
            div()
                .relative()
                .w_full()
                .h(px(height))
                .children(in_sight.iter().map(|slot| {
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(slot.top))
                        .h(px(slot.above + slot.height))
                        .child(drawn(slot, drawing))
                })),
        )
}

/// Where the keys are, which the selected tile shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keys {
    AtTheTile,
    /// The tile stays selected, and the heading has the accent.
    AtAHeading,
    /// It stays selected, and nothing in the list has the accent.
    InTheMainArea,
}

/// What every line is drawn with.
#[derive(Clone, Copy)]
struct Drawing<'a> {
    keys: Keys,
    now: Timestamp,
    theme: &'a Theme,
    run: &'a Run,
}

fn drawn(slot: &Slot<'_>, drawing: Drawing<'_>) -> AnyElement {
    let Drawing { theme, run, .. } = drawing;
    let whole = div().size_full().relative().pt(px(slot.above));
    match slot.what {
        What::Heading(heading) => whole
            .px(px(ROOM - AROUND_A_HEADING))
            .child(self::heading(heading, drawing.keys, theme, run))
            .into_any_element(),
        What::LeftOut(left_out) => whole
            .child(last_line(left_out, theme, run))
            .into_any_element(),
        What::NotAdopted(group, line) => whole
            .pl(px(ROOM + 10.))
            .pr(px(ROOM))
            .child(not_adopted(group, line, theme, run))
            .into_any_element(),
        What::Tile(tile) => {
            let own = if tile.hangs.is_some() {
                UNDER_INDENT
            } else {
                0.
            };
            whole
                .children(
                    tile.hangs
                        .into_iter()
                        .flat_map(|hangs| connector(hangs, ROOM + UNDER_LINE, slot, theme)),
                )
                .pl(px(ROOM + own))
                .pr(px(ROOM))
                .child(self::tile(tile, drawing))
                .into_any_element()
        }
    }
}

/// The line that comes down at `left` from the first tile of an item, and turns to the tile of `slot`.
fn connector(hangs: Hangs, left: f32, slot: &Slot<'_>, theme: &Theme) -> Vec<Div> {
    let elbow = slot.above + AROUND + LINE / 2.;
    let turn = div()
        .absolute()
        .top_0()
        .left(px(left))
        .w(px(UNDER_INDENT - UNDER_LINE))
        .h(px(elbow))
        .border_l_1()
        .border_b_1()
        .border_color(theme.faint)
        .rounded_bl(px(5.));
    let on = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(left))
        .w(px(1.))
        .bg(theme.faint);
    match hangs {
        Hangs::Last => vec![turn],
        Hangs::Between => vec![on, turn],
    }
}

/// How far a heading reaches out beside the tiles, so that what it says starts where they do.
const AROUND_A_HEADING: f32 = 4.;

/// A heading: its path with the last name bright, and a chevron that collapses it or expands it. While it is collapsed
/// it says how many workspaces are under it, with a dot when one of them needs me. A click on it selects it.
fn heading(heading: &HeadingView, keys: Keys, theme: &Theme, run: &Run) -> Stateful<Div> {
    let id = heading.id.clone();
    let name = format!("{}:{}", id.group, id.path.join("/"));
    let is_collapsed = heading.folding.is_some_and(Folding::is_collapsed);
    let ring = match keys {
        Keys::InTheMainArea => theme.line_2,
        Keys::AtAHeading | Keys::AtTheTile => theme.accent.opacity(0.6),
    };
    div()
        .id(SharedString::from(format!("heading:{name}")))
        .h(px(HEADING_HEIGHT))
        .flex()
        .items_center()
        .px(px(5.))
        .rounded(px(8.))
        .border_1()
        .border_color(gpui::transparent_black())
        .cursor_pointer()
        .when(heading.selected, |this| {
            this.bg(theme.panel_2).border_color(ring)
        })
        .on_click({
            let run = Rc::clone(run);
            let heading = id.clone();
            move |_, window, cx| {
                let heading = heading.clone();
                run(InboxCommand::SelectHeading { heading }, window, cx);
            }
        })
        .children(
            heading
                .mark
                .map(|letter| letter_mark(letter.to_string(), theme).mr(px(8.))),
        )
        .child(path(&heading.path, theme))
        .children(
            heading
                .folding
                .map(|folding| chevron(folding, name.clone(), id.clone(), theme, run)),
        )
        .children((is_collapsed && heading.count > 0).then(|| {
            div()
                .flex_none()
                .mr(px(8.))
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(heading.count.to_string())
        }))
        .children(heading.dot.map(|_| unread_dot(theme)))
        .children(
            heading
                .starts_work
                .then(|| start_work_under(name, id, theme, run)),
        )
}

/// The "+" of a heading.
fn start_work_under(name: String, heading: HeadingId, theme: &Theme, run: &Run) -> Stateful<Div> {
    let command = InboxCommand::StartWorkUnder { heading };
    plus(format!("start:{name}"), command, theme, run).ml_auto()
}

/// A "+", which runs `command` when it is clicked and nothing else.
pub(super) fn plus(id: String, command: InboxCommand, theme: &Theme, run: &Run) -> Stateful<Div> {
    let lit = theme.raised;
    let run = Rc::clone(run);
    div()
        .id(SharedString::from(id))
        .size(px(24.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .cursor_pointer()
        .hover(move |style| style.bg(lit))
        .child(Icon::Plus.in_colour(theme.muted))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            run(command.clone(), window, cx);
        })
}

/// The names of a path on one line, the last one bright, each cut where there is no room for it.
fn path(names: &[String], theme: &Theme) -> Div {
    let named = parts_of(names).into_iter().map(|part| {
        let name = div()
            .flex_shrink(part.gives_way)
            .min_w(px(part.at_least))
            .truncate()
            .child(part.name);
        if part.is_last {
            name.font_weight(FontWeight::SEMIBOLD)
        } else {
            name.text_color(theme.muted)
        }
    });
    let slash = || div().flex_none().text_color(theme.muted).child("/");
    let line = named.enumerate().flat_map(|(at, name)| {
        let before = (at > 0).then(slash);
        before.into_iter().chain([name])
    });
    div().min_w_0().flex().whitespace_nowrap().children(line)
}

/// A part of the path of a heading: its first name, its last one, or all between them.
#[derive(Debug, PartialEq)]
struct PathPart {
    name: String,
    is_last: bool,
    /// How much of what there is no room for it gives up, next to the others.
    gives_way: f32,
    /// The width it keeps.
    at_least: f32,
}

/// The parts of the path `names`. What is in the middle is cut first, then the first name, and the last one when
/// nothing else is left to cut.
fn parts_of(names: &[String]) -> Vec<PathPart> {
    let part = |names: &[String], gives_way, at_least| PathPart {
        name: names.join("/"),
        is_last: false,
        gives_way,
        at_least,
    };
    let Some((last, before)) = names.split_last() else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    if !before.is_empty() {
        let (first, middle) = before.split_at(1);
        // The root of a path has no name, and is the slash after it.
        let kept = if first[0].is_empty() { 0. } else { 12. };
        parts.push(part(first, 1e4, kept));
        if !middle.is_empty() {
            parts.push(part(middle, 1e8, 12.));
        }
    }
    parts.push(PathPart {
        is_last: true,
        ..part(std::slice::from_ref(last), 1., 0.)
    });
    parts
}

/// The chevron of the heading `name`.
fn chevron(
    folding: Folding,
    name: String,
    heading: HeadingId,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let icon = match folding {
        Folding::Expanded => Icon::ChevronDown,
        Folding::Collapsed => Icon::Chevron,
    };
    let lit = theme.raised;
    let run = Rc::clone(run);
    div()
        .id(SharedString::from(format!("fold:{name}")))
        .size(px(24.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .hover(move |style| style.bg(lit))
        .child(icon.in_colour(theme.faint).size(px(12.)))
        .on_click(move |_, window, cx| {
            // The heading takes a click as one on itself.
            cx.stop_propagation();
            let heading = heading.clone();
            run(InboxCommand::ToggleHeading { heading }, window, cx);
        })
}

/// The line that the worktrees of `group` are behind that are not adopted. A click on it opens the palette on them.
fn not_adopted(group: &str, line: &NotAdoptedView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let bright = theme.text;
    let run = Rc::clone(run);
    let command = InboxCommand::OpenNotAdopted {
        group: group.to_owned(),
    };
    div()
        .id(SharedString::from(format!("not-adopted:{group}")))
        .h(px(HEADING_HEIGHT))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.5))
        .text_color(theme.faint)
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        // The keys stay where they are, so the palette can give them back.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| run(command.clone(), window, cx))
        .child(div().min_w_0().truncate().child(words::not_adopted(line)))
        .child(Icon::ChevronDown.in_colour(theme.muted))
        .children(line.dot.map(|_| unread_dot(theme)))
        .children(line.by_key.then(|| kbd("U", theme).ml_auto()))
}

pub(super) fn unread_dot(theme: &Theme) -> Div {
    round(6., theme.accent)
}

/// A dot that is `size` wide.
fn round(size: f32, colour: Hsla) -> Div {
    div().size(px(size)).flex_none().rounded_full().bg(colour)
}

/// The first column of a line: an icon, or its room.
fn slot_of(icon: Option<AnyElement>) -> Div {
    div()
        .w(px(14.))
        .flex_none()
        .flex()
        .justify_center()
        .children(icon)
}

/// How long the ring of a workspace that works takes to turn around.
const TURN: Duration = Duration::from_millis(1400);

/// The sign of a workspace.
pub(super) fn sign_icon(sign: Sign, theme: &Theme) -> AnyElement {
    match sign {
        Sign::Works => {
            let ring = Icon::Works.in_colour(theme.orange).size(px(11.));
            turning(ring, TURN).into_any_element()
        }
        Sign::Waits => div()
            .size(px(12.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border(px(1.5))
            .border_color(theme.blue)
            .child(round(5., theme.blue))
            .into_any_element(),
        Sign::Blocked | Sign::Failed => div()
            .relative()
            .size(px(9.))
            .flex_none()
            .child(
                round(15., theme.red_soft)
                    .absolute()
                    .top(px(-3.))
                    .left(px(-3.)),
            )
            .child(round(9., theme.red).absolute().inset_0())
            .into_any_element(),
        Sign::Done => Icon::Check.in_colour(theme.green).into_any_element(),
    }
}

/// One line of a tile, after its first column.
pub(super) fn line(icon: Option<AnyElement>, theme: &Theme) -> Div {
    div()
        .h(px(LINE))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(7.))
        .min_w_0()
        .whitespace_nowrap()
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .child(slot_of(icon))
}

fn tile(tile: &TileView, drawing: Drawing<'_>) -> Stateful<Div> {
    let Drawing {
        keys,
        now,
        theme,
        run,
    } = drawing;
    let is_here = tile.kind.is_here();
    let name = tile.id.clone();
    let run_here = Rc::clone(run);
    let changes: Vec<AnyElement> = match tile.kind {
        TileKind::NoWorkspace => vec![no_workspace(tile, theme).into_any_element()],
        TileKind::Workspace | TileKind::NotAdopted | TileKind::Adopting => tile
            .lines
            .iter()
            .map(|line| change_line(line, tile, theme, run))
            .collect(),
    };
    div()
        .id(SharedString::from(format!("tile:{}", tile.id)))
        .h(px(height_of(tile)))
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(BETWEEN_LINES))
        .px(px(10.))
        .py(px(AROUND - 1.))
        .rounded(px(8.))
        .border_1()
        .cursor_pointer()
        .map(|this| match (tile.selected, is_here) {
            (true, _) => this.bg(theme.select).border_color(match keys {
                Keys::AtTheTile => theme.accent,
                Keys::AtAHeading | Keys::InTheMainArea => theme.line_2,
            }),
            (false, true) => this.bg(theme.panel_2).border_color(theme.line_2),
            (false, false) => this.border_color(theme.line_2),
        })
        .when(!tile.selected, |this| {
            let hover = theme.hover;
            this.hover(move |style| style.bg(hover))
        })
        .on_click(move |_, window, cx| {
            run_here(InboxCommand::SelectRow { row: name.clone() }, window, cx)
        })
        .child(first_line(tile, theme))
        .children(changes)
        .children(tile.branch.as_ref().map(|branch| {
            line(None, theme).child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(theme.mono.clone())
                    .text_size(theme.fine_size)
                    .child(branch.clone()),
            )
        }))
        .children(
            tile.sessions
                .iter()
                .map(|session| session_line(session, tile, now, theme, run)),
        )
}

/// What a tile is called, how it came to be where it is, and what is new in it.
fn first_line(tile: &TileView, theme: &Theme) -> Div {
    let quiet = |text: String| {
        div()
            .flex_none()
            .text_size(theme.fine_size)
            .text_color(theme.faint)
            .child(text)
    };
    let (colour, weight) = match tile.dot {
        Some(_) => (theme.text, FontWeight::SEMIBOLD),
        None => (theme.text_2, FontWeight::MEDIUM),
    };
    let icon = match tile.sign {
        Some(sign) => {
            let says = words::sign(sign);
            let icon = div()
                .id(SharedString::from(format!("sign:{}", tile.id)))
                .tooltip(move |window, cx| Tooltip::new(says).build(window, cx))
                .child(sign_icon(sign, theme));
            Some(icon.into_any_element())
        }
        None => row_icon(tile.icon, theme).map(IntoElement::into_any_element),
    };
    line(icon, theme)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(theme.text_size)
                .text_color(colour)
                .font_weight(weight)
                .child(tile.title.clone()),
        )
        .children(
            tile.under
                .as_ref()
                .filter(|_| tile.kind.is_here())
                .map(|under| self::under(under, theme)),
        )
        .child(div().flex_1())
        .children(tile.badges.iter().map(|badge| quiet(badge.clone())))
        .children(match tile.kind {
            TileKind::NotAdopted => Some(quiet("not adopted".to_owned())),
            TileKind::Adopting => Some(quiet("adopting…".to_owned())),
            TileKind::Workspace | TileKind::NoWorkspace => None,
        })
        .children(tile.outside.then(|| quiet("older".to_owned())))
        .children((tile.answered > 0).then(|| answered(tile.answered, theme)))
        .children(tile.dot.map(|dot| new(dot, theme)))
}

/// How many stamps an agent answered. It has no dot, as it makes nothing unread.
fn answered(count: u32, theme: &Theme) -> Div {
    div()
        .debug_selector(|| "answered".to_owned())
        .flex_none()
        .text_color(theme.accent_text)
        .child(words::answered(count))
}

fn new(dot: Dot, theme: &Theme) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_color(theme.accent_text)
        .child(unread_dot(theme))
        .children(dot.new.map(words::new_commits))
}

fn under(under: &UnderView, theme: &Theme) -> Div {
    let icon = match under.how {
        Under::StackedOn | Under::Below => Icon::Stack,
        Under::StartedFrom => Icon::Session,
    };
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(div().flex_none().child(icon.in_colour(theme.muted)))
        .child(div().min_w_0().truncate().child(words::under(under)))
}

/// The second line of a tile that no workspace has, with its pull request when it has one. Its title is long, so how it
/// came to be where it is, is said here.
fn no_workspace(tile: &TileView, theme: &Theme) -> Div {
    let change = tile.lines.first();
    line(None, theme)
        .children(
            change
                .and_then(|change| change.number.as_deref())
                .map(number),
        )
        .child(div().flex_none().child("no workspace"))
        .children(tile.under.as_ref().map(|under| self::under(under, theme)))
        .child(div().flex_1())
        .children(
            change
                .and_then(|change| change.checks)
                .map(|it| checks(it, theme)),
        )
}

fn number(number: &str) -> Div {
    div().flex_none().child(number.to_owned())
}

fn checks(mark: ChecksMark, theme: &Theme) -> Svg {
    let colour = match mark {
        ChecksMark::Passed => theme.green,
        ChecksMark::Running => theme.yellow,
        ChecksMark::Failed => theme.red,
        ChecksMark::NoChecks => theme.faint,
    };
    checks_icon(mark, colour)
}

/// The line of one repository of `tile`. With several, a click on it selects the tile at that one.
fn change_line(change: &ChangeLine, tile: &TileView, theme: &Theme, run: &Run) -> AnyElement {
    let is_one_of_several = tile.lines.len() > 1;
    let is_quiet = is_one_of_several && !change.unread;
    let icon = row_icon(change.icon, theme).map(IntoElement::into_any_element);
    let drawn = line(icon, theme)
        .children(change.number.as_deref().map(number))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(if is_quiet { theme.muted } else { theme.text_2 })
                .child(change.title.clone()),
        )
        .children((is_one_of_several && change.unread).then(|| unread_dot(theme)))
        .children(change.checks.map(|mark| checks(mark, theme)));
    if !is_one_of_several {
        return drawn.into_any_element();
    }
    let run = Rc::clone(run);
    let row = change.id.clone();
    let lit = theme.line_2;
    drawn
        .id(SharedString::from(format!("line:{}", change.id)))
        .mx(px(-5.))
        .px(px(5.))
        .rounded(px(4.))
        .when(change.opened, |line| line.bg(lit))
        .hover(move |style| style.bg(lit))
        .on_click(move |_, window, cx| {
            // The tile takes a click as one on itself.
            cx.stop_propagation();
            run(InboxCommand::SelectRow { row: row.clone() }, window, cx);
        })
        .into_any_element()
}

/// The colour of the word that says how a session stands.
pub(super) fn colour_of(tone: Tone, theme: &Theme) -> Hsla {
    match tone {
        Tone::Sign(Sign::Blocked | Sign::Failed) | Tone::Lost => theme.red,
        Tone::Sign(Sign::Waits) => theme.blue,
        Tone::Sign(Sign::Done) => theme.green,
        Tone::Sign(Sign::Works) => theme.orange,
        Tone::Quiet => theme.muted,
    }
}

/// A session of `tile`: its name, what it is about, how it stands, and since when. A click on it goes to it.
fn session_line(
    session: &TileSession,
    tile: &TileView,
    now: Timestamp,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let quiet = |text: String| div().flex_none().child(text);
    let colour = |tone| colour_of(tone, theme);
    let run = Rc::clone(run);
    let goes = InboxCommand::GoToSession {
        row: tile.id.clone(),
        session: session.id.clone(),
    };
    let opens = Rc::clone(&run);
    let (row, id) = (tile.id.clone(), session.id.clone());
    let menu_at = move |at| InboxCommand::OpenSessionMenu {
        row: row.clone(),
        session: id.clone(),
        at,
    };
    let lit = theme.line_2;
    let says = session.stands.and_then(|it| Some((it.says?, it.tone)));
    let since = session.stands.and_then(|it| it.since);
    let icon = Icon::Session.in_colour(theme.muted).into_any_element();
    let has_a_long_name = session.name.chars().count() > NEVER_CUT;
    let name = div()
        .text_color(theme.text_2)
        .debug_selector(|| format!("name:{}", session.id))
        .child(session.name.clone());
    let name = match has_a_long_name {
        true => name.max_w(px(LONGEST_SESSION)).min_w(px(ABOUT)).truncate(),
        false => name.flex_none(),
    };
    let about = session.about.clone().map(|about| {
        div()
            .flex_1()
            .min_w(px(ABOUT))
            .truncate()
            .debug_selector(|| format!("about:{}", session.id))
            .child(about)
    });
    let says = says.map(|(word, tone)| {
        let word = div()
            .text_color(colour(tone))
            .debug_selector(|| format!("says:{}", session.id))
            .child(word);
        // A long name gives way before it, and a short one has nothing to give.
        match has_a_long_name {
            true => word.flex_none(),
            false => word.min_w_0().truncate(),
        }
    });
    line(Some(icon), theme)
        .child(name)
        .child(
            // With no room for a few letters, what it is about goes to a line below the empty one, which nobody sees.
            div()
                .flex_1()
                .min_w(px(if has_a_long_name && about.is_some() {
                    ABOUT
                } else {
                    0.
                }))
                .h(px(LINE))
                .line_height(px(LINE))
                .flex()
                .flex_wrap()
                .content_start()
                .overflow_hidden()
                .child(div().flex_none().w(px(0.)).h(px(LINE)))
                .children(about),
        )
        .children(says)
        .children(since.map(|since| {
            quiet(words::age(since, now)).debug_selector(|| format!("age:{}", session.id))
        }))
        .debug_selector(|| format!("session:{}", session.id))
        .id(SharedString::from(format!("session:{}", session.id)))
        .mx(px(-5.))
        .px(px(5.))
        .rounded(px(4.))
        .hover(move |style| style.bg(lit))
        .on_click(move |_, window, cx| {
            // The tile takes a click as one on itself.
            cx.stop_propagation();
            run(goes.clone(), window, cx);
        })
        .on_mouse_down(MouseButton::Right, move |press, window, cx| {
            // The keys stay where they are until the state moves them.
            window.prevent_default();
            cx.stop_propagation();
            let at = MenuAt::Pointer {
                x: f32::from(press.position.x) as i32,
                y: f32::from(press.position.y) as i32,
            };
            opens(menu_at(at), window, cx);
        })
}

/// How wide the name of a session may be, so that a long one leaves room for what is said of it.
const LONGEST_SESSION: f32 = 170.;

/// A name of up to so many letters is never cut: in a narrow list what the session is about gives way to it, and then the
/// word for how it stands.
const NEVER_CUT: usize = 12;

/// The least room that a long name and what a session is about have next to each other: a few letters say more than a dot.
const ABOUT: f32 = 48.;

#[cfg(test)]
mod tests {
    use komrade_hq_shell::Timestamp;

    use super::*;
    use crate::{InboxInput, InboxState, fixtures};

    fn over_the_fixtures() -> InboxState {
        let now: Timestamp = "2026-12-01T09:00:00Z".parse().unwrap();
        let mut inbox = InboxState::new();
        inbox.handle(InboxInput::Review(fixtures::snapshot_at(now)), now);
        inbox
    }

    #[test]
    fn each_slot_starts_where_the_one_above_it_ends() {
        let inbox = over_the_fixtures();
        let slots = slots(inbox.view());

        assert!(slots.len() > 10);
        for pair in slots.windows(2) {
            let end = pair[0].top + pair[0].above + pair[0].height;
            assert!((pair[1].top - end).abs() < 0.01);
        }
    }

    #[test]
    fn a_heading_that_i_select_is_the_line_in_sight_and_the_selected_tile_is_not() {
        let mut inbox = over_the_fixtures();
        let at_the_keys = |inbox: &InboxState| -> Option<HeadingId> {
            let slots = slots(inbox.view());
            match slot_of_the_keys(&slots).expect("a line").what {
                What::Heading(heading) => Some(heading.id.clone()),
                _ => None,
            }
        };
        assert_eq!(at_the_keys(&inbox), None);

        let headings = inbox.view().groups.iter().flat_map(|it| it.headings());
        let heading = headings.last().expect("a heading").id.clone();
        let select = InboxCommand::SelectHeading {
            heading: heading.clone(),
        };
        inbox.handle(InboxInput::Command(select), fixtures::as_of());

        assert_eq!(at_the_keys(&inbox), Some(heading));
    }

    /// How the list is scrolled when `inbox`, scrolled by `scrolled`, runs `command`.
    fn scrolling_after(inbox: &mut InboxState, scrolled: f32, command: InboxCommand) -> Scrolling {
        let before = BeforeACommand::seen(inbox.view(), scrolled, ROOM_OF_THE_LIST);
        inbox.handle(InboxInput::Command(command), fixtures::as_of());
        before.scrolling(inbox.view())
    }

    #[test]
    fn a_heading_that_i_fold_stays_where_it_is_and_the_list_goes_to_what_a_key_selects() {
        let mut inbox = over_the_fixtures();
        let whole = height(&slots(inbox.view()));
        let headings = inbox.view().groups.iter().flat_map(|it| it.headings());
        let foldable = headings.filter(|heading| heading.folding.is_some());
        let heading = foldable.last().expect("a heading").id.clone();
        let slots = slots(inbox.view());
        let is_it = |slot: &&Slot<'_>| matches!(slot.what, What::Heading(it) if it.id == heading);
        let top = slots.iter().find(is_it).expect("it is drawn").top;
        assert!(top > ROOM_OF_THE_LIST && top < whole);
        let scrolled = top - 100.;

        let fold = || InboxCommand::ToggleHeading {
            heading: heading.clone(),
        };
        for _ in [Folding::Collapsed, Folding::Expanded] {
            let after = scrolling_after(&mut inbox, scrolled, fold());
            assert_eq!(after, Scrolling::Stays);
        }

        let after = scrolling_after(&mut inbox, scrolled, InboxCommand::OpenNotAdoptedHere);
        assert_eq!(after, Scrolling::KeepsInSight, "nothing was selected");
        let after = scrolling_after(&mut inbox, scrolled, InboxCommand::NextRow);
        assert_eq!(after, Scrolling::ToTheKeys);
        let select = InboxCommand::SelectHeading {
            heading: heading.clone(),
        };
        let after = scrolling_after(&mut inbox, scrolled, select);
        assert_eq!(after, Scrolling::ToTheKeys);
        let after = scrolling_after(&mut inbox, 0., InboxCommand::ToggleSelectedHeading);
        assert_eq!(after, Scrolling::ToTheKeys, "a key folds one out of sight");
        let filter = Filter::Inbox;
        let after = scrolling_after(&mut inbox, scrolled, InboxCommand::Show { filter });
        assert_eq!(after, Scrolling::ToTheKeys, "the list is another one");
    }

    #[test]
    fn folding_the_heading_over_the_selected_tile_moves_nothing_either() {
        let mut inbox = over_the_fixtures();
        let first = inbox.view().groups[0].headings().next();
        let heading = first.expect("a heading").id.clone();
        let fold = InboxCommand::ToggleHeading { heading };

        for _ in [Folding::Collapsed, Folding::Expanded] {
            let after = scrolling_after(&mut inbox, 0., fold.clone());
            assert_eq!(after, Scrolling::Stays);
        }
    }

    #[test]
    fn the_last_name_of_a_path_is_the_last_one_to_be_cut() {
        let parts = |path: &str| {
            let names: Vec<String> = path.split('/').map(str::to_owned).collect();
            parts_of(&names)
        };
        let of_a_folder = parts("platform/releases/0.19/fixes");
        let names: Vec<&str> = of_a_folder.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["platform", "releases/0.19", "fixes"]);
        let [first, middle, last] = &of_a_folder[..] else {
            panic!("three parts: {of_a_folder:?}");
        };
        assert!(middle.gives_way > 1000. * first.gives_way);
        assert!(first.gives_way > 1000. * last.gives_way);
        assert!(
            last.gives_way > 0.,
            "a long one leaves room for the chevron"
        );
        assert!(last.is_last && !first.is_last && !middle.is_last);

        let alone = parts("platform");
        assert_eq!(alone.len(), 1);
        assert!(alone[0].is_last);
        let below_the_root = parts("/work");
        let names: Vec<&str> = below_the_root.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["", "work"], "the slash is drawn between them");
    }

    #[test]
    fn only_what_is_in_sight_is_drawn() {
        let inbox = over_the_fixtures();
        let slots = slots(inbox.view());
        let (from, to) = (300., 500.);

        let drawn = in_sight(&slots, from, to);
        assert!(!drawn.is_empty() && drawn.len() < slots.len());
        assert!(drawn[0].top <= from);
        let last = &drawn[drawn.len() - 1];
        assert!(last.top + last.above + last.height >= to);
        assert!(in_sight(&slots, height(&slots) + 1., height(&slots) + 2.).is_empty());
    }

    const SCROLLED: f32 = 300.;
    const ROOM_OF_THE_LIST: f32 = 400.;

    fn tiles_seen(inbox: &InboxView, scrolled: f32) -> Vec<(RowId, f32)> {
        seen(inbox, scrolled, ROOM_OF_THE_LIST).tiles
    }

    /// Asserts that `tile` is where it was once the list, scrolled by [`SCROLLED`] before, is `after`.
    fn assert_stays(before: &InboxView, after: &InboxView, tile: &(RowId, f32)) {
        let in_sight = seen(before, SCROLLED, ROOM_OF_THE_LIST);
        let scrolled = scrolled_to_keep(&in_sight, SCROLLED, after, ROOM_OF_THE_LIST).unwrap();
        let now = tiles_seen(after, scrolled);
        let (_, below) = now.iter().find(|(id, _)| *id == tile.0).expect("in sight");
        assert!((below - tile.1).abs() < 0.01, "{below} and {}", tile.1);
    }

    /// `inbox` without the tile `id`, and that tile.
    fn without(inbox: &InboxView, id: &RowId) -> (InboxView, LineView) {
        let mut inbox = inbox.clone();
        let is_it = |line: &LineView| matches!(line, LineView::Tile(tile) if tile.id == *id);
        let taken = inbox.groups.iter_mut().find_map(|group| {
            let at = group.lines.iter().position(is_it)?;
            Some(group.lines.remove(at))
        });
        (inbox, taken.expect("the tile is listed"))
    }

    /// `inbox` with `line` under its first heading.
    fn with_on_top(inbox: &InboxView, line: LineView) -> InboxView {
        let mut inbox = inbox.clone();
        inbox.groups[0].lines.insert(1, line);
        inbox
    }

    /// `inbox` with a tile on top that it did not have.
    fn with_a_new_tile(inbox: &InboxView) -> InboxView {
        let first = inbox.groups[0].tiles().next();
        let mut new = first.expect("the list has a tile").clone();
        new.id = RowId::new("new");
        with_on_top(inbox, LineView::Tile(new))
    }

    #[test]
    fn the_first_tile_in_sight_stays_where_it_is_when_tiles_above_it_come_and_go() {
        let inbox = over_the_fixtures();
        let before = inbox.view();
        let first = tiles_seen(before, SCROLLED).remove(0);
        let top = seen(before, SCROLLED, ROOM_OF_THE_LIST).order.remove(0);
        assert_ne!(top, first.0);

        assert_stays(before, &without(before, &top).0, &first);
        assert_stays(before, &with_a_new_tile(before), &first);
    }

    #[test]
    fn the_next_tile_stays_when_the_first_in_sight_goes_or_moves_to_the_top() {
        let inbox = over_the_fixtures();
        let before = inbox.view();
        let in_sight = tiles_seen(before, SCROLLED);
        let (gone, first) = without(before, &in_sight[0].0);
        assert_stays(before, &gone, &in_sight[1]);
        assert_stays(before, &with_on_top(&gone, first), &in_sight[1]);
    }

    #[test]
    fn at_the_top_the_list_stays_at_the_top_and_shows_the_new_tile() {
        let inbox = over_the_fixtures();
        let before = seen(inbox.view(), 0., ROOM_OF_THE_LIST);
        let after = with_a_new_tile(inbox.view());
        assert_eq!(
            scrolled_to_keep(&before, 0., &after, ROOM_OF_THE_LIST),
            None
        );
    }

    #[test]
    fn an_empty_list_keeps_nothing() {
        let inbox = over_the_fixtures();
        let before = seen(inbox.view(), SCROLLED, ROOM_OF_THE_LIST);
        let empty = InboxView::default();
        assert_eq!(
            scrolled_to_keep(&before, SCROLLED, &empty, ROOM_OF_THE_LIST),
            None
        );
    }

    /// How many tiles each one of `before` passed when the list became `after`.
    fn passed_by_each(before: &[&str], after: &[&str]) -> Vec<Option<usize>> {
        let ids = |names: &[&str]| names.iter().map(|it| RowId::new(*it)).collect::<Vec<_>>();
        let (before, after) = (ids(before), ids(after));
        let place_of = after.iter().zip(0..).collect();
        let passed = before.iter().map(|id| passed(id, &before, &place_of));
        passed.collect()
    }

    #[test]
    fn a_tile_that_moved_up_passed_others_and_the_ones_it_passed_did_not() {
        assert_eq!(
            passed_by_each(&["a", "b", "c", "d"], &["c", "a", "b", "d"]),
            [Some(0), Some(0), Some(2), Some(0)]
        );
        assert_eq!(
            passed_by_each(&["a", "b"], &["new", "b"]),
            [None, Some(0)],
            "one that is gone was not passed"
        );
        // A group of three moved above one of two: the larger group is still the one that moved.
        assert_eq!(
            passed_by_each(&["a", "b", "x", "y", "z"], &["x", "y", "z", "a", "b"]),
            [Some(0), Some(0), Some(2), Some(2), Some(2)]
        );
    }
}
