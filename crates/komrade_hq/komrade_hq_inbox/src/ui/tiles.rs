//! The tiles of the inbox under their groups and folders.
//!
//! Tiles have different heights, and each follows from what the tile holds. So where everything is, is worked out
//! before anything is drawn, and only what is in sight is.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, Div, FontWeight, IntoElement, MouseButton, Pixels, ScrollHandle, SharedString,
    Stateful, Svg, div, point, prelude::*, px,
};
use komrade_hq_shell::RowId;
use komrade_hq_theme::bits::kbd;
use komrade_hq_theme::{Icon, Theme};

use super::Run;
use super::list::{ROW_HEIGHT, checks_icon, last_line, row_icon};
use crate::state::InboxCommand;
use crate::tiles::Under;
use crate::view::{
    ChangeLine, ChecksMark, Dot, FolderView, GroupView, Hangs, InboxView, LeftOut, LineView,
    NotAdoptedView, TileKind, TileSession, TileView, UnderView,
};
use crate::{Folding, words};

/// The room at both sides of the list, and between a group and what is next to it.
pub(super) const ROOM: f32 = 10.;

/// The height of the title of a group.
const GROUP_HEIGHT: f32 = 31.;

/// The height of the line of a folder.
const FOLDER_HEIGHT: f32 = 30.;

/// How far what is in a folder is to the right of it, and where in that the line of the folder runs.
const FOLDER_INDENT: f32 = 15.;
const FOLDER_LINE: f32 = 6.;

/// How far a tile that is under another is to the right of it, and where in that the line between them runs.
const UNDER_INDENT: f32 = 16.;
const UNDER_LINE: f32 = 6.;

/// The room between two tiles.
const BETWEEN: f32 = 6.;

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
    Group(&'a GroupView, &'a str),
    Folder(&'a FolderView),
    Tile(&'a TileView),
    NotAdopted(&'a str, &'a NotAdoptedView),
    LeftOut(LeftOut),
}

impl Slot<'_> {
    fn is_line_of(&self, group: &str) -> bool {
        matches!(self.what, What::NotAdopted(of, _) if of == group)
    }
}

impl What<'_> {
    fn height(self) -> f32 {
        match self {
            Self::Group(..) => GROUP_HEIGHT,
            Self::Folder(_) | Self::NotAdopted(..) => FOLDER_HEIGHT,
            Self::Tile(tile) => height_of(tile),
            Self::LeftOut(_) => ROW_HEIGHT,
        }
    }

    /// The room between `before` and this.
    fn room_after(self, before: Option<Self>) -> f32 {
        match (before, self) {
            (None, Self::Tile(_)) => ROOM,
            (None, _) => 0.,
            (Some(Self::Group(..)), Self::Tile(_)) => ROOM,
            (Some(Self::Tile(one)), Self::Tile(other)) if other.depth < one.depth => ROOM,
            (Some(Self::Tile(_)), Self::Tile(_)) => BETWEEN,
            (Some(Self::Tile(_)), Self::Folder(_) | Self::NotAdopted(..)) => BETWEEN,
            (Some(_), Self::Tile(_) | Self::Folder(_) | Self::NotAdopted(..)) => 0.,
            (Some(_), Self::Group(..) | Self::LeftOut(_)) => ROOM,
        }
    }
}

fn height_of(tile: &TileView) -> f32 {
    // A tile with no workspace says so on its second line, with the number of its pull request.
    let of_changes = match tile.kind {
        TileKind::NoWorkspace => 1,
        TileKind::Workspace | TileKind::NotAdopted | TileKind::Adopting => tile.lines.len(),
    };
    let lines =
        1 + of_changes + usize::from(tile.branch.is_some()) + usize::from(tile.session.is_some());
    // A tile has a few lines, which a float holds as they are.
    let lines = lines as f32;
    2. * AROUND + lines * LINE + (lines - 1.) * BETWEEN_LINES
}

