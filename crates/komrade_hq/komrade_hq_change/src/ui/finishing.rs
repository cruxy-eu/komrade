//! The strip under the code in which I finish a review.

use std::rc::Rc;

use gpui::{
    AnyElement, Div, Entity, FontWeight, Hsla, Rems, SharedString, Stateful, div, prelude::*, px,
};
use gpui_component::input::{Textarea, TextareaState};
use komrade_hq_shell::Clock;
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::kbd;
use komrade_review_api::Verdict;

use super::Run;
use crate::finishing::{Along, FinishingCommand, FinishingStage, FinishingView, words};
use crate::state::ChangeCommand;

/// How far its parts are from the edge, as the head of a change is.
const FROM_THE_EDGE: f32 = 24.;

/// How far a field of `gpui_component` has its text from its edge.
const TEXT_IN_A_FIELD: f32 = 10.;

/// How far it has its text from its top and its bottom.
const OVER_TEXT_IN_A_FIELD: f32 = 8.;

/// How high a line in it is.
const LINE_IN_A_FIELD: Rems = Rems(1.25);

/// How far a verdict has its letter from its edge.
const IN_A_PILL: f32 = 8.;

/// The strip. The code keeps what is left of the height.
pub(super) fn strip(
    review: &FinishingView,
    field: &Entity<TextareaState>,
    clock: Clock,
    theme: &Theme,
    run: &Run,
) -> Div {
    let before = review.before.as_ref().map(|before| {
        div()
            .debug_selector(|| "verdict-before".to_owned())
            .text_color(theme.muted)
            .child(words::before(before, clock.now))
    });
    let verdicts = words::VERDICTS.map(|it| verdict(it, &review.stage, theme, run));
    let verdicts = div().flex().items_center().gap(px(8.)).children(verdicts);
    let verdicts = match review.repository.clone() {
        Some(repository) => div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().text_color(theme.muted).child(repository))
            .child(verdicts),
        // The letters are in line with the words, and the one that I chose sticks out.
        None => verdicts.ml(px(-IN_A_PILL)),
    };
    div()
        .debug_selector(|| "finishing".to_owned())
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(FROM_THE_EDGE))
        .py(px(12.))
        .border_t_1()
        .border_color(theme.line_2)
        .text_size(theme.text_size)
        .text_color(theme.text)
        .children(before)
        .children(moved_on(review, theme, run))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(verdicts)
                .child(along(&review.along, theme)),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(12.))
                .child(my_words(review, field, theme))
                .child(finish(&review.stage, theme, run)),
        )
}

fn colour_of(verdict: Verdict, theme: &Theme) -> Hsla {
    match verdict {
        Verdict::Approve => theme.green,
        Verdict::RequestChanges => theme.orange,
        Verdict::Comment => theme.blue,
    }
}

/// A verdict with its key, in its colour once I chose it.
fn verdict(verdict: Verdict, stage: &FinishingStage, theme: &Theme, run: &Run) -> Stateful<Div> {
    let (key, name) = words::verdict(verdict);
    let run = Rc::clone(run);
    let named = format!("verdict:{key}");
    let letter = div()
        .debug_selector(move || format!("letter:{key}"))
        .flex_none();
    let pill = div()
        .id(SharedString::from(named.clone()))
        .debug_selector(move || named)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .px(px(IN_A_PILL))
        .py(px(4.))
        .rounded(px(6.))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            let command = FinishingCommand::Choose { verdict };
            run(ChangeCommand::Finishing(command), window, cx);
        });
    match stage.verdict() == Some(verdict) {
        true => pill
            .bg(theme.raised)
            .child(
                letter.child(
                    kbd(key, theme)
                        .bg(colour_of(verdict, theme))
                        .border_color(colour_of(verdict, theme))
                        .text_color(theme.bg)
                        .font_weight(FontWeight::SEMIBOLD),
                ),
            )
            .child(name),
        false => pill
            .text_color(theme.muted)
            .child(letter.child(kbd(key, theme)))
            .child(name),
    }
}

/// That the change moved on, with what shows it.
fn moved_on(review: &FinishingView, theme: &Theme, run: &Run) -> Option<Div> {
    let (came, shows) = words::moved_on(review.moved_on?);
    let on_what_i_see = words::on_what_i_see(&review.stage);
    let run = Rc::clone(run);
    Some(
        div()
            .debug_selector(|| "moved-on".to_owned())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(div().size(px(6.)).rounded_full().bg(theme.accent))
            .child(came)
            .children(on_what_i_see.map(|it| div().text_color(theme.muted).child(it)))
            .children(shows.map(|shows| {
                div()
                    .id("show-newer")
                    .debug_selector(|| "show-newer".to_owned())
                    .cursor_pointer()
                    .text_color(theme.accent_text)
                    .on_click(move |_, window, cx| {
                        let command = FinishingCommand::ShowNewer;
                        run(ChangeCommand::Finishing(command), window, cx);
                    })
                    .child(shows)
            })),
    )
}

