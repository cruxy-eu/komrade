//! The Briefing: one question in the middle of the window, a bar for each of them over it, and how the next one comes.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyElement, App, Div, ScrollDelta, ScrollEvent, ScrollHandle,
    Stateful, TouchPhase, Window, div, prelude::*, px,
};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::{HEAD_HEIGHT, once};

use super::row::name_of;
use super::{
    Around, LIGHTS, Leave, Movement, OnTurn, QuestionsPane, Run, Scrolled, no_question, question,
    way_back,
};
use crate::code::CodeIs;
use crate::motion::{COMES_IN, GOES_BACK_IN, Motion, Side};
use crate::question::ItemId;
use crate::state::{QuestionsCommand, QuestionsView, RowIs, RowView};
use crate::wheel::{Distance, Fingers, Taller, Turn};
use crate::words;

/// How high the row of bars is, which is what a click hits, and how high a bar is drawn.
const BARS_HEIGHT: f32 = 18.;
const BAR_CLICKED: f32 = 16.;
const BAR: f32 = 4.;

/// How far the question gives at an end, and when it is furthest, as a part of the time that it takes.
const GIVES: f32 = 18.;
const FURTHEST_AT: f32 = 0.35;

/// How many pixels one line of a wheel is.
const LINE: f32 = 16.;

pub(super) fn screen(
    pane: &QuestionsPane,
    view: &QuestionsView,
    around: &Around,
    theme: &Theme,
    run: &Run,
    turned: OnTurn,
    leave: Leave,
) -> Div {
    let place = view.place_of_the_selected();
    let of = place.map(|at| words::place(at, view.rows.len()));
    let height = (around.height - HEAD_HEIGHT - BARS_HEIGHT).max(0.);
    let card = |id: Option<&ItemId>, name, scrolled: &Scrolled| {
        let row = id.and_then(|id| view.rows.iter().find(|it| it.question.id == *id));
        let shown = match row {
            Some(row) => {
                // There is one field, and it is not for the question that leaves.
                let is_here = view.selected.as_ref() == id;
                let answering = pane.answering(view).filter(|_| is_here);
                let code_is = match is_here {
                    true => &view.code_is,
                    false => &CodeIs::Here,
                };
                let code = (code_is, &scrolled.code);
                let width = around.width;
                let answering = answering.as_ref();
                let shown = question::question(row, answering, code, around, width, theme, run);
                centred(name, &row.question.id, shown, &scrolled.question)
            }
            .into_any_element(),
            None => no_question(view, around, theme, run)
                .size_full()
                .into_any_element(),
        };
        div().absolute().left_0().w_full().h_full().child(shown)
    };
    let here = card(view.selected.as_ref(), "question", &pane.question);
    let may_be_old = view.may_be_old().map(|why| {
        div()
            .flex_none()
            .px(px(LIGHTS + 8.))
            .text_size(px(12.))
            .text_color(theme.orange)
            .child(words::may_be_old(why, around.clock.now, around.clock.zone))
    });
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(theme.bg)
        .child(
            div()
                .h(px(HEAD_HEIGHT))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(14.))
                .pl(px(LIGHTS + 8.))
                .pr(px(16.))
                .child(way_back(around.back_to.clone(), theme, leave))
                .children(of.map(|of| div().text_color(theme.faint).child(of)))
                .child(super::leaves::between(
                    view.leaves.as_ref(),
                    around.clock.now,
                    around.clock.zone,
                    theme,
                    run,
                ))
                .children(answered_last(view, around, theme, run)),
        )
        .child(bars(view, theme, run))
        .children(may_be_old)
        .child(
            div()
                .id("briefing")
                .flex_1()
                .min_h_0()
                .relative()
                .overflow_hidden()
                .on_scroll(turns(&pane.question.question, turned))
                .children(moved(
                    match (&view.motion, around.movement) {
                        // The rest are animations, which gpui itself leaves out.
                        (Motion::Follows(_), Movement::Reduced) => &Motion::Still,
                        (motion, _) => motion,
                    },
                    here,
                    |id| card(id, "question-that-leaves", &pane.leaves),
                    height,
                )),
        )
}

