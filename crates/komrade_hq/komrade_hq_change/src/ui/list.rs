//! The list of the stamps, over the code, and the button that opens it.

use std::rc::Rc;

use gpui::{
    AnyElement, Div, Entity, FontWeight, IntoElement, MouseButton, ScrollHandle, SharedString,
    Stateful, div, prelude::*, px,
};
use gpui_component::input::{Textarea, TextareaState};
use komrade_hq_theme::bits::kbd;
use komrade_hq_theme::{Icon, Theme};
use komrade_kernel::SessionId;

use super::diff::Mouse;
use super::stamps::{asks, colour_of, cut};
use super::{Run, ring};
use crate::list::{
    ListAt, ListCommand, ListRow, Picked, RowPlace, RowStands, StampList, StampRow, StampsView,
};
use crate::state::{ChangeCommand, RingOn};
use crate::view::Fold;
use crate::words;

const WIDTH: f32 = 560.;

/// How much of the height of the code it takes at most.
const TALLEST: f32 = 0.8;

/// How much a row says of the code, and of my words, in characters.
const LONGEST_CODE: usize = 60;
const LONGEST_WORDS: usize = 300;

/// The button in the head of Changes that opens the list, with the number of those that were not sent. None when there is
/// nothing in it.
pub(super) fn button(stamps: &StampsView, theme: &Theme, run: &Run) -> Option<Stateful<Div>> {
    if !stamps.are_there {
        return None;
    }
    let run = Rc::clone(run);
    let count = (stamps.not_sent > 0).then(|| {
        div()
            .debug_selector(|| "stamps-not-sent".to_owned())
            .px(px(6.))
            .rounded(px(8.))
            .bg(theme.accent)
            .text_color(theme.bg)
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(stamps.not_sent.to_string())
    });
    let on_their_way = (stamps.on_their_way > 0).then(|| {
        div()
            .debug_selector(|| "stamps-on-their-way".to_owned())
            .text_size(theme.small_size)
            .text_color(theme.faint)
            .child(words::on_their_way(stamps.on_their_way))
    });
    let answered = (stamps.answered > 0).then(|| {
        div()
            .debug_selector(|| "stamps-answered".to_owned())
            .text_color(theme.accent_text)
            .child(words::answered(stamps.answered))
    });
    Some(
        div()
            .id("stamps")
            .debug_selector(|| "stamps".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .text_color(theme.muted)
            .hover(|it| it.text_color(theme.text))
            .on_click(move |_, window, cx| {
                run(ChangeCommand::InTheList(ListCommand::Toggle), window, cx);
            })
            .child(words::STAMPS)
            .children(count)
            .children(on_their_way)
            .children(answered),
    )
}

/// The list over the code, at the right of it. A click next to it closes it.
pub(super) fn list(
    list: &StampList,
    field: &Entity<TextareaState>,
    scroll: &ScrollHandle,
    mouse: &Rc<Mouse>,
    theme: &Theme,
    run: &Run,
) -> Div {
    let rows = list.rows.iter().enumerate();
    let rows = rows.map(|(at, row)| {
        let is_here = list.at == Some(at);
        match row {
            ListRow::Change(name) => div()
                .px(px(14.))
                .pt(px(10.))
                .pb(px(2.))
                .text_size(theme.small_size)
                .text_color(theme.faint)
                .child(name.clone())
                .into_any_element(),
            ListRow::Stamp(row) => {
                let field = list.writes_in(row).then_some(field);
                let opens = ring::opens(mouse, theme, run, {
                    let (change, thread) = (row.change.clone(), row.thread);
                    move |_| RingOn::Row {
                        change: change.clone(),
                        thread,
                    }
                });
                stamp(row, is_here, field, theme, run)
                    .on_mouse_down(MouseButton::Right, opens)
                    .into_any_element()
            }
            ListRow::Resolved { count, fold } => resolved(*count, *fold, is_here, theme, run),
        }
    });
    let closes = Rc::clone(run);
    let panel = div()
        .debug_selector(|| "the-stamps".to_owned())
        .occlude()
        .w(px(WIDTH))
        .max_w_full()
        .max_h(gpui::relative(TALLEST))
        .flex()
        .flex_col()
        .rounded(px(10.))
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.overlay)
        .shadow_lg()
        .text_size(theme.text_size)
        .text_color(theme.text)
        .child(
            div()
                .id("rows-of-the-stamps")
                .flex_1()
                .min_h_0()
                .py(px(6.))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .children(rows),
        )
        .child(foot(list, theme, run));
    div()
        .absolute()
        .inset_0()
        .occlude()
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            closes(ChangeCommand::InTheList(ListCommand::Close), window, cx);
        })
        .on_mouse_up(MouseButton::Right, ring::let_go(run))
        .flex()
        .flex_col()
        .items_end()
        .pt(px(48.))
        .px(px(24.))
        .pb(px(24.))
        .child(panel.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
}

