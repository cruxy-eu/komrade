//! The view of what a workspace changes, drawn with gpui: Changes, which is the head of a change over the diff of the
//! file I am at or of every file, or why there is none to show; and the files, which stand at the side of the window.
//!
//! It draws what [`ChangeView`] shows and decides nothing: a click runs a command of the change, through the
//! [`Run`] that the app hands in.

mod answer;
mod code;
mod diff;
mod files;
mod finishing;
mod head;
mod list;
mod overview;
mod prose;
mod ring;
mod stamps;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Entity, FocusHandle, Focusable, IntoElement, IsZero, Pixels, ScrollHandle, ScrollStrategy,
    UniformListScrollHandle, Window, div, point, prelude::*, px,
};
use gpui_component::input::{InputEvent, TextareaState};
use komrade_hq_shell::{ChangeRef, Clock, Connection, RowId};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::nothing;
use komrade_review_api::WrittenText;

use crate::all_files::HEAD_ROWS;
use crate::answers::OpenAnswer;
use crate::finishing::words::A_FEW_WORDS;
use crate::finishing::{FinishingCommand, FinishingStage, FinishingView};
use crate::gap::{DrawnRows, Scrolled};
use crate::list::StampsView;
use crate::options::OverviewLayout;
use crate::overview::OverviewView;
use crate::side::{Listing, SideNote, SideView};
use crate::state::ChangeCommand;
use crate::tree::TreeRow;
use crate::view::{ChangeHead, ChangePart, ChangeView, Code, DiffView, FilesView, InSight};
use crate::words;
use answer::UnderItsLine;
use code::Painted;
use diff::{Drawing, Mouse, ScrollTo, Sight};
use overview::frame::{self, Frame};
use stamps::NextToTheCode;

pub use files::WIDTH as FILES_WIDTH;
pub use head::files_button;

/// What a click of the view does: it runs a command of the change.
pub type Run = Rc<dyn Fn(ChangeCommand, &mut Window, &mut App)>;

/// How the stream of each change that the window looks at stands.
#[derive(Clone)]
pub struct Streams(Rc<[(ChangeRef, Connection)]>);

impl Streams {
    pub fn new(streams: impl IntoIterator<Item = (ChangeRef, Connection)>) -> Self {
        Self(streams.into_iter().collect())
    }

    /// How the one of `change` stands. One that is not followed is not open.
    fn of(&self, change: &ChangeRef) -> Connection {
        let mut streams = self.0.iter();
        streams
            .find(|(it, _)| it == change)
            .map_or(Connection::Connecting, |(_, connection)| *connection)
    }
}

/// What Changes shows.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub view: &'a ChangeView,
    pub stamps: &'a StampsView,
    /// What heads the change I am at.
    pub head: Option<&'a ChangeHead>,
    pub streams: &'a Streams,
    pub clock: Clock,
    /// The overview of that change while it is open, and where it stands.
    pub overview: Option<&'a OverviewView>,
    pub overview_layout: OverviewLayout,
    /// The strip in which I finish a review, while it is open.
    pub finishing: Option<&'a FinishingView>,
    /// How wide the pane of Changes is.
    pub width: Pixels,
}

/// What the view of a change holds between two frames: how far its file tree and its code are scrolled, the diff
/// it painted last, and what it painted of every file.
pub struct ChangePane {
    files: UniformListScrollHandle,
    code: UniformListScrollHandle,
    /// The diff that is drawn, with the colours of its syntax, for as long as the state shows that diff.
    painted: Option<Painted>,
    /// The diff of one file that the code last showed alone.
    reading: Option<Reading>,
    /// The row whose files the tree at the side had last, and which of them.
    at_the_side: Option<(Option<RowId>, Listing)>,
    /// What it was last scrolled to.
    in_the_tree: Option<InTheTree>,
    /// What every file painted, and how the code stands with where I am.
    sight: Rc<RefCell<Sight>>,
    /// What a scroll sideways moved by less than a column of the code, for the next one.
    left_over: Rc<Cell<f32>>,
    mouse: Rc<Mouse>,
    /// The field for my own words on a place of the code, of which there is one.
    field: Entity<TextareaState>,
    /// What has the keys while they are in it.
    field_keys: FocusHandle,
    /// The key of the words that the field was last filled with.
    filled: Cell<Option<u64>>,
    /// What I did last that the code was scrolled to.
    acted: Option<u64>,
    /// How far the list of the stamps is scrolled, and the row that it was scrolled to.
    list: ScrollHandle,
    listed: Option<usize>,
    overview: Frame,
    /// The rows of the code as they were drawn last.
    rows: DrawnRows,
    /// The answer that is open, and the rows with room for it.
    open: Option<(UnderItsLine, DrawnRows)>,
}

