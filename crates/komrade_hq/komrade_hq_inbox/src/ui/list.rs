//! The inbox: the groups of review with their rows, as a narrow list, and where it was learned from.

use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{
    AnyElement, App, ClickEvent, Div, FontWeight, HighlightStyle, Hsla, IntoElement, SharedString,
    Stateful, StyledText, Svg, Window, div, prelude::*, px,
};
use gpui_component::input::{Enter, Escape, Input, MoveDown};
use komrade_hq_shell::{Connection, Focus, Timestamp, UnreadCounts, command_for};
use komrade_hq_theme::bits::{Choice, chip, menu_choice, menu_title, nothing};
use komrade_hq_theme::{Icon, Theme};

use super::{Around, InboxPane, Run};
use crate::keymap::KEYMAP;
use crate::state::InboxCommand;
use crate::state::LEFT_OUT;
use crate::view::LeftOut;
use crate::view::{
    ChecksMark, DisplayView, Dot, Empty, FolderView, GroupView, Guide, InboxView, LineView,
    RowIcon, RowView,
};
use crate::words;
use crate::{ChangedIn, Filter, Folding, Show};

/// The width of the inbox of the mockup.
pub const WIDTH: f32 = 330.;

/// The height of the line of a folder: lower than a row, as it holds only a name.
const FOLDER_HEIGHT: f32 = 26.;

/// The height of a row of the inbox of the mockup.
const ROW_HEIGHT: f32 = 34.;

/// The width of one column of the tree before a row.
const GUIDE_WIDTH: f32 = 14.;

/// Where a line of the tree runs inside its column, from the left.
const GUIDE_LINE: f32 = 6.;

pub(super) fn list(
    pane: &InboxPane,
    inbox: &InboxView,
    around: Around<'_>,
    more_options: Vec<AnyElement>,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let moment = |at: Timestamp| komrade_hq_shell::words::moment(at, around.now, around.zone);
    let notice = around.socket.and_then(|socket| {
        komrade_hq_shell::words::notice(
            around.connection,
            around.as_of.map(moment).as_deref(),
            &socket.display().to_string(),
        )
    });
    let rows = div()
        .id("rows")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&pane.rows)
        .children(inbox.groups.iter().flat_map(|group| {
            let header = group
                .title
                .as_ref()
                .map(|title| group_header(group, title, theme).into_any_element());
            let rows = group.lines.iter().map(|line| match line {
                LineView::Folder(folder) => self::folder(folder, theme, run).into_any_element(),
                LineView::Row(row) => self::row(row, theme, run).into_any_element(),
            });
            header.into_iter().chain(rows).collect::<Vec<AnyElement>>()
        }))
        .children(
            inbox
                .left_out
                .map(|left_out| last_line(left_out, theme, run)),
        );
    div()
        .relative()
        .w(px(WIDTH))
        .flex_none()
        .flex()
        .flex_col()
        .bg(theme.panel)
        .border_r_1()
        .border_color(theme.line)
        .child(head(inbox, theme, run))
        .children(
            inbox
                .search
                .is_some()
                .then(|| search(pane, around.focus, theme, run)),
        )
        .children(notice.map(|notice| self::notice(notice, around.connection, theme)))
        .child(match inbox.empty {
            None => rows.into_any_element(),
            Some(Empty::NoRows) => {
                nothing("Nothing in the inbox", "Its sources say why.", theme).into_any_element()
            }
            Some(Empty::NoneKept) => div()
                .flex_1()
                .flex()
                .flex_col()
                .child(nothing(
                    "No row is listed",
                    "The search and the view keep none.",
                    theme,
                ))
                .children(
                    inbox
                        .left_out
                        .map(|left_out| last_line(left_out, theme, run)),
                )
                .into_any_element(),
        })
        .child(sources(inbox, theme, around.now, around.zone))
        .children(
            inbox
                .display
                .open
                .then(|| display_options(inbox.display, more_options, theme, run)),
        )
}

