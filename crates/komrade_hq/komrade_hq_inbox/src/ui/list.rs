//! The list: the workspaces under their headings, with the search and the filter above, and where it was learned from.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, Div, FontWeight, Hsla, IntoElement, Stateful, Svg, Window, div,
    prelude::*, px,
};
use gpui_component::input::{Enter, Escape, Input, MoveDown};
use komrade_hq_shell::{Clock, Connection, Focus, Timestamp};
use komrade_hq_theme::bits::nothing;
use komrade_hq_theme::{Icon, Theme};

use super::{Around, InboxPane, Run, tiles};
use crate::Filter;
use crate::commands::command_in;
use crate::state::InboxCommand;
use crate::state::LEFT_OUT;
use crate::view::LeftOut;
use crate::view::{ChecksMark, Empty, InboxView, RowIcon};
use crate::words;

/// The width of the list of the mockup.
pub const WIDTH: f32 = 330.;

/// The height of the line of the two views under the search.
const VIEWS_HEIGHT: f32 = 37.;
/// The height of one line of its words.
const WORDS_HEIGHT: f32 = 22.;

/// The height of the last line of the list.
pub(super) const ROW_HEIGHT: f32 = 34.;

pub(super) fn list(
    pane: &InboxPane,
    top: AnyElement,
    inbox: &InboxView,
    around: Around<'_>,
    width: f32,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let rows = tiles::tiles(&pane.rows, inbox, around, theme, run);
    let notice = notice(around, theme);
    // The notice says it of the daemon, which has the sessions too.
    let sessions_missing = match notice {
        Some(_) => None,
        None => words::sessions_missing(
            around.sessions,
            around.sessions_as_of,
            around.clock.now,
            around.clock.zone,
        ),
    };
    div()
        .relative()
        .w(px(width))
        .flex_none()
        .flex()
        .flex_col()
        .bg(theme.panel)
        .border_r_1()
        .border_color(theme.line)
        .child(top)
        .child(search(pane, inbox, around.focus, theme, run))
        .child(views(inbox, theme, run))
        .children(notice)
        .child(match inbox.empty {
            None => rows.into_any_element(),
            Some(Empty::NoProject) if inbox.groups.is_empty() => {
                nothing(words::NO_PROJECT, &words::what_a_project_is(), theme).into_any_element()
            }
            Some(Empty::LookingForProjects) => {
                nothing(words::LOOKING_FOR_PROJECTS, "", theme).into_any_element()
            }
            Some(Empty::NoRows) => nothing(
                "No workspace is known",
                &words::why_no_row(&inbox.sources),
                theme,
            )
            .into_any_element(),
            // The selected tile is under it, when there is one.
            Some(
                empty @ (Empty::NoProject
                | Empty::NoneAdopted
                | Empty::NothingHere
                | Empty::NoneKept
                | Empty::NothingNeedsMe),
            ) => div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_none()
                        .pt(px(18.))
                        .px(px(18.))
                        .pb(px(8.))
                        .text_size(px(12.5))
                        .text_color(theme.faint)
                        .child(words::empty(empty, inbox.search.as_ref())),
                )
                .child(rows)
                .into_any_element(),
        })
        .children(last_lines(inbox, sessions_missing, around, theme))
}