/// What an open answer is drawn within: the width of the pane, and that of a column of the font of the code.
#[derive(Clone, Copy)]
pub struct Within {
    pub clock: Clock,
    pub width: Pixels,
    pub column: Pixels,
}

/// How many lines the field for my own words grows to.
const MOST_LINES: usize = 8;

/// The diff that the code shows alone, and whose it is.
struct Reading {
    row: RowId,
    change: Option<ChangeRef>,
    diff: Arc<DiffView>,
}

impl Reading {
    /// The file that `files` shows alone.
    fn of(files: &FilesView) -> Option<Self> {
        let Code::File(diff) = &files.code else {
            return None;
        };
        Some(Self {
            row: files.row.clone(),
            change: files.change.clone(),
            diff: Arc::clone(diff),
        })
    }

    /// Whether `other` is of the same file.
    fn is_of_the_file_of(&self, other: &Self) -> bool {
        let path = |it: &Self| it.diff.head.path_in_repository.clone();
        self.row == other.row && self.change == other.change && path(self) == path(other)
    }
}

/// A row of the tree at the side: the file I am at, or the collapsed folder that holds it. Files that come and go
/// around it while the list stays scroll nothing.
#[derive(Debug, PartialEq, Eq)]
struct InTheTree {
    row: Option<RowId>,
    listing: Listing,
    is_read: bool,
    path: String,
}

impl InTheTree {
    /// The one of `side`, with where it is among the rows in sight.
    fn of(side: &SideView) -> Option<(Self, usize)> {
        let sight = side.tree.sight_of(side.at?)?;
        let path = match side.tree.in_sight(sight)?.0 {
            TreeRow::Folder(folder) => folder.path.to_string(),
            TreeRow::File(file) => file.path.to_string(),
            TreeRow::Unchanged(file) => file.path.to_string(),
        };
        let at = Self {
            row: side.row.clone(),
            listing: side.listing,
            is_read: side.note != Some(SideNote::Reading),
            path,
        };
        Some((at, sight))
    }
}

