//! The narrow list at the left of a question: its two filters, and a row for each question. The table has the same parts.

use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{AnyElement, Div, FontWeight, ScrollHandle, Stateful, div, prelude::*, px};
use komrade_hq_shell::Timestamp;
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::{HEAD_HEIGHT, once};

use super::{Around, LIGHTS, Run, row};
use crate::state::{Filter, QuestionsCommand, QuestionsView, RowIs, RowView, Section};
use crate::words;

const WIDTH: f32 = 300.;

/// How wide it is in a small window, and below which width a window is one.
const SMALL_WIDTH: f32 = 260.;
const SMALL_WINDOW: f32 = 1100.;

pub(super) fn width_in(window: f32) -> f32 {
    if window < SMALL_WINDOW {
        SMALL_WIDTH
    } else {
        WIDTH
    }
}

pub(super) fn list(
    view: &QuestionsView,
    scrolled: &ScrollHandle,
    around: &Around,
    width: f32,
    theme: &Theme,
    run: &Run,
) -> Div {
    let children = children(view, around.now, around.zone);
    let children = children.into_iter().map(|child| match child {
        Child::Group(section, _) => {
            heading(words::section(section).to_owned(), theme).into_any_element()
        }
        Child::Day(day, _) => heading(day, theme).into_any_element(),
        Child::Row(it) => {
            let is_at = view.selected.as_ref() == Some(&it.question.id);
            row::row(it, is_at, view, around, theme, run).into_any_element()
        }
        Child::Older => older(theme, run).into_any_element(),
        Child::Later(count) => later(count, view.is_at_later, theme, run).into_any_element(),
    });
    let children: Vec<AnyElement> = children.collect();
    div()
        .w(px(width))
        .h_full()
        .flex_none()
        .flex()
        .flex_col()
        .bg(theme.panel)
        .border_r_1()
        .border_color(theme.line)
        .child(
            div()
                .h(px(HEAD_HEIGHT))
                .flex_none()
                .flex()
                .items_center()
                .pl(px(LIGHTS))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Hotline"),
        )
        .child(filters(view, theme, run).px(px(8.)).pt(px(4.)))
        .children(faults(view).into_iter().map(|says| fault(says, theme)))
        .child(
            div()
                .id("questions")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(scrolled)
                .px(px(8.))
                .pt(px(10.))
                .pb(px(20.))
                .children(children),
        )
}

pub(super) fn filters(view: &QuestionsView, theme: &Theme, run: &Run) -> Div {
    let filter = |name: &'static str, filter: Filter| -> Stateful<Div> {
        let is_it = view.filter == filter;
        let run = Rc::clone(run);
        let (bright, hover) = (theme.text, theme.hover);
        div()
            .id(name)
            .h(px(28.))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .rounded(px(7.))
            .cursor_pointer()
            .map(|it| match is_it {
                true => it.bg(theme.select).text_color(bright),
                false => it
                    .text_color(theme.muted)
                    .hover(move |style| style.bg(hover)),
            })
            .on_click(move |_, window, cx| run(QuestionsCommand::Show(filter), window, cx))
            .child(name)
    };
    let waits = (view.waits > 0).then(|| {
        div()
            .text_color(theme.accent_text)
            .child(view.waits.to_string())
    });
    div()
        .flex_none()
        .flex()
        .gap(px(4.))
        .child(filter("Open", Filter::Open).children(waits))
        .child(filter("Decided", Filter::Decided))
}

/// What the list has from top to bottom.
pub(super) enum Child<'a> {
    /// So many of this group wait under it.
    Group(Section, usize),
    /// What was decided on a day is under it: so many, when they are all here.
    Day(String, Option<usize>),
    Row(&'a RowView),
    /// More is kept than is here.
    Older,
    /// So many are for later.
    Later(usize),
}

