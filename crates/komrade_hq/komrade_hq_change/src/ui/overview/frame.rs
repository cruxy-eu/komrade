//! Where the overview stands: a sheet over the code, or a page in its place. Both draw the same rows, and only those that
//! are in sight.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, IntoElement, ListAlignment, ListOffset, ListState, MouseButton, Pixels,
    Window, div, list, prelude::*, px, relative,
};
use komrade_hq_shell::{ChangeRef, Connection};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::kbd;
use komrade_review_api::Timestamp;

use super::{Look, Run, checks_in_short, head, notice, row};
use crate::options::OverviewLayout;
use crate::overview::{Notice, OverviewView, Part, Place, Row};
use crate::state::ChangeCommand;
use crate::ui::Run as RunInTheChange;

/// How wide the sheet is, when the code has that much room.
const SHEET_WIDTH: f32 = 600.;

/// How much of the page the checks and the stack take.
const BESIDE: f32 = 0.34;

/// How wide the page is at least for two columns: below this the names of the checks beside the text are cut to nothing.
const TWO_COLUMNS_FROM: Pixels = px(720.);

/// How far below and above what is in sight rows are drawn.
const OVERDRAW: f32 = 200.;

/// The parts of the sheet, from the top to the bottom.
const SHEET: [Part; 4] = [Part::Stack, Part::Checks, Part::Description, Part::Timeline];

/// The parts of the page: what is read at the left, and what stands beside it.
const TEXT: [Part; 2] = [Part::Description, Part::Timeline];
const BESIDE_THE_TEXT: [Part; 2] = [Part::Checks, Part::Stack];

/// The parts of a page that has no room for the second column: what stood beside the text is under it.
const UNDER_EACH_OTHER: [Part; 4] = [Part::Description, Part::Timeline, Part::Checks, Part::Stack];

/// What is drawn: the overview of `change`, at `now`.
pub(in crate::ui) struct Shown<'a> {
    pub(in crate::ui) change: &'a ChangeRef,
    pub(in crate::ui) view: &'a OverviewView,
    pub(in crate::ui) layout: OverviewLayout,
    /// How wide the pane is that it is in.
    pub(in crate::ui) width: Pixels,
    pub(in crate::ui) stream: Connection,
    pub(in crate::ui) now: Timestamp,
}

/// How the parts stand next to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Columns {
    /// All in one, over the code.
    Sheet,
    /// The text, and what stands beside it.
    Two,
    /// Nothing is there to stand beside the text.
    Text,
    /// The pane has no room for the second one.
    UnderEachOther,
}

impl Columns {
    fn of(shown: &Shown<'_>) -> Self {
        let has_none = shown.view.notice == Some(Notice::NoPullRequest);
        match shown.layout {
            OverviewLayout::OverTheCode => Self::Sheet,
            OverviewLayout::InPlaceOfTheCode if shown.width < TWO_COLUMNS_FROM => {
                Self::UnderEachOther
            }
            // What the forge did not say yet keeps its place, or the text would jump once it does.
            OverviewLayout::InPlaceOfTheCode
                if has_none && shown.view.rows(&BESIDE_THE_TEXT).is_empty() =>
            {
                Self::Text
            }
            OverviewLayout::InPlaceOfTheCode => Self::Two,
        }
    }
}

/// The same, for as long as a list draws its rows.
struct Drawn {
    branch: String,
    view: OverviewView,
    layout: OverviewLayout,
    stream: Connection,
    now: Timestamp,
    theme: Theme,
    run: Run,
}

impl Drawn {
    fn look(&self) -> Look<'_> {
        Look {
            branch: &self.branch,
            view: &self.view,
            layout: self.layout,
            stream: self.stream,
            now: self.now,
            theme: &self.theme,
            run: &self.run,
        }
    }
}

/// How far the overview is scrolled.
pub(in crate::ui) struct Frame {
    main: Rows,
    beside: Rows,
}

impl Frame {
    pub(in crate::ui) fn new() -> Self {
        Self {
            main: Rows::new(),
            beside: Rows::new(),
        }
    }