/// What a row looks like, whatever it is.
fn entry(id: String, is_here: bool, at: ListAt, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let raised = theme.raised;
    let named = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || named)
        .mx(px(6.))
        .px(px(8.))
        .py(px(6.))
        .rounded(px(6.))
        .cursor_pointer()
        .map(|it| match is_here {
            true => it.bg(theme.select),
            false => it.hover(move |it| it.bg(raised)),
        })
        .on_click(move |_, window, cx| {
            let command = ListCommand::ChooseAt(at.clone());
            run(ChangeCommand::InTheList(command), window, cx);
        })
}

/// The stamp, the part it is on and how it stands, with the place and my words under it, and the answer when the code has no
/// line for that: the whole of it on the row I am at. `field` is there while I change my words.
fn stamp(
    row: &StampRow,
    is_here: bool,
    field: Option<&Entity<TextareaState>>,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let at = ListAt::Thread {
        change: row.change.clone(),
        thread: row.thread,
    };
    let colour = colour_of(asks(row.kind), theme);
    let (letter, word) = words::kind(row.kind);
    let quiet = match row.stands {
        RowStands::NotSent | RowStands::HoldsUp | RowStands::Answered => 1.,
        RowStands::OnItsWay
        | RowStands::Sent
        | RowStands::ReplyNotSent
        | RowStands::ReplyOnItsWay => 0.7,
        RowStands::ResolvedByMe | RowStands::ResolvedBy(_) | RowStands::ResolvedItself => 0.5,
    };
    let square = div()
        .size(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(colour.opacity(quiet))
        .text_color(theme.bg)
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(letter);
    let stands = words::stands(&row.stands).map(|stands| {
        let says = div().flex_none().text_size(theme.small_size);
        match row.stands {
            RowStands::HoldsUp => says.text_color(theme.red).child(stands),
            RowStands::Answered => says.text_color(theme.accent_text).child(stands),
            RowStands::NotSent
            | RowStands::OnItsWay
            | RowStands::Sent
            | RowStands::ReplyNotSent
            | RowStands::ReplyOnItsWay
            | RowStands::ResolvedByMe
            | RowStands::ResolvedBy(_)
            | RowStands::ResolvedItself => says.text_color(theme.faint).child(stands),
        }
    });
    let again = row.stands.is_resolved().then(|| {
        let run = Rc::clone(run);
        let at = at.clone();
        let named = format!("again:{}", row.number);
        div()
            .id(SharedString::from(named.clone()))
            .debug_selector(move || named)
            .flex_none()
            .text_size(theme.small_size)
            .text_color(theme.accent_text)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                let command = ListCommand::AskAgain(at.clone());
                run(ChangeCommand::InTheList(command), window, cx);
            })
            .child(words::OPEN_AGAIN)
    });
    let first = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(square)
        .children((!word.is_empty()).then(|| {
            div()
                .flex_none()
                .text_color(colour.opacity(quiet))
                .child(word)
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(theme.mono.clone())
                .text_size(theme.small_size)
                .text_color(theme.text_2.opacity(quiet))
                .map(|it| match row.place {
                    RowPlace::At(_) | RowPlace::NotKnown | RowPlace::DiffTooLarge => it,
                    RowPlace::Outdated | RowPlace::Gone => it.line_through(),
                })
                .child(cut(&row.code, LONGEST_CODE)),
        )
        .children(stands)
        .children(again);
    let place = div()
        .pl(px(26.))
        .flex()
        .gap(px(8.))
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(words::place_of_a_row(row)),
        )
        .child(div().flex_none().child(words::number_of_a_row(row)));
    let mine = match field {
        Some(field) => Some(
            div()
                .debug_selector(|| "my-words-in-the-list".to_owned())
                .ml(px(26.))
                .mt(px(4.))
                .rounded(px(6.))
                .border_1()
                .border_color(theme.accent)
                .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .child(Textarea::new(field).appearance(false).bordered(false)),
        ),
        None => row.words.as_ref().map(|words| {
            div()
                .pl(px(26.))
                .text_color(theme.text.opacity(quiet))
                .child(cut(words.as_str(), LONGEST_WORDS))
        }),
    };
    let answer = row.answer.as_ref().map(|answer| {
        let answer = match is_here {
            true => SharedString::from(answer.as_str().to_owned()),
            false => cut(answer.as_str(), LONGEST_WORDS),
        };
        div()
            .debug_selector(|| "the-answer-in-the-list".to_owned())
            .ml(px(26.))
            .mt(px(4.))
            .pl(px(8.))
            .border_l_2()
            .border_color(colour)
            .text_color(theme.text_2)
            .child(answer)
    });
    entry(format!("stamp:{}", row.number), is_here, at, theme, run)
        .child(first)
        .child(place)
        .children(mine)
        .children(answer)
}

