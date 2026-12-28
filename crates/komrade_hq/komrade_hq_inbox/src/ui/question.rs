//! The question whether a workspace ends: what becomes of it, its sessions, what would be lost, and the answers.

use std::rc::Rc;

use gpui::{Div, FontWeight, Hsla, IntoElement, Pixels, Stateful, div, prelude::*, px};
use komrade_hq_theme::bits::once;
use komrade_hq_theme::{Icon, Theme};

use super::Run;
use super::tiles::colour_of;
use crate::ending::{Answer, AnswerView, Held, QuestionCommand, QuestionView};
use crate::state::InboxCommand;
use crate::view::TileSession;

/// How wide it is in a window that has the room.
pub const WIDTH: f32 = 560.;

/// How high the paths are that would be lost before they scroll, so that the answers stay in sight.
const HOLDS_AT_MOST: Pixels = px(240.);

/// What `view` shows, `width` wide.
pub fn question(view: &QuestionView, width: Pixels, theme: &Theme, run: &Run) -> impl IntoElement {
    let says = view.says.iter();
    let sessions = (!view.sessions.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(caption(
                "These sessions end, and what runs in them stops",
                theme,
            ))
            .children(view.sessions.iter().map(|it| session(it, theme)))
    });
    let holds = (!view.holds.is_empty()).then(|| {
        div()
            .id("holds")
            .max_h(HOLDS_AT_MOST)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(12.))
            .rounded(px(8.))
            .bg(theme.panel_2)
            .children(view.holds.iter().map(|it| held(it, theme)))
    });
    let answers = view.answers.iter().enumerate();
    div()
        .w(width)
        .p(px(22.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(view.asks.clone()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .text_color(theme.text_2)
                .children(says.map(|line| div().child(*line))),
        )
        .children(sessions)
        .children(holds)
        .child(
            div()
                .mt(px(6.))
                .flex()
                .justify_end()
                .gap(px(10.))
                .children(answers.map(|(at, it)| answer(it, at == view.at, theme, run))),
        )
}

fn caption(words: &'static str, theme: &Theme) -> Div {
    div()
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .child(words)
}

fn session(session: &TileSession, theme: &Theme) -> Div {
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
}

fn held(held: &Held, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .font_family(theme.mono.clone())
                .text_size(theme.small_size)
                .child(held.path.clone()),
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
        .id(answer.title)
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
        .child(answer.title)
        .on_click(once(move |window, cx| run(command.clone(), window, cx)))
}