/// Where everything of the list is, from its top down.
fn slots(inbox: &InboxView) -> Vec<Slot<'_>> {
    let groups = inbox.groups.iter().flat_map(|group| {
        let title = group
            .title
            .as_deref()
            .map(|title| What::Group(group, title));
        let lines = group.lines.iter().map(|line| match line {
            LineView::Folder(folder) => What::Folder(folder),
            LineView::Tile(tile) => What::Tile(tile),
        });
        let not_adopted = group.not_adopted.as_ref();
        let not_adopted = not_adopted.map(|line| What::NotAdopted(&group.id, line));
        title.into_iter().chain(lines).chain(not_adopted)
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

/// Scrolls `scroll` as little as it takes to have the selected tile of `inbox` in sight.
pub(super) fn show_the_selected(scroll: &ScrollHandle, inbox: &InboxView) {
    let slots = slots(inbox);
    let selected = slots.iter().find(|slot| match slot.what {
        What::Tile(tile) => tile.selected,
        What::LeftOut(left_out) => left_out.selected,
        What::Group(..) | What::Folder(_) | What::NotAdopted(..) => false,
    });
    if let Some(slot) = selected {
        bring_in_sight(scroll, slot);
    }
}

/// Scrolls `scroll` as little as it takes to have the line in sight that the worktrees of `group` are behind.
pub(super) fn show_the_line(scroll: &ScrollHandle, inbox: &InboxView, group: &str) {
    if let Some(slot) = slots(inbox).iter().find(|slot| slot.is_line_of(group)) {
        bring_in_sight(scroll, slot);
    }
}

/// Where the line is in the window that the worktrees of `group` are behind: its top and its bottom.
pub(super) fn line_of(
    scroll: &ScrollHandle,
    inbox: &InboxView,
    group: &str,
) -> Option<(Pixels, Pixels)> {
    let slots = slots(inbox);
    let slot = slots.iter().find(|slot| slot.is_line_of(group))?;
    let top = scroll.bounds().top() + scroll.offset().y + px(slot.top + slot.above);
    Some((top, top + px(slot.height)))
}

fn bring_in_sight(scroll: &ScrollHandle, slot: &Slot<'_>) {
    let room = f32::from(scroll.bounds().size.height);
    if room <= 0. {
        return;
    }
    let offset = scroll.offset();
    // The first tile of a group brings its title with it.
    let top = if slot.top <= GROUP_HEIGHT {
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
                        .child(drawn(slot, theme, run))
                })),
        )
}

fn drawn(slot: &Slot<'_>, theme: &Theme, run: &Run) -> AnyElement {
    let whole = div().size_full().relative().pt(px(slot.above));
    match slot.what {
        What::Group(group, title) => whole
            .child(group_title(group, title, theme))
            .into_any_element(),
        What::LeftOut(left_out) => whole
            .child(last_line(left_out, theme, run))
            .into_any_element(),
        What::NotAdopted(group, line) => whole
            .px(px(ROOM))
            .child(not_adopted(group, line, theme, run))
            .into_any_element(),
        What::Folder(folder) => whole
            .children(folder_lines(folder.depth, theme))
            .pl(px(ROOM + indent(folder.depth)))
            .pr(px(ROOM))
            .child(self::folder(folder, theme, run))
            .into_any_element(),
        What::Tile(tile) => {
            let left = ROOM + indent(tile.depth);
            let own = if tile.hangs.is_some() {
                UNDER_INDENT
            } else {
                0.
            };
            whole
                .children(folder_lines(tile.depth, theme))
                .children(
                    tile.hangs
                        .into_iter()
                        .flat_map(|hangs| connector(hangs, left + UNDER_LINE, slot, theme)),
                )
                .pl(px(left + own))
                .pr(px(ROOM))
                .child(self::tile(tile, theme, run))
                .into_any_element()
        }
    }
}

/// How far what is in `depth` folders is to the right.
fn indent(depth: usize) -> f32 {
    // A path has a few folders, which a float holds as they are.
    depth as f32 * FOLDER_INDENT
}

