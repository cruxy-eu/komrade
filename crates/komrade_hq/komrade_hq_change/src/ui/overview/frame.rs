//! Where the overview stands: a sheet over the code, or a page in its place. Both draw the same rows, and only those that
//! are in sight.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Div, IntoElement, ListAlignment, ListOffset, ListState, MouseButton, Window,
    div, list, prelude::*, px, relative,
};
use komrade_hq_shell::{ChangeRef, Connection};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::kbd;
use komrade_review_api::Timestamp;

use super::{Look, Run, head, notice, row};
use crate::options::OverviewLayout;
use crate::overview::{OverviewView, Part, Place, Row};
use crate::state::ChangeCommand;
use crate::ui::Run as RunInTheChange;

/// How wide the sheet is, when the code has that much room.
const SHEET_WIDTH: f32 = 600.;

/// How much of the page the checks and the stack take.
const BESIDE: f32 = 0.34;

/// How far below and above what is in sight rows are drawn.
const OVERDRAW: f32 = 200.;

/// The parts of the sheet, from the top to the bottom.
const SHEET: [Part; 4] = [Part::Stack, Part::Checks, Part::Description, Part::Timeline];

/// The parts of the page: what is read at the left, and what stands beside it.
const TEXT: [Part; 2] = [Part::Description, Part::Timeline];
const BESIDE_THE_TEXT: [Part; 2] = [Part::Checks, Part::Stack];

/// What is drawn: the overview of `change`, at `now`.
pub(in crate::ui) struct Shown<'a> {
    pub(in crate::ui) change: &'a ChangeRef,
    pub(in crate::ui) view: &'a OverviewView,
    pub(in crate::ui) layout: OverviewLayout,
    pub(in crate::ui) stream: Connection,
    pub(in crate::ui) now: Timestamp,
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
        let top = div().flex_none().children(notice(&drawn.look())).child(
            head(&drawn.look(), hides)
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
                let text = self.main.draw(&TEXT, shown.change, &drawn);
                let beside = self.beside.draw(&BESIDE_THE_TEXT, shown.change, &drawn);
                let columns = div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(theme.line)
                    .child(div().flex().flex_col().flex_1().min_w_0().child(text))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .w(relative(BESIDE))
                            .border_l_1()
                            .border_color(theme.line)
                            .child(beside),
                    );
                within.flex_1().min_w_0().min_h_0().child(columns)
            }
        }
    }
}

/// Rows that scroll together.
struct Rows {
    list: ListState,
    rows: Rc<[Row]>,
    /// The change that they are of, and the parts of its overview.
    of: Option<(ChangeRef, &'static [Part])>,
    /// Where I was when they were drawn last.
    at: Option<Place>,
}

impl Rows {
    fn new() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            rows: Rc::new([]),
            of: None,
            at: None,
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

    /// Has the rows of `view`, and what I went to in sight. Rows that came or went around what I look at move nothing.
    fn follow(&mut self, parts: &'static [Part], change: &ChangeRef, view: &OverviewView) {
        let rows = view.rows(parts);
        let of = Some((change.clone(), parts));
        if self.of != of {
            self.of = of;
            self.at = None;
            self.list.reset(rows.len());
        } else if *self.rows != *rows {
            let same = |(before, now): &(&Row, &Row)| before == now;
            let shorter = self.rows.len().min(rows.len());
            let first = self.rows.iter().zip(&rows).take_while(same).count();
            let last = self.rows.iter().rev().zip(rows.iter().rev());
            let last = last.take_while(same).count().min(shorter - first);
            let (before, now) = (self.rows.len() - last, rows.len() - last);
            self.list.splice(first..before, now - first);
        }
        self.rows = rows.into();
        if self.at != view.place {
            self.at.clone_from(&view.place);
            let is_it = |row: &Row| self.at.is_some() && view.place_of(*row) == self.at;
            if let Some(nth) = self.rows.iter().position(is_it) {
                self.bring_in_sight(nth);
            }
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