/// The two views of the list, every workspace and what needs me, and next to them the word that leads to what waits for my
/// answer.
fn views(inbox: &InboxView, theme: &Theme, run: &Run) -> impl IntoElement + use<> {
    let bright = theme.text;
    let view = |id: &'static str, name: &'static str, filter: Filter| {
        div()
            .id(id)
            .flex_none()
            .flex()
            .gap(px(5.))
            .cursor_pointer()
            .hover(move |style| style.text_color(bright))
            .when(inbox.filter == filter, |view| {
                view.text_color(bright).font_weight(FontWeight::MEDIUM)
            })
            .on_click(show(filter, run))
            .child(name)
    };
    let number = |of: usize| {
        (of > 0).then(|| {
            div()
                .font_weight(FontWeight::NORMAL)
                .text_color(theme.accent_text)
                .child(of.to_string())
        })
    };
    let run_hotline = Rc::clone(run);
    // It is no view of the list, so it is never the one that is on.
    let hotline = div()
        .id("show-hotline")
        .flex_none()
        .flex()
        .gap(px(5.))
        .cursor_pointer()
        .hover(move |style| style.text_color(bright))
        .on_click(move |_, window, cx| run_hotline(InboxCommand::OpenHotline, window, cx))
        .child("Hotline")
        .children(number(inbox.hotline));
    div()
        .h(px(VIEWS_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(16.))
        .pt(px(9.))
        .pl(px(18.))
        .pr(px(10.))
        .text_color(theme.muted)
        .child(
            div()
                .flex_1()
                .min_w_0()
                // Of the words that have no room next to the others, the first one goes: from the right, it is the last,
                // and wraps to a line that is not drawn.
                .h(px(WORDS_HEIGHT))
                .overflow_hidden()
                .flex()
                .flex_row_reverse()
                .flex_wrap()
                // The start is the left also in a reversed row.
                .justify_start()
                .items_center()
                .gap(px(16.))
                .child(hotline)
                .child(view("show-inbox", "Inbox", Filter::Inbox).children(number(inbox.need_me)))
                .child(view("show-all", "Workspaces", Filter::All)),
        )
        .child(tiles::plus("start".to_owned(), InboxCommand::StartWork, theme, run).flex_none())
}

/// The last line of the list: what the time filter leaves out. Selecting it and pressing Enter, or clicking it,
/// widens the window one step.
pub(super) fn last_line(left_out: LeftOut, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    div()
        .id(LEFT_OUT)
        .h(px(ROW_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .px(px(12.))
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .cursor_pointer()
        .map(|line| {
            if left_out.selected {
                line.bg(theme.select).text_color(theme.text)
            } else {
                line.hover(|style| style.bg(theme.hover))
            }
        })
        .on_click(move |_, window, cx| {
            run(
                InboxCommand::SelectRow {
                    row: komrade_hq_shell::RowId::new(LEFT_OUT),
                },
                window,
                cx,
            );
            run(InboxCommand::OpenSelected, window, cx);
        })
        .child(words::left_out(left_out))
}

/// What a click on the view `filter` does.
fn show(filter: Filter, run: &Run) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let run = Rc::clone(run);
    move |_, window, cx| run(InboxCommand::Show { filter }, window, cx)
}

/// The search field. The keys that leave it are the keymap's: it says what each of them does.
fn search(
    pane: &InboxPane,
    inbox: &InboxView,
    focus: Focus,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let leave = |key: &'static str| {
        let run = Rc::clone(run);
        let command = command_in(inbox, key, focus);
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
        .mt(px(4.))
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

/// Why the inbox is not live, and how old it is, or nothing while it is. It stands above the cards, or in the main area
/// while the list is hidden.
pub fn notice(around: Around<'_>, theme: &Theme) -> Option<AnyElement> {
    let moment = |at: Timestamp| around.clock.moment(at);
    let notice = komrade_hq_shell::words::notice(
        around.connection,
        around.as_of.map(moment).as_deref(),
        &around.socket?.display().to_string(),
    )?;
    let (colour, soft) = match around.connection {
        Connection::Live | Connection::Connecting => (theme.orange, theme.orange_soft),
        Connection::NoDaemon
        | Connection::NotServed
        | Connection::NotKnown
        | Connection::TooLarge => (theme.red, theme.red_soft),
    };
    let notice = div()
        .flex_none()
        .px(px(12.))
        .py(px(8.))
        .border_b_1()
        .border_color(theme.line)
        .bg(soft)
        .text_size(theme.small_size)
        .text_color(colour)
        .child(notice);
    Some(notice.into_any_element())
}

/// The icon that says what a row is, or none for a row with nothing to say it by.
pub(super) fn row_icon(icon: RowIcon, theme: &Theme) -> Option<Svg> {
    match icon {
        RowIcon::PullRequest => Some(Icon::PullRequest.in_colour(theme.green)),
        RowIcon::Draft => Some(Icon::Draft.in_colour(theme.muted)),
        RowIcon::Session => Some(Icon::Session.in_colour(theme.muted)),
        RowIcon::Branch => Some(Icon::Branch.in_colour(theme.muted)),
        RowIcon::Worktree => Some(Icon::File.in_colour(theme.muted)),
        RowIcon::Plain => None,
    }
}

pub(super) fn checks_icon(mark: ChecksMark, colour: Hsla) -> Svg {
    let icon = match mark {
        ChecksMark::Passed => Icon::Check,
        ChecksMark::Running => Icon::Running,
        ChecksMark::Failed => Icon::Failed,
        ChecksMark::NoChecks => Icon::NoChecks,
    };
    icon.in_colour(colour)
}

/// What stands below the list, or nothing: each source that is not current, why no session is shown, and the sessions
/// that are on no tile.
fn last_lines(
    inbox: &InboxView,
    missing: Option<String>,
    around: Around<'_>,
    theme: &Theme,
) -> Option<impl IntoElement + use<>> {
    let Clock { now, zone } = around.clock;
    let is_waiting = around.sessions == Connection::Connecting && around.sessions_as_of.is_none();
    let missing_colour = if is_waiting {
        theme.faint
    } else {
        theme.orange
    };
    let in_no_row = words::sessions_in_no_row(&inbox.sessions_in_no_row);
    if inbox.sources.is_empty() && missing.is_none() && in_no_row.is_none() {
        return None;
    }
    let lines = div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(12.))
        .py(px(8.))
        .border_t_1()
        .border_color(theme.line)
        .text_size(theme.fine_size)
        .children(inbox.sources.iter().map(|source| {
            div()
                .truncate()
                .text_color(if words::is_old(source) {
                    theme.orange
                } else {
                    theme.faint
                })
                .child(words::source(source, now, zone))
        }))
        .children(missing.map(|missing| div().truncate().text_color(missing_colour).child(missing)))
        .children(in_no_row.map(|line| div().truncate().text_color(theme.faint).child(line)));
    Some(lines)
}