    /// The overview as its layout has it: the sheet covers the whole of what it is put in, and dims what is under it.
    pub(in crate::ui) fn draw(
        &mut self,
        shown: &Shown<'_>,
        theme: &Theme,
        run: &RunInTheChange,
    ) -> Div {
        let in_the_change = Rc::clone(run);
        let drawn = Rc::new(Drawn {
            branch: shown.change.branch.clone(),
            view: shown.view.clone(),
            layout: shown.layout,
            stream: shown.stream,
            now: shown.now,
            theme: theme.clone(),
            run: Rc::new(move |command, window, cx| {
                in_the_change(ChangeCommand::InTheOverview(command), window, cx);
            }),
        });
        let leave = Rc::clone(run);
        let leaves = move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            leave(ChangeCommand::ToggleOverview, window, cx);
        };
        let hides = div()
            .id("hide-the-overview")
            .debug_selector(|| "hide-the-overview".to_owned())
            .flex_none()
            .cursor_pointer()
            .on_click(leaves)
            .child(kbd("I", theme));
        let columns = Columns::of(shown);
        // The checks themselves are far down there.
        let checks = match columns {
            Columns::UnderEachOther => checks_in_short(&drawn.look()),
            Columns::Sheet | Columns::Two | Columns::Text => None,
        };
        let top = div().flex_none().children(notice(&drawn.look())).child(
            head(&drawn.look(), checks, hides)
                .px(px(24.))
                .pt(px(16.))
                .pb(px(18.)),
        );
        let within = div()
            .debug_selector(|| "the-overview".to_owned())
            .flex()
            .flex_col()
            .text_size(theme.text_size)
            .text_color(theme.text)
            .child(top);
        match shown.layout {
            OverviewLayout::OverTheCode => {
                let rows = self.main.draw(&SHEET, shown.change, &drawn);
                // What scrolls goes under the head. At the top the first heading has its own line.
                let line = match self.main.is_scrolled() {
                    true => theme.line,
                    false => gpui::transparent_black(),
                };
                let rows = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(line)
                    .child(rows);
                let sheet = within
                    .flex_none()
                    .w(px(SHEET_WIDTH))
                    .max_w_full()
                    .h_full()
                    .border_l_1()
                    .border_color(theme.line_2)
                    .bg(theme.slide_over)
                    .shadow_lg()
                    .child(rows);
                let leave = Rc::clone(run);
                let code = div()
                    .debug_selector(|| "the-code-under-the-overview".to_owned())
                    .flex_1()
                    .h_full()
                    .bg(theme.scrim)
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        leave(ChangeCommand::ToggleOverview, window, cx);
                    });
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .flex()
                    .child(code)
                    .child(sheet)
            }
            OverviewLayout::InPlaceOfTheCode => {
                let has_two = columns == Columns::Two;
                let parts: &'static [Part] = match has_two {
                    true => &TEXT,
                    false => &UNDER_EACH_OTHER,
                };
                let text = self.main.draw(parts, shown.change, &drawn);
                let beside = has_two.then(|| {
                    let rows = self.beside.draw(&BESIDE_THE_TEXT, shown.change, &drawn);
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .w(relative(BESIDE))
                        .border_l_1()
                        .border_color(theme.line)
                        .child(rows)
                });
                let columns = div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(theme.line)
                    .child(div().flex().flex_col().flex_1().min_w_0().child(text))
                    .children(beside);
                within.flex_1().min_w_0().min_h_0().child(columns)
            }
        }
    }
}

/// What a row is of: its number changes when something comes before it.
#[derive(Clone, PartialEq, Eq)]
enum Is {
    At(Place),
    Only(Row),
}

impl Is {
    /// Whether something that comes to its part comes right under it.
    fn heads(&self) -> bool {
        matches!(self, Self::Only(Row::TimelineHead | Row::ChecksHead))
    }
}