pub(super) fn children(view: &QuestionsView, now: Timestamp, zone: FixedOffset) -> Vec<Child<'_>> {
    let mut before = None;
    let mut group = None;
    let day_of = |it: &RowView| match &it.is {
        RowIs::Decided(ended) => Some(words::day(ended.at, now, zone)),
        RowIs::Open { .. } | RowIs::Left => None,
    };
    let last_day = view.rows.last().and_then(day_of);
    let mut children = Vec::new();
    for it in &view.rows {
        if let Some(day) = day_of(it).filter(|it| before.as_ref() != Some(it)) {
            // The older ones may have more of the last day.
            let is_whole = !view.has_older || last_day.as_ref() != Some(&day);
            let of_it = view
                .rows
                .iter()
                .filter(|it| day_of(it).as_ref() == Some(&day));
            let many = is_whole.then(|| of_it.count());
            children.push(Child::Day(day.clone(), many));
            before = Some(day);
        }
        if let Some(section) = it.section.filter(|it| group != Some(*it)) {
            let of_it = view.rows.iter().filter(|it| it.section == Some(section));
            let waits = of_it.filter(|it| it.is_open()).count();
            children.push(Child::Group(section, waits));
            group = Some(section);
        }
        children.push(Child::Row(it));
    }
    if view.has_older && view.filter == Filter::Decided {
        children.push(Child::Older);
    }
    if view.for_later > 0 {
        children.push(Child::Later(view.for_later));
    }
    children
}

/// Which child of the list has to be in sight for the row that I am at: over the first one is its heading.
pub(super) fn place_of_the_selected(
    view: &QuestionsView,
    now: Timestamp,
    zone: FixedOffset,
) -> Option<usize> {
    let children = children(view, now, zone);
    let at = children.iter().position(|it| match it {
        Child::Row(row) => view.selected.as_ref() == Some(&row.question.id),
        Child::Later(_) => view.is_at_later,
        Child::Group(..) | Child::Day(..) | Child::Older => false,
    })?;
    let is_the_first = !children[..at].iter().any(|it| matches!(it, Child::Row(_)));
    Some(if is_the_first { 0 } else { at })
}

pub(super) fn later(count: usize, is_at: bool, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let (bright, hover) = (theme.text, theme.hover);
    div()
        .id("for-later")
        .flex_none()
        .px(px(10.))
        .py(px(8.))
        .rounded(px(7.))
        .text_size(px(12.))
        .cursor_pointer()
        .map(|it| match is_at {
            true => it.bg(theme.select).text_color(bright),
            false => it
                .text_color(theme.muted)
                .hover(move |style| style.bg(hover)),
        })
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::BringBackTheLater, window, cx);
        }))
        .child(words::for_later(count))
}

/// What I should know of the list that no row of it says.
pub(super) fn faults(view: &QuestionsView) -> Vec<String> {
    let not_kept = view.not_kept.as_deref().map(words::is_not_kept);
    // Without a row the place of the question says it.
    let not_read = view.not_read.clone().filter(|_| !view.rows.is_empty());
    let not_read = not_read.map(|reason| format!("{} {reason}", words::NOT_READ));
    let unreadable = words::unreadable(view.unreadable);
    not_kept
        .into_iter()
        .chain(not_read)
        .chain(unreadable)
        .collect()
}

pub(super) fn fault(says: String, theme: &Theme) -> Div {
    div()
        .flex_none()
        .px(px(18.))
        .pt(px(8.))
        .text_size(px(12.))
        .text_color(theme.orange)
        .child(says)
}

pub(super) fn older(theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let bright = theme.text;
    div()
        .id("older")
        .flex_none()
        .px(px(10.))
        .py(px(10.))
        .text_size(px(12.))
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click(move |_, window, cx| run(QuestionsCommand::ShowOlder, window, cx))
        .child(words::OLDER)
}

fn heading(says: String, theme: &Theme) -> Div {
    div()
        .flex_none()
        .px(px(10.))
        .pt(px(12.))
        .pb(px(6.))
        .text_size(theme.small_size)
        .text_color(theme.faint)
        .child(says)
}
