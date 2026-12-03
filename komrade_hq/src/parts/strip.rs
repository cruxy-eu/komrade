//! The strip: everything about the selected row that is not code, on one line.

use gpui::{Div, FontWeight, IntoElement, div, prelude::*, px};
use komrade_hq_state::{ChecksMark, ChecksView, Strip};
use komrade_review_client::Concern;

use super::bits::{prop, toned_prop};
use super::inbox::{checks_icon, row_icon};
use crate::icons::Icon;
use crate::theme::Theme;
use crate::words;

pub(crate) fn strip(strip: Option<&Strip>, theme: &Theme) -> impl IntoElement {
    let bar = div()
        .h(px(46.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(14.))
        .border_b_1()
        .border_color(theme.line)
        .bg(theme.panel)
        .overflow_hidden();
    let Some(strip) = strip else {
        return bar;
    };
    bar.children(row_icon(strip.icon, theme))
        .children(strip.number.map(|number| {
            div()
                .flex_none()
                .text_color(theme.muted)
                .child(format!("#{number}"))
        }))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(strip.title.clone()),
        )
        .children(strip.checks.map(|checks| checks_prop(checks, theme)))
        .children(strip.draft.then(|| prop(theme).child("draft")))
        .children(strip.concern.map(|concern| concern_prop(concern, theme)))
        .children(strip.branch.as_ref().map(|branch| {
            let named = match &branch.base {
                Some(base) => format!("{} → {base}", branch.branch),
                None => branch.branch.clone(),
            };
            prop(theme)
                .font_family(theme.mono.clone())
                .text_size(theme.fine_size)
                .child(Icon::Branch.in_colour(theme.muted))
                .child(named)
        }))
        .children(strip.stack.map(|stack| {
            prop(theme)
                .child(Icon::Stack.in_colour(theme.text_2))
                .child(words::stack(stack))
        }))
        .children(
            strip
                .badges
                .iter()
                .map(|badge| prop(theme).child(badge.clone())),
        )
        .children(strip.session.as_ref().map(|session| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .px(px(6.))
                .py(px(1.))
                .rounded(px(4.))
                .bg(theme.raised)
                .text_color(theme.text_2)
                .font_family(theme.mono.clone())
                .text_size(theme.fine_size)
                .child(Icon::Session.in_colour(theme.muted))
                .child(session.to_string())
        }))
        .children(strip.author.as_ref().and_then(|author| {
            (strip.concern != Some(Concern::OpenedByMe)).then(|| {
                div()
                    .flex_none()
                    .text_size(theme.small_size)
                    .text_color(theme.muted)
                    .child(format!("by {author}"))
            })
        }))
        .children(strip.worktree.as_ref().map(|worktree| {
            div()
                .ml_auto()
                .min_w_0()
                .truncate()
                .font_family(theme.mono.clone())
                .text_size(theme.fine_size)
                .text_color(theme.faint)
                .child(worktree.clone())
        }))
}

fn checks_prop(checks: ChecksView, theme: &Theme) -> Div {
    let (colour, soft) = match checks.mark {
        ChecksMark::Passed => (theme.green, theme.green_soft),
        ChecksMark::Running => (theme.orange, theme.orange_soft),
        ChecksMark::Failed => (theme.red, theme.red_soft),
    };
    toned_prop(colour, soft, theme)
        .child(checks_icon(checks.mark, colour))
        .child(words::checks(checks))
}

fn concern_prop(concern: Concern, theme: &Theme) -> Div {
    let prop = match concern {
        Concern::AsksMyReview => toned_prop(theme.purple, theme.purple_soft, theme),
        Concern::OpenedByMe => prop(theme),
    };
    prop.child(words::concern(concern))
}