/// The line of each folder that something in `depth` folders is in.
fn folder_lines(depth: usize, theme: &Theme) -> impl Iterator<Item = Div> + use<> {
    let colour = theme.line;
    (0..depth).map(move |folder| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(ROOM + indent(folder) + FOLDER_LINE))
            .w(px(1.))
            .bg(colour)
    })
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

fn group_title(group: &GroupView, title: &str, theme: &Theme) -> Div {
    div()
        .h(px(GROUP_HEIGHT))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .bg(theme.panel_2)
        .border_b_1()
        .border_color(theme.line)
        .text_size(px(12.5))
        .text_color(theme.text_2)
        .font_weight(FontWeight::MEDIUM)
        .child(
            div()
                .size(px(8.))
                .flex_none()
                .rounded(px(2.))
                .bg(theme.group_mark(&group.id)),
        )
        .child(div().min_w_0().truncate().child(title.to_owned()))
        .children((group.count > 0).then(|| {
            div()
                .flex_none()
                .text_color(theme.muted)
                .font_weight(FontWeight::NORMAL)
                .child(format!("· {}", group.count))
        }))
}

/// The line of a folder: its name, above what is in it, and how many items it holds while it is collapsed, with a dot
/// when one of them is unread. A click on it collapses it or expands it.
fn folder(folder: &FolderView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let chevron = match folder.folding {
        Folding::Expanded => Icon::ChevronDown,
        Folding::Collapsed => Icon::Chevron,
    };
    let bright = theme.text;
    div()
        .id(SharedString::from(format!(
            "folder:{}:{}",
            folder.id.group,
            folder.id.path.join("/")
        )))
        .h(px(FOLDER_HEIGHT))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.5))
        .text_color(theme.text_2)
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click({
            let run = Rc::clone(run);
            let folder = folder.id.clone();
            move |_, window, cx| {
                let folder = folder.clone();
                run(InboxCommand::ToggleFolder { folder }, window, cx);
            }
        })
        .child(slot_of(Some(chevron.in_colour(theme.muted))))
        .child(div().min_w_0().truncate().child(folder.name.clone()))
        .children((folder.folding == Folding::Collapsed).then(|| {
            div()
                .flex_none()
                .text_color(theme.muted)
                .child(format!("· {}", folder.items))
        }))
        .children(folder.dot.map(|_| unread_dot(theme)))
}

/// The line that the worktrees of `group` are behind that are not adopted. A click on it opens their menu.
fn not_adopted(group: &str, line: &NotAdoptedView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let bright = theme.text;
    let run = Rc::clone(run);
    let command = InboxCommand::OpenNotAdopted {
        group: group.to_owned(),
    };
    div()
        .id(SharedString::from(format!("not-adopted:{group}")))
        .h(px(FOLDER_HEIGHT))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        // The keys stay where they are, so the menu can give them back.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| run(command.clone(), window, cx))
        .child(div().min_w_0().truncate().child(words::not_adopted(line)))
        .child(Icon::ChevronDown.in_colour(theme.muted))
        .children(line.dot.map(|_| unread_dot(theme)))
        .children(line.by_key.then(|| kbd("U", theme).ml_auto()))
}

pub(super) fn unread_dot(theme: &Theme) -> Div {
    div()
        .size(px(6.))
        .flex_none()
        .rounded_full()
        .bg(theme.accent)
}

/// The first column of a line: an icon, or its room.
fn slot_of(icon: Option<Svg>) -> Div {
    div().w(px(14.)).flex_none().children(icon)
}