/// The line that what is resolved is under.
fn resolved(count: usize, fold: Fold, is_here: bool, theme: &Theme, run: &Run) -> AnyElement {
    let chevron = match fold {
        Fold::Expanded => Icon::ChevronDown,
        Fold::Collapsed => Icon::Chevron,
    };
    entry("resolved".to_owned(), is_here, ListAt::Resolved, theme, run)
        .flex()
        .items_center()
        .gap(px(8.))
        .text_color(theme.muted)
        .child(chevron.in_colour(theme.faint).size(px(14.)))
        .child(words::RESOLVED)
        .child(div().text_color(theme.faint).child(count.to_string()))
        .into_any_element()
}

/// Who it goes to, and the button that sends it.
fn foot(list: &StampList, theme: &Theme, run: &Run) -> Div {
    let to_the_workspace = match list
        .sessions
        .iter()
        .any(|(_, picked)| *picked == Picked::Yes)
    {
        true => Picked::No,
        false => Picked::Yes,
    };
    let workspace = list.workspace.as_ref();
    let workspace =
        workspace.map(|it| recipient(it.to_string(), None, to_the_workspace, theme, run));
    let sessions = list.sessions.iter().map(|(session, picked)| {
        let id = Some(session.id.clone());
        recipient(session.name.clone(), id, *picked, theme, run)
    });
    let sends = Rc::clone(run);
    let send = div()
        .id("send-the-stamps")
        .debug_selector(|| "send-the-stamps".to_owned())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(6.));
    let send = match list.can_send {
        true => send
            .cursor_pointer()
            .bg(theme.accent)
            .text_color(theme.bg)
            .on_click(move |_, window, cx| sends(ChangeCommand::Send, window, cx)),
        false => send.bg(theme.raised).text_color(theme.faint),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .px(px(14.))
        .py(px(8.))
        .border_t_1()
        .border_color(theme.line)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .text_size(theme.small_size)
                .text_color(theme.muted)
                .child(match list.workspace {
                    Some(_) => words::SEND_TO,
                    None => words::NOBODY_TO_SEND_TO,
                })
                .children(workspace)
                .children(sessions),
        )
        .child(kbd("⇧T", theme))
        .child(send.child(words::SEND))
}

/// Somebody that it can go to. A click has it go there.
fn recipient(
    name: String,
    session: Option<SessionId>,
    picked: Picked,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let run = Rc::clone(run);
    let named = format!("to:{name}");
    let this = div()
        .id(SharedString::from(named.clone()))
        .debug_selector(move || named)
        .px(px(7.))
        .py(px(1.))
        .rounded(px(5.))
        .border_1()
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            let command = ListCommand::SendTo(session.clone());
            run(ChangeCommand::InTheList(command), window, cx);
        })
        .child(name);
    match picked {
        // A frame in the accent is that of a field with the keys.
        Picked::Yes => this
            .border_color(theme.line_2)
            .bg(theme.raised)
            .text_color(theme.text),
        Picked::No => this
            .border_color(gpui::transparent_black())
            .text_color(theme.muted),
    }
}