/// The head of the list: its name, its two views, and the search.
fn head(inbox: &InboxView, theme: &Theme, run: &Run) -> impl IntoElement + use<> {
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
            chip(
                format!("Unread {}", inbox.unread),
                choice(Filter::Unread),
                theme,
            )
            .id("show-unread")
            .cursor_pointer()
            .on_click(show(Filter::Unread, run)),
        )
        .child(
            chip(format!("All {}", inbox.all), choice(Filter::All), theme)
                .id("show-all")
                .cursor_pointer()
                .on_click(show(Filter::All, run)),
        )
        .child(
            header_button("search-the-inbox", Icon::Search, searching, theme)
                .ml_auto()
                .on_click({
                    let run = Rc::clone(run);
                    move |_, window, cx| run(InboxCommand::OpenSearch, window, cx)
                }),
        )
        .child(
            header_button(
                "display-options",
                Icon::Filter,
                inbox.display.open || inbox.display.lit,
                theme,
            )
            .on_click({
                let run = Rc::clone(run);
                move |_, window, cx| run(InboxCommand::ToggleDisplayOptions, window, cx)
            }),
        )
}

/// The last line of the list: what the time filter leaves out. Selecting it and pressing Enter, or clicking it,
/// widens the window one step.
fn last_line(left_out: LeftOut, theme: &Theme, run: &Run) -> Stateful<Div> {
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

/// A button of the header of the list, with its icon, lit while what it does is in effect.
fn header_button(id: &'static str, icon: Icon, lit: bool, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(26.))
        .h(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .border_1()
        .cursor_pointer()
        .map(|button| {
            if lit {
                button.bg(theme.select).border_color(theme.line_2)
            } else {
                button.border_color(gpui::transparent_black())
            }
        })
        .child(icon.in_colour(if lit { theme.text } else { theme.muted }))
}

/// Whether a value of a line of a menu is the one in effect.
fn choice(in_effect: bool) -> Choice {
    if in_effect {
        Choice::InEffect
    } else {
        Choice::Offered
    }
}

/// The menu of Display options, under the button that opens it: each line a setting of the app, with its values,
/// and after them the lines that the app hands in from the other features.
fn display_options(
    display: DisplayView,
    more: Vec<AnyElement>,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let counts = |counts: UnreadCounts| {
        let run = Rc::clone(run);
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            run(InboxCommand::CountUnread { counts }, window, cx);
        }
    };
    let show = |show: Show| {
        let run = Rc::clone(run);
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            run(InboxCommand::ShowItems { show }, window, cx);
        }
    };
    let changed_in = |changed_in: ChangedIn| {
        let run = Rc::clone(run);
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            run(InboxCommand::ChangeIn { changed_in }, window, cx);
        }
    };
    let options = display.options;
    let window_choices = [
        ("changed-in-last-day", ChangedIn::LastDay),
        ("changed-in-last-week", ChangedIn::LastWeek),
        ("changed-in-last-month", ChangedIn::LastMonth),
        ("changed-in-any-time", ChangedIn::AnyTime),
    ]
    .map(|(id, value)| {
        menu_choice(
            id,
            words::changed_in(value),
            choice(options.changed_in == value),
            theme,
        )
        .on_click(changed_in(value))
    });
    div()
        .absolute()
        .top(px(40.))
        .right(px(8.))
        .w(px(250.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(8.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.panel_2)
        .text_size(theme.small_size)
        .child(menu_title("Changed in", theme))
        .children(window_choices)
        .child(menu_title("Unread counts", theme))
        .child(
            menu_choice(
                "unread-counts-pushed",
                words::unread_counts(UnreadCounts::Pushed),
                choice(options.unread_counts == UnreadCounts::Pushed),
                theme,
            )
            .on_click(counts(UnreadCounts::Pushed)),
        )
        .child(
            menu_choice(
                "unread-counts-here",
                words::unread_counts(UnreadCounts::Here),
                choice(options.unread_counts == UnreadCounts::Here),
                theme,
            )
            .on_click(counts(UnreadCounts::Here)),
        )
        .child(menu_title("Show", theme))
        .child(
            menu_choice(
                "show-everything",
                words::show(Show::Everything),
                choice(options.show == Show::Everything),
                theme,
            )
            .on_click(show(Show::Everything)),
        )
        .child(
            menu_choice(
                "show-with-pull-request",
                words::show(Show::WithPullRequest),
                choice(options.show == Show::WithPullRequest),
                theme,
            )
            .on_click(show(Show::WithPullRequest)),
        )
        .children(more)
}

/// What a click on the view `filter` does.
fn show(filter: Filter, run: &Run) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let run = Rc::clone(run);
    move |_, window, cx| run(InboxCommand::Show { filter }, window, cx)
}