/// One line of a tile, after its first column.
fn line(icon: Option<Svg>, theme: &Theme) -> Div {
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

fn tile(tile: &TileView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let is_here = tile.kind != TileKind::NoWorkspace;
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
        .px(px(ROOM))
        .py(px(AROUND - 1.))
        .rounded(px(8.))
        .border_1()
        .cursor_pointer()
        .map(|this| match (tile.selected, is_here) {
            (true, _) => this.bg(theme.select).border_color(theme.accent),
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
            tile.session
                .as_ref()
                .map(|session| session_line(session, theme)),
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
    line(row_icon(tile.icon, theme), theme)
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
                .filter(|_| tile.kind != TileKind::NoWorkspace)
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
        .children(tile.dot.map(|dot| new(dot, theme)))
}

fn new(dot: Dot, theme: &Theme) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_color(theme.accent)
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
    };
    checks_icon(mark, colour)
}

/// The line of one repository of `tile`. With several, a click on it selects the tile at that one.
fn change_line(change: &ChangeLine, tile: &TileView, theme: &Theme, run: &Run) -> AnyElement {
    let is_one_of_several = tile.lines.len() > 1;
    let is_quiet = is_one_of_several && !change.unread;
    let drawn = line(row_icon(change.icon, theme), theme)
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

/// The session of a tile. What it does is not known yet, and its place is at the right of its name.
fn session_line(session: &TileSession, theme: &Theme) -> Div {
    line(Some(Icon::Session.in_colour(theme.muted)), theme)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(session.name.clone()),
        )
        .children((session.more > 0).then(|| div().flex_none().child(format!("+{}", session.more))))
}

#[cfg(test)]
mod tests {
    use komrade_hq_shell::Timestamp;

    use super::*;
    use crate::{Filter, InboxInput, InboxState, fixtures};

    fn listing_all() -> InboxState {
        let now: Timestamp = "2026-12-01T09:00:00Z".parse().unwrap();
        let mut inbox = InboxState::new();
        inbox.handle(InboxInput::Review(fixtures::snapshot_at(now)), now);
        let all = InboxCommand::Show {
            filter: Filter::All,
        };
        inbox.handle(InboxInput::Command(all), now);
        inbox
    }

    #[test]
    fn each_slot_starts_where_the_one_above_it_ends() {
        let inbox = listing_all();
        let slots = slots(inbox.view());

        assert!(slots.len() > 10);
        for pair in slots.windows(2) {
            let end = pair[0].top + pair[0].above + pair[0].height;
            assert!((pair[1].top - end).abs() < 0.01);
        }
    }

    #[test]
    fn only_what_is_in_sight_is_drawn() {
        let inbox = listing_all();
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

    fn with_on_top(inbox: &InboxView, line: LineView) -> InboxView {
        let mut inbox = inbox.clone();
        inbox.groups[0].lines.insert(0, line);
        inbox
    }

    /// `inbox` with a tile on top that it did not have.
    fn with_a_new_tile(inbox: &InboxView) -> InboxView {
        let LineView::Tile(mut new) = inbox.groups[0].lines[0].clone() else {
            panic!("the list starts with a tile");
        };
        new.id = RowId::new("new");
        with_on_top(inbox, LineView::Tile(new))
    }

    #[test]
    fn the_first_tile_in_sight_stays_where_it_is_when_tiles_above_it_come_and_go() {
        let inbox = listing_all();
        let before = inbox.view();
        let first = tiles_seen(before, SCROLLED).remove(0);
        let top = seen(before, SCROLLED, ROOM_OF_THE_LIST).order.remove(0);
        assert_ne!(top, first.0);

        assert_stays(before, &without(before, &top).0, &first);
        assert_stays(before, &with_a_new_tile(before), &first);
    }

    #[test]
    fn the_next_tile_stays_when_the_first_in_sight_goes_or_moves_to_the_top() {
        let inbox = listing_all();
        let before = inbox.view();
        let in_sight = tiles_seen(before, SCROLLED);
        let (gone, first) = without(before, &in_sight[0].0);
        assert_stays(before, &gone, &in_sight[1]);
        assert_stays(before, &with_on_top(&gone, first), &in_sight[1]);
    }

    #[test]
    fn at_the_top_the_list_stays_at_the_top_and_shows_the_new_tile() {
        let inbox = listing_all();
        let before = seen(inbox.view(), 0., ROOM_OF_THE_LIST);
        let after = with_a_new_tile(inbox.view());
        assert_eq!(
            scrolled_to_keep(&before, 0., &after, ROOM_OF_THE_LIST),
            None
        );
    }

    #[test]
    fn an_empty_list_keeps_nothing() {
        let inbox = listing_all();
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
