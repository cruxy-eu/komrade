//! The strip: everything about the selected row that is not code, on one line.

use std::rc::Rc;

use gpui::{Div, FontWeight, IntoElement, SharedString, div, prelude::*, px};
use komrade_hq_theme::bits::{prop, toned_prop};
use komrade_hq_theme::{Icon, Theme};
use komrade_review_api::Concern;

use super::Run;
use super::list::{checks_icon, row_icon};
use crate::state::InboxCommand;
use crate::view::{ChecksMark, ChecksView, Strip, StripChoice};
use crate::words;

/// The strip of the selected row, or an empty one while no row is selected.
/// A click on its session opens that session, through `run`.
pub fn strip(strip: Option<&Strip>, theme: &Theme, run: &Run) -> impl IntoElement + use<> {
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
    let is_one_of_several = !strip.switch.is_empty();
    bar.children(row_icon(strip.icon, theme))
        .children(is_one_of_several.then(|| switch(&strip.switch, theme, run)))
        .children(
            strip
                .number
                .as_ref()
                .filter(|_| !is_one_of_several)
                .map(|number| {
                    div()
                        .flex_none()
                        .text_color(theme.muted)
                        .child(number.clone())
                }),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(strip.title.clone()),
        )
        .children(strip.full_title.as_ref().map(|full_title| {
            div()
                .flex_none()
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(full_title.clone())
        }))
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
            let run = Rc::clone(run);
            div()
                .id("open-session")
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
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover).text_color(theme.text))
                .on_click(move |_, window, cx| run(InboxCommand::OpenSession, window, cx))
                .child(Icon::Session.in_colour(theme.muted))
                .child(session.name.clone())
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
                // It gets the room that is left, so the title is not cut off for it.
                .flex_1()
                .min_w_0()
                .text_right()
                .truncate()
                .font_family(theme.mono.clone())
                .text_size(theme.fine_size)
                .text_color(theme.faint)
                .child(worktree.clone())
        }))
}

/// The repositories of the tile, to choose the one that is shown.
fn switch(choices: &[StripChoice], theme: &Theme, run: &Run) -> Div {
    div()
        .flex()
        .flex_none()
        .border_1()
        .border_color(theme.line_2)
        .rounded(px(6.))
        .overflow_hidden()
        .children(choices.iter().map(|choice| {
            let run = Rc::clone(run);
            let row = choice.row.clone();
            div()
                .id(SharedString::from(format!("switch:{}", choice.row)))
                .px(px(10.))
                .py(px(3.))
                .text_size(theme.small_size)
                .whitespace_nowrap()
                .cursor_pointer()
                .map(|this| match choice.opened {
                    true => this.bg(theme.select).text_color(theme.text),
                    false => this.text_color(theme.muted),
                })
                .on_click(move |_, window, cx| {
                    run(InboxCommand::SelectRow { row: row.clone() }, window, cx);
                })
                .child(choice.label.clone())
        }))
}

fn checks_prop(checks: ChecksView, theme: &Theme) -> Div {
    let (colour, soft) = match checks.mark {
        ChecksMark::Passed => (theme.green, theme.green_soft),
        ChecksMark::Running => (theme.orange, theme.orange_soft),
        ChecksMark::Failed => (theme.red, theme.red_soft),
        ChecksMark::NoChecks => (theme.muted, theme.raised),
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