/// What goes along, and to whom.
fn along(along: &Along, theme: &Theme) -> Div {
    let (what, goes) = words::along(along);
    let to = match along {
        Along::Stamps { to, .. } => Some(to.to_string()),
        Along::Nothing | Along::NotKnownYet | Along::Nobody { .. } => None,
    };
    div()
        .debug_selector(|| "goes-along".to_owned())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .text_color(theme.muted)
        .child(div().text_color(theme.text).child(what))
        .child(goes)
        .children(to.map(|to| {
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(6.))
                .border_1()
                .border_color(theme.line_2)
                .text_color(theme.text)
                .child(to)
        }))
}

/// The field while the keys are in it, and else what is in it, with what the keys do under it.
fn my_words(review: &FinishingView, field: &Entity<TextareaState>, theme: &Theme) -> Div {
    let written = review.words.as_str();
    let still = |text: SharedString, colour: Hsla| {
        div()
            .px(px(TEXT_IN_A_FIELD))
            .py(px(OVER_TEXT_IN_A_FIELD))
            .line_height(LINE_IN_A_FIELD)
            .text_color(colour)
            .child(text)
            .into_any_element()
    };
    let (edge, inside): (Hsla, AnyElement) = match &review.stage {
        FinishingStage::Writing { .. } => (
            theme.accent,
            Textarea::new(field)
                .appearance(false)
                .bordered(false)
                .text_size(theme.text_size)
                .into_any_element(),
        ),
        FinishingStage::Choosing { .. }
        | FinishingStage::OnItsWay { .. }
        | FinishingStage::NotKnown { .. } => (
            theme.line_2,
            match written.trim().is_empty() {
                true => still(words::A_FEW_WORDS.into(), theme.faint),
                false => still(written.to_owned().into(), theme.text),
            },
        ),
    };
    let says = match &review.stage {
        FinishingStage::Choosing {
            refused: Some(_), ..
        }
        | FinishingStage::NotKnown { .. } => theme.red,
        FinishingStage::Choosing { refused: None, .. }
        | FinishingStage::Writing { .. }
        | FinishingStage::OnItsWay { .. } => theme.muted,
    };
    div()
        .debug_selector(|| "words-of-the-review".to_owned())
        .flex_1()
        .min_w_0()
        .p(px(4.))
        .rounded(px(8.))
        .border_1()
        .border_color(edge)
        .child(inside)
        .child(
            div()
                .px(px(TEXT_IN_A_FIELD))
                .text_size(theme.small_size)
                .text_color(says)
                .child(words::hint(review)),
        )
        .child(
            div()
                .px(px(TEXT_IN_A_FIELD))
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(words::NO_AGENT_HEARS_IT),
        )
}

/// The button that finishes, once there is a verdict to finish with.
fn finish(stage: &FinishingStage, theme: &Theme, run: &Run) -> Stateful<Div> {
    let button = div()
        .id("finish-the-review")
        .debug_selector(|| "finish-the-review".to_owned())
        .flex_none()
        .px(px(12.))
        .py(px(6.))
        .rounded(px(6.))
        .child(words::FINISH);
    match stage {
        FinishingStage::Choosing { chosen: None, .. } | FinishingStage::OnItsWay { .. } => {
            button.bg(theme.raised).text_color(theme.faint)
        }
        FinishingStage::Choosing {
            chosen: Some(_), ..
        }
        | FinishingStage::Writing { .. }
        | FinishingStage::NotKnown { .. } => {
            let run = Rc::clone(run);
            button
                .cursor_pointer()
                .bg(theme.accent)
                .text_color(theme.bg)
                .on_click(move |_, window, cx| {
                    let command = FinishingCommand::Finish;
                    run(ChangeCommand::Finishing(command), window, cx);
                })
        }
    }
}

/// The button in the head of Changes that opens it.
pub(super) fn button(theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    div()
        .id("review")
        .debug_selector(|| "review".to_owned())
        .flex_none()
        .cursor_pointer()
        .text_color(theme.muted)
        .hover(|it| it.text_color(theme.text))
        .on_click(move |_, window, cx| {
            let command = FinishingCommand::Open;
            run(ChangeCommand::Finishing(command), window, cx);
        })
        .child(words::REVIEW)
}