impl ChangePane {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let field = cx.new(|cx| {
            let field = TextareaState::new(window, cx).placeholder(words::MY_WORDS);
            field.auto_grow(1, MOST_LINES).submit_on_enter(true)
        });
        Self {
            field_keys: field.focus_handle(cx),
            field,
            filled: Cell::default(),
            acted: None,
            list: ScrollHandle::new(),
            listed: None,
            overview: Frame::new(),
            files: UniformListScrollHandle::new(),
            code: UniformListScrollHandle::new(),
            painted: None,
            reading: None,
            at_the_side: None,
            in_the_tree: None,
            sight: Rc::default(),
            left_over: Rc::default(),
            mouse: Rc::default(),
            rows: DrawnRows::default(),
            open: None,
        }
    }

    /// The field for my own words. What happens to it is told to whoever subscribes, and [`ChangePane::command_of`] says
    /// what that means.
    pub fn field(&self) -> &Entity<TextareaState> {
        &self.field
    }

    /// The command that something that happened to the field runs, while `view` is shown.
    pub fn command_of(
        &self,
        event: &InputEvent,
        view: &ChangeView,
        stamps: &StampsView,
        review: Option<&FinishingView>,
        window: &Window,
        cx: &App,
    ) -> Option<ChangeCommand> {
        let Filled { key, words, of } = words_field(view, stamps, review)?;
        // Until it is filled, what is in it is from the field before.
        if self.filled.get() != Some(key) {
            return None;
        }
        match event {
            InputEvent::Change => {
                let now = self.field.read(cx).value();
                let is_new = now.as_ref() != words.as_str();
                let words = WrittenText::new(now.to_string());
                let typed = match of {
                    FieldOf::TheCode => ChangeCommand::WordsTyped { words },
                    FieldOf::TheReview => {
                        ChangeCommand::Finishing(FinishingCommand::WordsTyped { words })
                    }
                };
                is_new.then_some(typed)
            }
            // Behind another window I am where I was.
            InputEvent::Blur => {
                let left = match of {
                    FieldOf::TheCode => ChangeCommand::KeepWords,
                    FieldOf::TheReview => ChangeCommand::Finishing(FinishingCommand::LeaveWords),
                };
                window.is_window_active().then_some(left)
            }
            InputEvent::Focus | InputEvent::PressEnter { .. } => None,
        }
    }

    pub fn has_the_keys(&self, window: &Window) -> bool {
        self.field_keys.is_focused(window)
    }

    pub fn take_the_keys(&self, window: &mut Window, cx: &mut App) {
        self.field.update(cx, |field, cx| field.focus(window, cx));
    }

    /// Puts the words that were there in the field as it opens. From then on it has what I type.
    pub fn show_words(
        &self,
        view: &ChangeView,
        stamps: &StampsView,
        review: Option<&FinishingView>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(Filled { key, words, of }) = words_field(view, stamps, review) else {
            return;
        };
        if self.filled.get() == Some(key) {
            return;
        }
        let words = words.as_str().to_owned();
        self.field.update(cx, |field, cx| {
            let asks = match of {
                FieldOf::TheCode => words::MY_WORDS,
                FieldOf::TheReview => A_FEW_WORDS,
            };
            field.set_placeholder(asks, window, cx);
            field.set_value("", window, cx);
            // The caret is after what is inserted, and before what is set.
            field.insert(words, window, cx);
        });
        self.filled.set(Some(key));
    }

    /// The code of one file shows another file from its top, and the code of every file scrolls when the state asks it to
    /// jump. Both stay at what I look at when other rows come or go, from what they showed when
    /// this was called last: the scroll is as of then, or as I scrolled since. An answer that has no room yet gets it in the
    /// next frame, and until then nothing scrolls.
    pub fn show(&mut self, view: &ChangeView) {
        let measured = self.open.as_ref().map(|(open, _)| &open.answer);
        if !is_the_same(measured, files_in(view).and_then(|it| it.answer.as_ref())) {
            return;
        }
        let rows = self.open.as_ref().map(|(_, rows)| *rows);
        let before = std::mem::replace(&mut self.rows, rows.unwrap_or_default());
        let ChangeView::Files(files) = view else {
            self.reading = None;
            self.sight.borrow_mut().leave();
            return;
        };
        self.scroll_with(files, before);
        self.bring_in_sight(files);
    }

    /// Measures the answer that is open in `view`, for the frame that is being drawn. Call it before
    /// [`ChangePane::change`].
    pub fn make_room(
        &mut self,
        view: &ChangeView,
        within: Within,
        theme: &Theme,
        run: &Run,
        (window, cx): (&mut Window, &mut App),
    ) {
        self.open = files_in(view).and_then(|files| {
            let answer = files.answer.as_ref()?;
            let width = self.code.0.borrow().base_handle.bounds().size.width;
            let open = UnderItsLine {
                answer: Arc::clone(answer),
                theme: theme.clone(),
                clock: within.clock,
                // Before the first frame of the code it is as wide as its pane.
                width: match width.is_zero() {
                    true => within.width,
                    false => width,
                },
                column: within.column,
                run: Rc::clone(run),
            };
            let rows = open.rows(diff::line_height(files), window, cx);
            Some((open, rows))
        });
    }

    /// Has the row that I did something at last in sight.
    fn bring_in_sight(&mut self, files: &FilesView) {
        let Some(acted) = files.acted.filter(|it| self.acted != Some(it.key)) else {
            return;
        };
        self.acted = Some(acted.key);
        let handle = self.code.0.borrow().base_handle.clone();
        let line = f32::from(diff::line_height(files));
        let covered = match &files.code {
            Code::AllFiles(_) => HEAD_ROWS,
            Code::File(_) | Code::NoFile => 0,
        };
        if let Some(y) = self
            .rows
            .to_see(in_sight(&handle), acted.row, line, covered)
        {
            handle.set_offset(point(handle.offset().x, px(-y)));
        }
    }

    /// Scrolls the code that was drawn as `before` so far.
    fn scroll_with(&mut self, files: &FilesView, before: DrawnRows) {
        let handle = self.code.0.borrow().base_handle.clone();
        let offset = handle.offset();
        let line = f32::from(diff::line_height(files));
        let rows = self.rows;
        let drawn_in_sight = in_sight(&handle);
        let scrolled = before.without_the_gap(drawn_in_sight.scrolled, line);
        let in_sight = before.code_in_sight(drawn_in_sight, line);
        // Where the code is scrolled to `code` without the gap.
        let scroll_to = |code: f32| {
            let y = rows.with_the_gap(Scrolled { code, ..scrolled }, line);
            handle.set_offset(point(offset.x, px(-y)));
        };
        let stays = || {
            if rows != before {
                scroll_to(scrolled.code);
            }
        };
        if let Code::AllFiles(all) = &files.code {
            self.reading = None;
            match self.sight.borrow_mut().show(files, all, in_sight, line) {
                Some(ScrollTo::Row(row)) => {
                    let row = rows.place_of(row);
                    self.code.scroll_to_item_strict(row, ScrollStrategy::Top);
                }
                Some(ScrollTo::Offset(y)) => scroll_to(-f32::from(y)),
                None => stays(),
            }
            return;
        }
        self.sight.borrow_mut().leave();
        let reading = Reading::of(files);
        let was_reading = std::mem::replace(&mut self.reading, reading);
        match (was_reading, &self.reading) {
            (Some(was), Some(now)) if was.is_of_the_file_of(now) => {
                if was.diff.key == now.diff.key {
                    stays();
                } else {
                    let drawn = Code::File(was.diff);
                    scroll_to(files.scrolled_from(&drawn, in_sight, line));
                }
            }
            (None, None) => {}
            _ => self.code.scroll_to_item(0, ScrollStrategy::Top),
        }
    }

    /// Changes: the head of the change I am at, and the diff under it, or a line that says why there is none.
    /// `column` is how wide a column of the font of the code is, at the zoom I chose.
    pub fn change(
        &mut self,
        shown: Shown<'_>,
        column: Pixels,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        let Shown {
            view,
            stamps,
            head,
            streams,
            clock,
            overview,
            overview_layout: layout,
            finishing: review,
            width,
        } = shown;
        let (open, rows) = self.open.clone().unzip();
        let rows = rows.unwrap_or_default();
        self.show(view);
        self.paint(view, theme);
        let stream = head.map_or(Connection::Connecting, |head| streams.of(&head.change));
        let overview = overview.zip(head).map(|(view, head)| {
            let shown = frame::Shown {
                change: &head.change,
                view,
                layout,
                width,
                stream,
                now: clock.now,
            };
            self.overview.draw(&shown, theme, run)
        });
        // The code stays as it was scrolled, and is not drawn under a page.
        let over_the_code = match (overview, layout) {
            (Some(page), OverviewLayout::InPlaceOfTheCode) => return page,
            (overview, _) => overview,
        };
        let ring = stamps.ring.map(|it| ring::over_the_window(it, theme, run));
        let body = match view {
            ChangeView::Files(changed) => {
                let width = self.code.0.borrow().base_handle.bounds().size.width;
                let sizes = (column, width);
                let mouse = &self.mouse;
                let drawing =
                    Drawing::of(changed, streams, clock, sizes, theme, mouse, (open, rows));
                let drawing = Rc::new(drawing);
                let words = changed.words.clone().map(|words| NextToTheCode {
                    words,
                    field: self.field.clone(),
                    theme: theme.clone(),
                    drawn: rows,
                });
                match &changed.code {
                    Code::AllFiles(all) => diff::all_files(
                        &self.code,
                        all,
                        &self.sight,
                        &drawing,
                        &self.left_over,
                        words,
                        run,
                    )
                    .into_any_element(),
                    Code::File(diff) => diff::diff(
                        &self.code,
                        diff,
                        self.painted.as_ref(),
                        &drawing,
                        &self.left_over,
                        words,
                        run,
                    )
                    .into_any_element(),
                    Code::NoFile => {
                        let here = |part: &&ChangePart| Some(&part.head) == head;
                        let why = changed.parts.iter().find(here).and_then(|it| it.no_files);
                        let (line, under) =
                            why.map_or(words::NO_FILE, |why| words::no_files_of(why, stream));
                        nothing(line, under, theme).into_any_element()
                    }
                }
            }
            other => {
                let (line, under) = words::no_files(other, stream).unwrap_or_default();
                nothing(line, under, theme).into_any_element()
            }
        };
        let at = stamps.list.as_ref().and_then(|list| list.at);
        if self.listed != at {
            self.listed = at;
            if let Some(at) = at {
                self.list.scroll_to_item(at);
            }
        }
        let list = stamps.list.as_ref();
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(head::head(head, view, stamps, clock, theme, run))
            .child(body)
            .children(review.map(|it| finishing::strip(it, &self.field, clock, theme, run)))
            .children(
                list.map(|list| list::list(list, &self.field, &self.list, &self.mouse, theme, run)),
            )
            .children(over_the_code)
            .children(ring)
    }

    /// The files at the side, `width` wide. When I am at another file than before, the tree scrolls to it. The tree of
    /// another row, or the other list, starts at its top when I am at no file.
    pub fn files(
        &mut self,
        side: &SideView,
        stamps: &StampsView,
        width: f32,
        theme: &Theme,
        run: &Run,
    ) -> impl IntoElement + use<> {
        let (at, sight) = InTheTree::of(side).unzip();
        let listed = Some((side.row.clone(), side.listing));
        if self.at_the_side != listed {
            self.at_the_side = listed;
            if sight.is_none() {
                self.files.scroll_to_item(0, ScrollStrategy::Top);
            }
        }
        if self.in_the_tree != at {
            self.in_the_tree = at;
            if let Some(sight) = sight {
                self.files.scroll_to_item(sight, ScrollStrategy::Nearest);
            }
        }
        files::files(
            &self.files,
            side,
            &Rc::new(stamps.clone()),
            width,
            theme,
            run,
        )
    }

    /// Paints the diff of one file that `view` shows. It is painted once for as long as the state shows it.
    fn paint(&mut self, view: &ChangeView, theme: &Theme) {
        let diff = match view {
            ChangeView::Files(files) => files.code.file(),
            ChangeView::NoSelection
            | ChangeView::NoBranch
            | ChangeView::Waiting
            | ChangeView::NoPullRequest
            | ChangeView::NoBase
            | ChangeView::Fetching
            | ChangeView::TooLarge
            | ChangeView::Unavailable(_)
            | ChangeView::Unreadable => None,
        };
        let painted = self.painted.take().zip(diff);
        self.painted = match painted {
            Some((painted, diff)) if painted.is_of(diff) => Some(painted),
            _ => diff.map(|diff| Painted::of(diff, theme)),
        };
    }
}