/// What I answered last, for as long as I can take it back.
fn answered_last(view: &QuestionsView, around: &Around, theme: &Theme, run: &Run) -> Option<Div> {
    let id = view.answered_last.clone()?;
    let row = view.rows.iter().find(|it| it.question.id == id)?;
    let mine = row.mine.as_ref()?;
    let (says, _) = words::mine(&row.question, mine, around.clock.now, around.clock.zone)?;
    let run = Rc::clone(run);
    let bright = theme.text;
    let undo = div()
        .id("undo-the-last")
        .occlude()
        .flex_none()
        .text_color(theme.text_2)
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::TakeBack(id.clone()), window, cx);
        }))
        .child("Undo");
    Some(
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(12.))
            .text_size(px(12.5))
            .text_color(theme.muted)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.green)
                    .child(says),
            )
            .child(div().flex_none().child(words::how_mine_stands(
                &mine.is,
                around.clock.now,
                around.clock.zone,
            )))
            .child(undo),
    )
}

/// The question in the middle of the height, or from its top where it is taller. The state says when it scrolls.
fn centred(
    name: &'static str,
    id: &ItemId,
    question: Div,
    scrolled: &ScrollHandle,
) -> Stateful<Div> {
    div()
        .id(name)
        .size_full()
        .overflow_hidden()
        .track_scroll(scrolled)
        .child(
            div()
                // A sketch in it is scrolled sideways for itself, and not where the one of the question before was.
                .id(name_of(id))
                .w_full()
                .min_h_full()
                .flex()
                .flex_col()
                .justify_center()
                .child(question.flex_none().pt(px(24.)).pb(px(64.))),
        )
}

/// The question that is `here`, and the one that leaves, each where the motion has it.
fn moved(
    motion: &Motion,
    here: Div,
    leaving: impl FnOnce(Option<&ItemId>) -> Div,
    height: f32,
) -> Vec<AnyElement> {
    let animated = |it: Div, name, number, animation, top: Box<dyn Fn(f32) -> f32>| {
        it.with_animation((name, number), animation, move |it, passed| {
            it.top(px(top(passed)))
        })
        .into_any_element()
    };
    match motion {
        Motion::Still => vec![here.top_0().into_any_element()],
        Motion::Follows(by) => vec![here.top(px(by.as_pixels())).into_any_element()],
        Motion::GoesBack { number, from } => {
            let from = from.as_pixels();
            let back = Animation::new(lasts(GOES_BACK_IN)).with_easing(ease_out);
            let top = Box::new(move |passed| from * (1. - passed));
            vec![animated(here, "goes-back", *number, back, top)]
        }
        Motion::Comes {
            number,
            leaves,
            from,
            followed,
        } => {
            let followed = followed.as_pixels();
            let away = match from {
                Side::Below => height,
                Side::Above => -height,
            };
            let comes = || Animation::new(lasts(COMES_IN)).with_easing(comes_to_rest);
            let up = Box::new(move |passed| followed + (-away - followed) * passed);
            let top = Box::new(move |passed| (followed + away) * (1. - passed));
            vec![
                animated(leaving(leaves.as_ref()), "leaves", *number, comes(), up),
                animated(here, "comes", *number, comes(), top),
            ]
        }
        Motion::Gives {
            number,
            toward,
            followed,
        } => {
            let followed = followed.as_pixels();
            let furthest = match toward {
                Side::Below => -GIVES,
                Side::Above => GIVES,
            };
            let top = Box::new(move |passed: f32| {
                if passed < FURTHEST_AT {
                    followed + (furthest - followed) * ease_out(passed / FURTHEST_AT)
                } else {
                    furthest * (1. - ease_out((passed - FURTHEST_AT) / (1. - FURTHEST_AT)))
                }
            });
            let gives = Animation::new(lasts(COMES_IN));
            vec![animated(here, "gives", *number, gives, top)]
        }
    }
}

fn lasts(so_long: chrono::TimeDelta) -> Duration {
    so_long.to_std().unwrap_or_default()
}

fn ease_out(passed: f32) -> f32 {
    bezier([0., 0.], [0.58, 1.], passed)
}