/// The search field. The keys that leave it are the keymap's: it says what each of them does.
fn search(pane: &InboxPane, focus: Focus, theme: &Theme, run: &Run) -> impl IntoElement + use<> {
    let leave = |key: &'static str| {
        let run = Rc::clone(run);
        move |window: &mut Window, cx: &mut App| {
            if let Some(command) = command_for(&KEYMAP, key, focus) {
                run(command, window, cx);
                cx.stop_propagation();
            }
        }
    };
    let (escape, enter, down) = (leave("escape"), leave("enter"), leave("down"));
    div()
        .h(px(ROW_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(12.))
        .border_b_1()
        .border_color(theme.line)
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

/// What stands above an inbox that is not live.
fn notice(notice: String, connection: Connection, theme: &Theme) -> impl IntoElement {
    let (colour, soft) = match connection {
        Connection::Live | Connection::Connecting => (theme.orange, theme.orange_soft),
        Connection::NoDaemon | Connection::NotServed | Connection::NotKnown => {
            (theme.red, theme.red_soft)
        }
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
                .child(format!("· {}", group.count)),
        )
}

/// The line of a folder: its name, above the rows in it, and how many items it holds while it is collapsed.
/// A click on it collapses it or expands it.
fn folder(folder: &FolderView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let chevron = match folder.folding {
        Folding::Expanded => Icon::ChevronDown,
        Folding::Collapsed => Icon::Chevron,
    };
    div()
        .id(SharedString::from(format!(
            "folder:{}:{}",
            folder.id.group,
            folder.id.path.join("/")
        )))
        .h(px(FOLDER_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(12.))
        .border_b_1()
        .border_color(theme.line)
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(|style| style.bg(theme.hover))
        .on_click({
            let run = Rc::clone(run);
            let folder = folder.id.clone();
            move |_, window, cx| {
                let folder = folder.clone();
                run(InboxCommand::ToggleFolder { folder }, window, cx);
            }
        })
        .child(unread_dot(folder.dot, theme))
        .children((0..folder.depth).map(|_| div().w(px(GUIDE_WIDTH)).flex_none()))
        .child(
            div()
                .w(px(14.))
                .flex_none()
                .child(chevron.in_colour(theme.muted)),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(theme.text_2)
                .child(folder.name.clone()),
        )
        .children(
            (folder.folding == Folding::Collapsed)
                .then(|| div().flex_none().child(format!("· {}", folder.items))),
        )
}

/// The first column of a line, with the dot of what is unread.
fn unread_dot(dot: Option<Dot>, theme: &Theme) -> Div {
    let drawn = dot.map(|_| div().size(px(6.)).rounded_full().bg(theme.accent));
    div().w(px(6.)).flex_none().children(drawn)
}

fn row(row: &RowView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let name = row.id.clone();
    let title_colour = if row.selected || row.dot.is_some() {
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
        .on_click({
            let run = Rc::clone(run);
            move |_, window, cx| run(InboxCommand::SelectRow { row: name.clone() }, window, cx)
        })
        .child(unread_dot(row.dot, theme))
        .children(row.guides.iter().map(|guide| self::guide(*guide, theme)))
        .child(
            div()
                .w(px(14.))
                .flex_none()
                .children(row_icon(row.icon, theme)),
        )
        .children(row.number.map(|number| {
            div()
                .min_w(px(34.))
                .flex_none()
                .whitespace_nowrap()
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(format!("#{number}"))
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(title_colour)
                .when(row.dot.is_some(), |title| {
                    title.font_weight(FontWeight::MEDIUM)
                })
                .child(title(row, theme)),
        )
        .children(row.dot.and_then(|dot| dot.new).map(|new| {
            div()
                .flex_none()
                .text_size(theme.fine_size)
                .text_color(theme.accent)
                .child(words::new_commits(new))
        }))
        .children(row.outside.then(|| {
            div()
                .flex_none()
                .text_size(theme.fine_size)
                .text_color(theme.faint)
                .child("older")
        }))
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
    };
    icon.in_colour(colour)
}

/// Where the inbox was learned from, each source with how current it is.
fn sources(
    inbox: &InboxView,
    theme: &Theme,
    now: Timestamp,
    zone: FixedOffset,
) -> impl IntoElement + use<> {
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