/// The files that `view` shows.
fn files_in(view: &ChangeView) -> Option<&FilesView> {
    match view {
        ChangeView::Files(files) => Some(files),
        ChangeView::NoSelection
        | ChangeView::NoBranch
        | ChangeView::Waiting
        | ChangeView::NoPullRequest
        | ChangeView::NoBase
        | ChangeView::Fetching
        | ChangeView::TooLarge
        | ChangeView::Unavailable(_)
        | ChangeView::Unreadable => None,
    }
}

/// Whether the answer that has room is the one that is open.
fn is_the_same(measured: Option<&Arc<OpenAnswer>>, open: Option<&Arc<OpenAnswer>>) -> bool {
    match (measured, open) {
        (Some(measured), Some(open)) => measured == open,
        (None, None) => true,
        (Some(_), None) | (None, Some(_)) => false,
    }
}

/// What of the code that scrolls with `handle` is in sight.
fn in_sight(handle: &ScrollHandle) -> InSight {
    InSight {
        scrolled: f32::from(-handle.offset().y),
        height: f32::from(handle.bounds().size.height),
    }
}

/// What the field for my own words has, while there is one.
struct Filled<'a> {
    key: u64,
    words: &'a WrittenText,
    of: FieldOf,
}

/// What my words are about.
#[derive(Clone, Copy)]
enum FieldOf {
    /// A place of it: the field is next to that or in the list.
    TheCode,
    /// The change as a whole: the field is in the strip.
    TheReview,
}

fn words_field<'a>(
    view: &'a ChangeView,
    stamps: &'a StampsView,
    review: Option<&'a FinishingView>,
) -> Option<Filled<'a>> {
    if let Some(review) = review
        && let FinishingStage::Writing { field, .. } = &review.stage
    {
        return Some(Filled {
            key: *field,
            words: &review.words,
            of: FieldOf::TheReview,
        });
    }
    let on_the_code = |key, words| Filled {
        key,
        words,
        of: FieldOf::TheCode,
    };
    let in_the_list = stamps.list.as_ref().and_then(|list| list.words.as_ref());
    if let Some(field) = in_the_list {
        return Some(on_the_code(field.key, &field.words));
    }
    match view {
        ChangeView::Files(files) => {
            let field = files.words.as_ref();
            field.map(|it| on_the_code(it.key, &it.words))
        }
        ChangeView::NoSelection
        | ChangeView::NoBranch
        | ChangeView::Waiting
        | ChangeView::NoPullRequest
        | ChangeView::NoBase
        | ChangeView::Fetching
        | ChangeView::TooLarge
        | ChangeView::Unavailable(_)
        | ChangeView::Unreadable => None,
    }
}