/// Rows that scroll together.
struct Rows {
    list: ListState,
    rows: Rc<[Row]>,
    /// What each of them is, whatever its number.
    are: Vec<Is>,
    /// The change that they are of, and the parts of its overview.
    of: Option<(ChangeRef, &'static [Part])>,
    /// How often I had gone somewhere in it when they were drawn last.
    went: Option<u64>,
}

impl Rows {
    fn new() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            rows: Rc::new([]),
            are: Vec::new(),
            of: None,
            went: None,
        }
    }

    fn draw(
        &mut self,
        parts: &'static [Part],
        change: &ChangeRef,
        drawn: &Rc<Drawn>,
    ) -> AnyElement {
        self.follow(parts, change, &drawn.view);
        let (rows, drawn) = (Rc::clone(&self.rows), Rc::clone(drawn));
        let row = move |nth: usize, _: &mut Window, _: &mut App| match rows.get(nth) {
            Some(it) => row(*it, &drawn.look()),
            None => div().into_any_element(),
        };
        list(self.list.clone(), row)
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
    }

    fn is_scrolled(&self) -> bool {
        let top = self.list.logical_scroll_top();
        top.item_ix > 0 || top.offset_in_item > px(0.)
    }

    /// Has the rows of `view`, and what I went to in sight. What came or went by itself leaves what I read where it is.
    fn follow(&mut self, parts: &'static [Part], change: &ChangeRef, view: &OverviewView) {
        let rows = view.rows(parts);
        let are: Vec<Is> = rows
            .iter()
            .map(|row| view.place_of(*row).map_or(Is::Only(*row), Is::At))
            .collect();
        let of = Some((change.clone(), parts));
        if self.of != of {
            self.of = of;
            self.went = None;
            self.list.reset(rows.len());
        } else if self.are != are {
            self.stay_at_what_i_read(&are);
        }
        self.rows = rows.into();
        self.are = are;
        if self.went != Some(view.went) {
            self.went = Some(view.went);
            let place = view.place.clone().map(Is::At);
            if let Some(nth) = place.and_then(|it| self.are.iter().position(|is| *is == it)) {
                self.bring_in_sight(nth);
            }
        }
    }

    /// The rows are `are` now. The one at the top of what is in sight stays there, or the next one that is still there.
    fn stay_at_what_i_read(&self, are: &[Is]) {
        let top = self.list.logical_scroll_top();
        let same = |(before, now): &(&Is, &Is)| before == now;
        let shorter = self.are.len().min(are.len());
        let first = self.are.iter().zip(are).take_while(same).count();
        let last = self.are.iter().rev().zip(are.iter().rev());
        let last = last.take_while(same).count().min(shorter - first);
        let (before, now) = (self.are.len() - last, are.len() - last);
        self.list.splice(first..before, now - first);
        // Who did not scroll sees what comes to the top.
        if top.item_ix == 0 && top.offset_in_item <= px(0.) {
            self.list.scroll_to(top);
            return;
        }
        let nth_now = |is: &Is| are.iter().position(|it| it == is);
        let mut read = self.are.iter().enumerate().skip(top.item_ix);
        let stays = read.find_map(|(nth, is)| {
            let now = nth_now(is)?;
            // What I read stands under its head, and so does what is new.
            let next_is_new = is.heads() && self.are.get(nth + 1) != are.get(now + 1);
            (!next_is_new).then_some((nth, now))
        });
        if let Some((nth, item_ix)) = stays {
            let offset_in_item = match nth == top.item_ix {
                true => top.offset_in_item,
                false => px(0.),
            };
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item,
            });
        }
    }

    fn bring_in_sight(&self, nth: usize) {
        let there = self.list.viewport_bounds();
        let at_the_top = ListOffset {
            item_ix: nth,
            offset_in_item: px(0.),
        };
        match self.list.bounds_for_item(nth) {
            Some(it) if it.top() >= there.top() && it.bottom() <= there.bottom() => {}
            Some(it) if it.top() >= there.top() && it.size.height <= there.size.height => {
                self.list.scroll_to_reveal_item(nth);
            }
            // It is above what is in sight, or higher than that, or was not drawn yet.
            Some(_) | None => self.list.scroll_to(at_the_top),
        }
    }
}
