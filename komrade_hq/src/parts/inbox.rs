//! The inbox: the groups of review with their rows, as a narrow list, and where it was learned from.

use chrono::FixedOffset;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, HighlightStyle, Hsla, IntoElement,
    SharedString, Stateful, StyledText, Svg, Window, div, prelude::*, px,
};
use gpui_component::input::{Enter, Escape, Input, MoveDown};
use komrade_hq_state::{
    ChecksMark, Command, Connection, Empty, Filter, GroupView, Guide, InboxView, RowIcon, RowView,
    View,
};
use komrade_review_client::Timestamp;

use super::bits::{Choice, chip, nothing};
use crate::icons::Icon;
use crate::theme::Theme;
use crate::window::HqWindow;
use crate::words;

/// The width of the inbox of the mockup.
pub(crate) const WIDTH: f32 = 330.;

/// The height of a row of the inbox of the mockup.
const ROW_HEIGHT: f32 = 34.;

/// The width of one column of the tree before a row.
const GUIDE_WIDTH: f32 = 14.;

/// Where a line of the tree runs inside its column, from the left.
const GUIDE_LINE: f32 = 6.;

pub(crate) fn inbox(
    window: &HqWindow,
    view: &View,
    theme: &Theme,
    now: Timestamp,
    zone: FixedOffset,
    cx: &mut Context<HqWindow>,
) -> impl IntoElement {
    let inbox = &view.inbox;
    let moment = |at: Timestamp| words::moment(at, now, zone);
    let notice = window.socket().and_then(|socket| {
        words::notice(
            view.connection,
            view.as_of.map(moment).as_deref(),
            &socket.display().to_string(),
        )
    });
    let rows = div()
        .id("rows")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(window.rows())
        .children(inbox.groups.iter().flat_map(|group| {
            let header = group
                .title
                .as_ref()
                .map(|title| group_header(group, title, theme).into_any_element());
            let rows = group
                .rows
                .iter()
                .map(|row| self::row(row, theme, cx).into_any_element());
            header.into_iter().chain(rows).collect::<Vec<AnyElement>>()
        }));
    div()
        .w(px(WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .bg(theme.panel)
        .border_r_1()
        .border_color(theme.line)
        .child(head(inbox, theme, cx))
        .children(inbox.search.is_some().then(|| search(window, theme, cx)))
        .children(notice.map(|notice| self::notice(notice, view.connection, theme)))
        .child(match inbox.empty {
            None => rows.into_any_element(),
            Some(Empty::NoRows) => {
                nothing("Nothing in the inbox", "Its sources say why.", theme).into_any_element()
            }
            Some(Empty::NoneKept) => nothing(
                "No row is listed",
                "The search and the view keep none.",
                theme,
            )
            .into_any_element(),
        })
        .child(sources(inbox, theme, now, zone))
}

/// The head of the list: its name, its two views, and the search.
fn head(inbox: &InboxView, theme: &Theme, cx: &mut Context<HqWindow>) -> impl IntoElement {
    let searching = inbox.search.is_some();
    let choice = |filter: Filter| {
        if inbox.filter == filter {
            Choice::InEffect
        } else {
            Choice::Offered
        }
    };
    div()
        .h(px(40.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .border_b_1()
        .border_color(theme.line)
        .child(div().font_weight(FontWeight::SEMIBOLD).child("Inbox"))
        .child(
            chip(format!("All {}", inbox.all), choice(Filter::All), theme)
                .id("show-all")
                .cursor_pointer()
                .on_click(show(Filter::All, cx)),
        )
        .child(
            chip(
                format!("Pull requests {}", inbox.with_pull_request),
                choice(Filter::PullRequests),
                theme,
            )
            .id("show-pull-requests")
            .cursor_pointer()
            .on_click(show(Filter::PullRequests, cx)),
        )
        .child(
            div()
                .id("search-the-inbox")
                .ml_auto()
                .w(px(26.))
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .border_1()
                .cursor_pointer()
                .map(|button| {
                    if searching {
                        button.bg(theme.select).border_color(theme.line_2)
                    } else {
                        button.border_color(gpui::transparent_black())
                    }
                })
                .child(Icon::Search.in_colour(if searching { theme.text } else { theme.muted }))
                .on_click(cx.listener(|window, _, gpui_window, cx| {
                    window.command(Command::OpenSearch, gpui_window, cx);
                })),
        )
}

/// What a click on the view `filter` does.
fn show(
    filter: Filter,
    cx: &mut Context<HqWindow>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |window: &mut HqWindow, _, gpui_window, cx| {
        window.command(Command::Show { filter }, gpui_window, cx);
    })
}

/// The search field. The keys that leave it are the state's: it says what each of them does.
fn search(window: &HqWindow, theme: &Theme, cx: &mut Context<HqWindow>) -> impl IntoElement {
    let leave = |key: &'static str,
                 window: &mut HqWindow,
                 gpui_window: &mut Window,
                 cx: &mut Context<HqWindow>| {
        if window.key(key, gpui_window, cx) {
            cx.stop_propagation();
        }
    };
    div()
        .h(px(ROW_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(12.))
        .border_b_1()
        .border_color(theme.line)
        .capture_action(cx.listener(move |window, _: &Escape, gpui_window, cx| {
            leave("escape", window, gpui_window, cx);
        }))
        .capture_action(cx.listener(move |window, _: &Enter, gpui_window, cx| {
            leave("enter", window, gpui_window, cx);
        }))
        .capture_action(cx.listener(move |window, _: &MoveDown, gpui_window, cx| {
            leave("down", window, gpui_window, cx);
        }))
        .child(Icon::Search.in_colour(theme.muted))
        .child(
            div().flex_1().min_w_0().child(
                Input::new(window.search())
                    .appearance(false)
                    .bordered(false),
            ),
        )
}

/// What stands above an inbox that is not live.
fn notice(notice: String, connection: Connection, theme: &Theme) -> impl IntoElement {
    let (colour, soft) = match connection {
        Connection::Live | Connection::Connecting => (theme.orange, theme.orange_soft),
        Connection::NoDaemon | Connection::NotServed => (theme.red, theme.red_soft),
    };
    div()
        .flex_none()
        .px(px(12.))
        .py(px(8.))
        .border_b_1()
        .border_color(theme.line)
        .bg(soft)
        .text_size(theme.small_size)
        .text_color(colour)
        .child(notice)
}

fn group_header(group: &GroupView, title: &str, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .pt(px(7.))
        .pb(px(5.))
        .px(px(12.))
        .bg(theme.panel_2)
        .border_b_1()
        .border_color(theme.line)
        .text_size(px(12.5))
        .text_color(theme.text_2)
        .font_weight(FontWeight::MEDIUM)
        .child(
            div()
                .size(px(8.))
                .flex_none()
                .rounded(px(2.))
                .bg(theme.group_mark(&group.id)),
        )
        .child(title.to_owned())
        .child(
            div()
                .text_color(theme.muted)
                .font_weight(FontWeight::NORMAL)
                .child(format!("· {}", group.rows.len())),
        )
}

fn row(row: &RowView, theme: &Theme, cx: &mut Context<HqWindow>) -> Stateful<Div> {
    let name = row.id.clone();
    let title_colour = if row.selected {
        theme.text
    } else {
        theme.text_2
    };
    div()
        .id(SharedString::from(format!("row:{}", row.id)))
        .relative()
        .h(px(ROW_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(12.))
        .border_b_1()
        .border_color(theme.line)
        .cursor_pointer()
        .map(|this| {
            if row.selected {
                this.bg(theme.select).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(2.))
                        .bg(theme.accent),
                )
            } else {
                this.hover(|style| style.bg(theme.hover))
            }
        })
        .on_click(cx.listener(move |window, _, gpui_window, cx| {
            window.command(Command::SelectRow { row: name.clone() }, gpui_window, cx);
        }))
        .children(row.guides.iter().map(|guide| self::guide(*guide, theme)))
        .child(
            div()
                .w(px(14.))
                .flex_none()
                .children(row_icon(row.icon, theme)),
        )
        .child(
            div()
                .min_w(px(34.))
                .flex_none()
                .whitespace_nowrap()
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .children(row.number.map(|number| format!("#{number}"))),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(title_colour)
                .child(title(row, theme)),
        )
        .children(row.badges.iter().map(|badge| {
            div()
                .flex_none()
                .text_size(theme.fine_size)
                .text_color(theme.faint)
                .child(badge.clone())
        }))
        .children(
            (row.session.is_some() && row.icon != RowIcon::Session)
                .then(|| Icon::Session.in_colour(theme.muted)),
        )
        .children(row.checks.map(|mark| {
            let colour = match mark {
                ChecksMark::Passed => theme.green,
                ChecksMark::Running => theme.yellow,
                ChecksMark::Failed => theme.red,
            };
            checks_icon(mark, colour)
        }))
}

/// The title of a row, and after it, quieter, the title of its pull request when the row is not called by it.
fn title(row: &RowView, theme: &Theme) -> StyledText {
    let Some(detail) = &row.detail else {
        return StyledText::new(row.title.clone());
    };
    let text = format!("{}  {detail}", row.title);
    let quiet = HighlightStyle {
        color: Some(theme.muted),
        ..HighlightStyle::default()
    };
    let detail = row.title.len()..text.len();
    StyledText::new(text).with_highlights([(detail, quiet)])
}

/// One column of the tree before a row: the line that comes down from the row above, and the one that goes to
/// the row.
fn guide(guide: Guide, theme: &Theme) -> Div {
    let line = || div().absolute().bg(theme.line_2);
    let half = ROW_HEIGHT / 2.;
    let down = |height: f32| line().left(px(GUIDE_LINE)).top_0().w(px(1.)).h(px(height));
    let across = || {
        line()
            .left(px(GUIDE_LINE))
            .top(px(half))
            .w(px(GUIDE_WIDTH - GUIDE_LINE))
            .h(px(1.))
    };
    let column = div()
        .relative()
        .w(px(GUIDE_WIDTH))
        .h(px(ROW_HEIGHT))
        .flex_none();
    match guide {
        Guide::Branch => column.child(down(ROW_HEIGHT)).child(across()),
        Guide::LastBranch => column.child(down(half)).child(across()),
        Guide::Pass => column.child(down(ROW_HEIGHT)),
        Guide::Blank => column,
    }
}

/// The icon that says what a row is, or none for a row with nothing to say it by.
pub(crate) fn row_icon(icon: RowIcon, theme: &Theme) -> Option<Svg> {
    match icon {
        RowIcon::PullRequest => Some(Icon::PullRequest.in_colour(theme.green)),
        RowIcon::Draft => Some(Icon::Draft.in_colour(theme.muted)),
        RowIcon::Session => Some(Icon::Session.in_colour(theme.muted)),
        RowIcon::Branch => Some(Icon::Branch.in_colour(theme.muted)),
        RowIcon::Worktree => Some(Icon::File.in_colour(theme.muted)),
        RowIcon::Plain => None,
    }
}

pub(crate) fn checks_icon(mark: ChecksMark, colour: Hsla) -> Svg {
    let icon = match mark {
        ChecksMark::Passed => Icon::Check,
        ChecksMark::Running => Icon::Running,
        ChecksMark::Failed => Icon::Failed,
    };
    icon.in_colour(colour)
}

/// Where the inbox was learned from, each source with how current it is.
fn sources(
    inbox: &InboxView,
    theme: &Theme,
    now: Timestamp,
    zone: FixedOffset,
) -> impl IntoElement {
    div()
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
}
