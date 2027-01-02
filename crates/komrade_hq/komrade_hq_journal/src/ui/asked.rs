//! What a forge was asked: the line over the list, and the columns of a question.

use std::rc::Rc;

use gpui::{Div, Stateful, div, prelude::*, px, relative};
use komrade_hq_shell::Clock;
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::once;
use komrade_journal_api::Entry;

use super::{GAP, LINE, MARGIN, Room, Run, TIME_WIDTH, pressed};
use crate::forge::{Asked, Ended, Lately};
use crate::state::JournalCommand;

const BECAUSE_SHARE: f32 = 0.25;
const LEAST_BECAUSE: f32 = 150.;
const TOOK_WIDTH: f32 = 72.;
const POINTS_WIDTH: f32 = 48.;
const LEFT_WIDTH: f32 = 60.;

/// How a question ended that has no answer has the room of the three last columns, and less next to an open entry.
const NOT_ANSWERED_WIDTH: f32 = TOOK_WIDTH + POINTS_WIDTH + LEFT_WIDTH + 2. * GAP;
const NOT_ANSWERED_BESIDE_AN_ENTRY: f32 = 130.;

/// What it was asked lately in all, and the way back.
pub(super) fn lately(lately: Lately, clock: Clock, theme: &Theme, run: &Run) -> Div {
    let run = Rc::clone(run);
    div()
        .h(px(LINE))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(GAP))
        .px(px(MARGIN))
        .border_t_1()
        .border_color(theme.line)
        .whitespace_nowrap()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme.text_2)
                .child(lately.says(clock)),
        )
        .child(
            div()
                .id("back-to-the-journal")
                .debug_selector(|| "back-to-the-journal".to_owned())
                .flex_none()
                .cursor_pointer()
                .text_color(theme.accent_text)
                .on_click(once(move |window, cx| {
                    run(JournalCommand::BackToTheJournal, window, cx);
                }))
                .child("Back to the journal"),
        )
}

/// What a question has in its columns.
struct Cells {
    time: Div,
    what: Div,
    because: Div,
    ended: EndedCells,
}

enum EndedCells {
    Answered(Box<Answered>),
    Not(Div),
}

struct Answered {
    took: Div,
    points: Div,
    left: Div,
}

fn cells<E: Styled + ParentElement>(line: E, cells: Cells, room: Room) -> E {
    let Cells {
        time,
        what,
        because,
        ended,
    } = cells;
    let fixed = |cell: Div, width: f32| cell.w(px(width)).flex_none().min_w_0().truncate();
    let number = |cell: Div, width: f32| fixed(cell, width).text_right();
    let (because, ended) = match room {
        Room::Whole => {
            let because = because.w(relative(BECAUSE_SHARE)).min_w(px(LEAST_BECAUSE));
            let ended = match ended {
                EndedCells::Answered(it) => vec![
                    number(it.took, TOOK_WIDTH),
                    number(it.points, POINTS_WIDTH),
                    number(it.left, LEFT_WIDTH),
                ],
                EndedCells::Not(why) => vec![number(why, NOT_ANSWERED_WIDTH)],
            };
            (Some(because.flex_none().truncate()), ended)
        }
        // The open entry says the rest of it.
        Room::BesideAnEntry => {
            let ended = match ended {
                EndedCells::Answered(it) => number(it.left, LEFT_WIDTH),
                EndedCells::Not(why) => number(why, NOT_ANSWERED_BESIDE_AN_ENTRY),
            };
            (None, vec![ended])
        }
    };
    line.h(px(LINE))
        .w_full()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(GAP))
        .px(px(MARGIN))
        .border_b_1()
        .whitespace_nowrap()
        .child(fixed(time, TIME_WIDTH))
        .child(what.flex_1().min_w_0().truncate())
        .children(because)
        .children(ended)
}

pub(super) fn names(room: Room) -> Div {
    let named = |name: &'static str| div().child(name);
    let columns = Cells {
        time: named("Time"),
        what: named("Asked"),
        because: named("Because"),
        ended: EndedCells::Answered(Box::new(Answered {
            took: named("Took"),
            points: named("Points"),
            left: named("Left"),
        })),
    };
    cells(div(), columns, room)
}

/// The line of a question. Only questions are listed here, so another entry has an empty one.
pub(super) fn row(
    entry: &Entry,
    is_selected: bool,
    room: Room,
    clock: Clock,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let line = pressed(entry, is_selected, theme, run);
    let Some(asked) = Asked::of(entry, clock) else {
        return line.h(px(LINE));
    };
    let quiet = |says: String| div().text_color(theme.muted).child(says);
    let columns = Cells {
        time: quiet(asked.time),
        what: div()
            .debug_selector(|| format!("asked:{}", entry.number))
            .text_color(theme.text)
            .child(asked.what),
        because: quiet(asked.because.to_owned()),
        ended: match asked.ended {
            Ended::Answered { took, cost, left } => EndedCells::Answered(Box::new(Answered {
                took: quiet(took),
                points: quiet(cost),
                left: quiet(left),
            })),
            Ended::Not(why) => EndedCells::Not(div().text_color(theme.orange).child(why)),
        },
    };
    cells(line, columns, room)
}