fn comes_to_rest(passed: f32) -> f32 {
    bezier([0.22, 0.8], [0.24, 1.], passed)
}

/// How far a movement is, by the curve of CSS with these two handles.
fn bezier(first: [f32; 2], second: [f32; 2], passed: f32) -> f32 {
    let on = |axis: usize, at: f32| {
        let rest = 1. - at;
        3. * rest * rest * at * first[axis] + 3. * rest * at * at * second[axis] + at * at * at
    };
    // The curve only grows with the time, so halving finds where it is.
    let (mut low, mut high) = (0., 1.);
    for _ in 0..16 {
        let middle = (low + high) / 2.;
        if on(0, middle) < passed {
            low = middle;
        } else {
            high = middle;
        }
    }
    if passed >= 1. { 1. } else { on(1, high) }
}

/// A bar for each question. A click goes to its question.
fn bars(view: &QuestionsView, theme: &Theme, run: &Run) -> Div {
    let bar = |(at, row): (usize, &RowView)| {
        let is_here = view.selected.as_ref() == Some(&row.question.id);
        let colour = match (is_here, &row.is) {
            (true, _) => theme.accent,
            (false, RowIs::Open { .. }) if row.is_open() => theme.faint,
            (false, RowIs::Open { .. } | RowIs::Left | RowIs::Decided(_)) => {
                theme.green.opacity(0.5)
            }
        };
        let bright = match is_here {
            true => colour,
            false => colour.blend(theme.text.opacity(0.3)),
        };
        let run = Rc::clone(run);
        let id = row.question.id.clone();
        div()
            .id(("bar", at))
            .group("bar")
            .occlude()
            .flex_1()
            .h(px(BAR_CLICKED))
            .flex()
            .items_center()
            .cursor_pointer()
            .on_click(move |_, window, cx| run(QuestionsCommand::GoTo(id.clone()), window, cx))
            .child(
                div()
                    .w_full()
                    .h(px(BAR))
                    .rounded(px(BAR / 2.))
                    .bg(colour)
                    .group_hover("bar", move |style| style.bg(bright)),
            )
    };
    div()
        .h(px(BARS_HEIGHT))
        .flex_none()
        .flex()
        .gap(px(4.))
        .px(px(16.))
        .children(view.rows.iter().enumerate().map(bar))
}

/// Tells the state how the wheel turned, and whether the question that `scrolled` holds has more to show that way.
fn turns(
    scrolled: &ScrollHandle,
    turned: OnTurn,
) -> impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static {
    let scrolled = scrolled.clone();
    move |event, window, cx| {
        let fingers = match (event.delta, event.touch_phase) {
            (ScrollDelta::Pixels(_), TouchPhase::Started) => Fingers::Down,
            _ => Fingers::NotSaid,
        };
        let delta = event.delta.pixel_delta(px(LINE));
        let is_sideways = delta.x.abs() > delta.y.abs();
        let by = match is_sideways || event.modifiers.control {
            true => 0.,
            // What is below comes in sight as the content goes up.
            false => -f32::from(delta.y),
        };
        if by == 0. && fingers == Fingers::NotSaid {
            return;
        }
        let (offset, most) = (scrolled.offset().y, scrolled.max_offset().y);
        let has_more = match by > 0. {
            true => offset - px(1.) > -most,
            false => by < 0. && offset < px(-1.),
        };
        let turn = Turn {
            by: Distance::of_pixels(by),
            fingers,
            question: match has_more {
                true => Taller::HasMore,
                false => Taller::ShowsAll,
            },
        };
        turned(turn, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{comes_to_rest, ease_out};

    #[test]
    fn a_movement_begins_at_its_place_and_ends_there_and_never_goes_back() {
        for easing in [ease_out, comes_to_rest] {
            assert!(easing(0.) < 0.001);
            assert!((easing(1.) - 1.).abs() < 0.001);
            let steps: Vec<_> = (0_u8..=20).map(|it| easing(f32::from(it) / 20.)).collect();
            assert!(steps.is_sorted(), "{steps:?}");
        }
        assert!(comes_to_rest(0.5) > 0.85, "it is quick at first");
    }
}
