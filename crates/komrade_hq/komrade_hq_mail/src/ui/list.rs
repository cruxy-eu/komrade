//! The list of safehouses, with its filters and its search above.

use std::rc::Rc;

use gpui::{AnyElement, App, Div, FontWeight, SharedString, Stateful, Window, div, prelude::*, px};
use gpui_component::input::{Enter, Escape, Input, MoveDown};
use komrade_hq_shell::{Focus, bound_to};
use komrade_hq_theme::bits::{HEAD_HEIGHT, icon_button, nothing};
use komrade_hq_theme::{Icon, Theme};
use komrade_kernel::SafehouseId;
use komrade_walkie_talkie_api::LastMessage;

use super::{Around, MailPane, Run, chip, kind, on_one_line, waits};
use crate::commands::FIELD_KEYS;
use crate::state::MailCommand;
use crate::view::{FilterView, ListView, RowView};
use crate::words;

pub(super) fn list(
    pane: &MailPane,
    before: Option<AnyElement>,
    list: &ListView,
    around: Around,
    theme: &Theme,
    run: &Run,
) -> Div {
    let moment = |at| komrade_hq_shell::words::moment(at, around.now, around.zone);
    let as_of = around.as_of.map(moment);
    let notice = words::notice(around.connection, as_of.as_deref());
    let notices = notice.into_iter().chain(list.trouble.clone());
    let older = words::older(list.older);
    let quiet = |text: String| {
        div()
            .px(px(26.))
            .py(px(9.))
            .text_size(theme.small_size)
            .text_color(theme.faint)
            .child(text)
    };
    let unreadable = list.unreadable.iter();
    let unreadable =
        unreadable.map(|id| quiet(format!("{id} cannot be read")).text_color(theme.red));
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(head(before, theme, run))
        .child(filters(list, theme, run))
        .children(
            list.search
                .is_some()
                .then(|| search(pane, around.focus, theme, run)),
        )
        .children(notices.map(|says| {
            div()
                .flex_none()
                .px(px(14.))
                .py(px(8.))
                .border_b_1()
                .border_color(theme.line)
                .bg(theme.orange_soft)
                .text_size(theme.small_size)
                .text_color(theme.orange)
                .child(says)
        }))
        .child(
            // The selected row is scrolled to by its place among the children, so the rows come first.
            div()
                .id("safehouses")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(&pane.rows)
                .children(list.rows.iter().map(|it| row(it, around, theme, run)))
                .children(unreadable)
                .children(list.empty.map(|empty| {
                    let (line, under) = words::empty(empty);
                    nothing(line, under, theme)
                }))
                .children(older.map(|says| quiet(says.to_owned()))),
        )
}

fn head(before: Option<AnyElement>, theme: &Theme, run: &Run) -> Div {
    let run_search = Rc::clone(run);
    div()
        .h(px(HEAD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .pl(px(if before.is_some() { 0. } else { 14. }))
        .pr(px(10.))
        .children(before)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Walkie Talkie"),
        )
        .child(
            icon_button("search-the-mail", Icon::Search, "Search the mail  /", theme)
                .on_click(move |_, window, cx| run_search(MailCommand::OpenSearch, window, cx)),
        )
}

/// The filters, on a line of their own: next to the name of the place they leave it no room.
fn filters(list: &ListView, theme: &Theme, run: &Run) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .px(px(14.))
        .pb(px(10.))
        .border_b_1()
        .border_color(theme.line)
        .children(list.filters.iter().map(|it| filter(it, theme, run)))
}

fn filter(view: &FilterView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let filter = view.filter;
    let name = words::filter(filter);
    chip(theme)
        .id(name)
        .occlude()
        .cursor_pointer()
        .when(view.is_on, |it| {
            it.border_color(theme.accent)
                .bg(theme.accent_soft)
                .text_color(theme.text)
        })
        .on_click(move |_, window, cx| run(MailCommand::Show { filter }, window, cx))
        .child(format!("{name} {}", view.count))
}

/// The search field. The keys that leave it are the keymap's.
fn search(pane: &MailPane, focus: Focus, theme: &Theme, run: &Run) -> Div {
    let leave = |key: &'static str| {
        let run = Rc::clone(run);
        let command = bound_to(&FIELD_KEYS, key, focus);
        move |window: &mut Window, cx: &mut App| {
            if let Some(command) = command.clone() {
                run(command, window, cx);
                cx.stop_propagation();
            }
        }
    };
    let (escape, enter, down) = (leave("escape"), leave("enter"), leave("down"));
    div()
        .h(px(34.))
        .my(px(6.))
        .mx(px(8.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .pl(px(11.))
        .rounded(px(8.))
        .bg(theme.raised)
        .capture_action(move |_: &Escape, window, cx| escape(window, cx))
        .capture_action(move |_: &Enter, window, cx| enter(window, cx))
        .capture_action(move |_: &MoveDown, window, cx| down(window, cx))
        .child(Icon::Search.in_colour(theme.muted))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&pane.search).appearance(false).bordered(false)),
        )
}

fn row(row: &RowView, around: Around, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let safehouse: SafehouseId = row.id.clone();
    let hover = theme.hover;
    let is_unread = row.unread > 0;
    let others = row.with.iter().filter(|it| **it != row.opened_by.from);
    let who = std::iter::once(&row.opened_by.from).chain(others);
    let who: Vec<String> = who.map(ToString::to_string).collect();
    let (colour, weight) = match is_unread {
        true => (theme.text, FontWeight::SEMIBOLD),
        false => (theme.text_2, FontWeight::NORMAL),
    };
    let last = match &row.last {
        _ if let Some(asks) = &row.asks => {
            Some((Some(asks.kind), on_one_line(asks.subject.as_str())))
        }
        Some(LastMessage::Read { kind, text, .. }) => {
            Some((Some(*kind), on_one_line(text.as_str())))
        }
        Some(LastMessage::Unreadable) => {
            Some((None, "The last message cannot be read.".to_owned()))
        }
        Some(LastMessage::Unknown) | None => None,
    };
    div()
        .id(SharedString::from(format!("safehouse:{}", row.id)))
        .relative()
        .flex_none()
        .pt(px(8.))
        .pb(px(9.))
        .pl(px(26.))
        .pr(px(14.))
        .border_b_1()
        .border_color(theme.line)
        .cursor_pointer()
        .map(|it| match row.is_selected {
            true => it.bg(theme.select).child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(2.))
                    .bg(theme.accent),
            ),
            false => it.hover(move |style| style.bg(hover)),
        })
        .on_click(move |_, window, cx| {
            let safehouse = safehouse.clone();
            run(MailCommand::Choose { safehouse }, window, cx);
        })
        .children(is_unread.then(|| {
            div()
                .absolute()
                .left(px(11.))
                .top(px(15.))
                .size(px(6.))
                .rounded_full()
                .bg(theme.accent)
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(colour)
                        .font_weight(weight)
                        .child(on_one_line(row.subject.as_str())),
                )
                .children(row.waits.then(|| waits("waits for me", theme)))
                .child(div().flex_1())
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(theme.faint)
                        .child(words::when(row.last_at, around.now, around.zone)),
                ),
        )
        .child(
            div()
                .mt(px(1.))
                .truncate()
                .font_family(theme.mono.clone())
                .text_size(px(11.))
                .text_color(theme.faint)
                .child(who.join(", ")),
        )
        .children(last.map(|(of, text)| {
            div()
                .mt(px(2.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(theme.muted)
                .children(of.map(|of| kind(of, theme)))
                .child(div().flex_1().min_w_0().truncate().child(text))
        }))
}
