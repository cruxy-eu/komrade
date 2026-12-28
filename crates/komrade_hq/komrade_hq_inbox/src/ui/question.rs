//! The question whether a workspace ends: what becomes of it, its sessions, what would be lost, and the answers.

use std::rc::Rc;

use gpui::{
    Bounds, Div, FontWeight, Hsla, IntoElement, Pixels, ScrollHandle, SharedString, Size, Stateful,
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use komrade_hq_theme::bits::once;
use komrade_hq_theme::{Icon, Theme};

use super::Run;
use super::tiles::colour_of;
use crate::ending::{
    Answer, AnswerView, Came, EndingSession, Held, QuestionCommand, QuestionView, Toward,
};
use crate::state::InboxCommand;
use crate::words;

/// How wide it is in a window that has the room.
pub const WIDTH: f32 = 560.;

/// How far one press of an arrow scrolls.
const STEP: Pixels = px(56.);

/// How high the shade is over what goes on above or below.
const SHADE: Pixels = px(32.);

/// How wide the bar is that says how much there is.
const BAR: Pixels = px(4.);

/// What `view` shows, in at most the size `within`: only what stands between its title and its answers scrolls.
pub(super) fn question(
    view: &QuestionView,
    scroll: &ScrollHandle,
    within: Size<Pixels>,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let says = view.says.iter();
    let sessions = (!view.sessions.is_empty()).then(|| {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(caption(words::SESSIONS_END, theme))
            .children(view.sessions.iter().map(|it| session(it, theme)))
    });
    let holds =
        view.loses.clone().map(|loses| {
            let list =
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(theme.panel_2)
                    .children(view.holds.iter().enumerate().map(|(at, it)| {
                        held(it, theme).debug_selector(move || format!("held:{at}"))
                    }));
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(caption(loses, theme))
                .child(list)
        });
    let answers = view.answers.iter().enumerate();
    let scrolled = div()
        .id("what it says")
        .debug_selector(|| "what it says".to_owned())
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .flex()
        .flex_col()
        .gap(px(14.))
        .px(px(22.))
        .child(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(6.))
                .text_color(theme.text_2)
                .children(says.map(|line| div().child(line.clone()))),
        )
        .children(sessions)
        .children(holds);
    div()
        .w(within.width)
        .max_h(within.height)
        .py(px(22.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex_none()
                .px(px(22.))
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(view.asks.clone()),
        )
        .child(
            div()
                .relative()
                .min_h_0()
                .flex()
                .flex_col()
                .child(scrolled)
                .child(what_goes_on(scroll, theme)),
        )
        .child(
            div()
                .flex_none()
                .mt(px(6.))
                .px(px(22.))
                .flex()
                .justify_end()
                .gap(px(10.))
                .children(answers.map(|(at, it)| answer(it, at == view.at, theme, run))),
        )
}

/// Scrolls `scroll` `toward` there, as far as it goes.
pub(super) fn scroll(scroll: &ScrollHandle, toward: Toward) {
    let y = match toward {
        Toward::Up => (scroll.offset().y + STEP).min(px(0.)),
        Toward::Down => (scroll.offset().y - STEP).max(-scroll.max_offset().y),
        Toward::Top => px(0.),
    };
    scroll.set_offset(point(px(0.), y));
}

/// A shade where what `scroll` scrolls goes on, and a bar at its side. Nothing when all of it is in sight.
fn what_goes_on(scroll: &ScrollHandle, theme: &Theme) -> impl IntoElement + use<> {
    let scroll = scroll.clone();
    let (shade, bar) = (theme.overlay, theme.faint);
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let (above, all) = (-scroll.offset().y, scroll.max_offset().y);
            if all <= px(0.) {
                return;
            }
            let wide = size(bounds.size.width, SHADE);
            let shaded = |at, angle| {
                let from = linear_color_stop(shade, 0.);
                let to = linear_color_stop(shade.opacity(0.), 1.);
                fill(Bounds::new(at, wide), linear_gradient(angle, from, to))
            };
            if above > px(0.) {
                window.paint_quad(shaded(bounds.origin, 180.));
            }
            if above < all {
                let at = point(bounds.left(), bounds.bottom() - SHADE);
                window.paint_quad(shaded(at, 0.));
            }
            let height = bounds.size.height;
            let in_sight = height * (height / (height + all));
            let at = point(
                bounds.right() - BAR * 2.,
                bounds.top() + (height - in_sight) * (above / all),
            );
            let bar = fill(Bounds::new(at, size(BAR, in_sight)), bar);
            window.paint_quad(bar.corner_radii(BAR / 2.));
        },
    )
    .absolute()
    .inset_0()
}

fn caption(words: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .child(words.into())
}

/// What marks something that came since I agreed.
fn new(came: Came, theme: &Theme) -> Option<Div> {
    (came == Came::Since).then(|| {
        div()
            .flex_none()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.accent)
            .child(words::NEW)
    })
}

fn session(ending: &EndingSession, theme: &Theme) -> Div {
    let session = &ending.session;
    let stands = session.stands.and_then(|it| Some((it.says?, it.tone)));
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(Icon::Session.in_colour(theme.muted))
        .child(div().min_w_0().truncate().child(session.name.clone()))
        .children(stands.map(|(says, tone)| {
            div()
                .flex_none()
                .text_color(colour_of(tone, theme))
                .child(says)
        }))
        .children(new(ending.came, theme))
}

fn held(held: &Held, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .gap(px(8.))
                .text_size(theme.small_size)
                .child(
                    div()
                        .min_w_0()
                        .font_family(theme.mono.clone())
                        .child(held.path.clone()),
                )
                .children(new(held.came, theme)),
        )
        .child(div().text_color(theme.red).child(held.what.clone()))
        .children(held.merged.clone().map(|merged| {
            div()
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(merged)
        }))
}

/// One answer. The one I am at has a border around it, and the one that ends something is red.
fn answer(answer: &AnswerView, is_at: bool, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let command = InboxCommand::InTheQuestion(QuestionCommand::ChooseAnswer(answer.answer));
    let (colour, background): (Hsla, Hsla) = match answer.answer {
        Answer::Close => (theme.text, theme.raised),
        Answer::End => (theme.red, theme.red_soft),
    };
    div()
        .id(SharedString::from(answer.title.clone()))
        .debug_selector(|| format!("{:?}", answer.answer))
        .h(px(36.))
        .px(px(15.))
        .flex()
        .items_center()
        .rounded(px(9.))
        .border_2()
        .border_color(match is_at {
            true => theme.accent,
            false => gpui::transparent_black(),
        })
        .bg(background)
        .text_color(colour)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .child(answer.title.clone())
        .on_click(once(move |window, cx| run(command.clone(), window, cx)))
}
