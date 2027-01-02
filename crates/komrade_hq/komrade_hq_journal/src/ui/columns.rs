//! The line that says what each column has. Who, What and Where drop the choices of what is listed.

use std::rc::Rc;

use gpui::{Div, Stateful, div, prelude::*, px};
use komrade_hq_theme::drop_down::{DropDown, DropDownDid, DropDownLine};
use komrade_hq_theme::{Icon, Theme};

use super::{Cells, JournalPane, Room, Run, Without, cells, sign_as_drawn};
use crate::filter::{Choice, Column, Menu};
use crate::state::{JournalCommand, JournalView};
use crate::words;

pub(super) fn names(
    pane: &JournalPane,
    view: &JournalView,
    room: Room,
    theme: &Theme,
    run: &Run,
) -> Div {
    let column = |of: Column| {
        let menu = view.menu.as_ref().filter(|it| it.column == of);
        div()
            .relative()
            .child(name(view, of, menu.is_some(), theme, run))
            .children(menu.map(|it| drop_down(pane, view, it, theme, run)))
    };
    let columns = Cells {
        time: div().child("Time"),
        who: column(Column::Who),
        icon: div(),
        what: column(Column::What),
        pull_request: div(),
        place: Some(column(Column::Where)),
    };
    let chosen = view.filter.chosen(Column::Where);
    let menu = view.menu.as_ref().map(|it| it.column);
    let without = match (chosen, menu) {
        // The list is filtered by it, or its menu drops from it.
        (Some(_), _) | (None, Some(Column::Where)) => Without::Nothing,
        (None, Some(Column::Who | Column::What) | None) => Without::Where,
    };
    cells(div(), columns, room, without)
        .border_color(theme.line)
        .text_size(theme.small_size)
        .text_color(theme.faint)
}

/// The name of a column, or what I chose of it.
fn name(view: &JournalView, of: Column, is_open: bool, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let column = words::column(of);
    let chosen = view.filter.chosen(of);
    let colour = match (&chosen, is_open) {
        (Some(_), _) => theme.accent_text,
        (None, true) => theme.text,
        (None, false) => theme.faint,
    };
    let text = theme.text;
    div()
        .id(column)
        .debug_selector(move || format!("column:{column}"))
        .flex()
        .items_center()
        .gap(px(4.))
        .cursor_pointer()
        .text_color(colour)
        .when(chosen.is_none(), |it| {
            it.hover(move |style| style.text_color(text))
        })
        .on_click(move |_, window, cx| run(JournalCommand::OpenMenu(of), window, cx))
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(chosen.map_or_else(|| column.to_owned(), |it| words::choice(&it))),
        )
        .child(Icon::ChevronDown.in_colour(colour).flex_none())
}

fn drop_down(
    pane: &JournalPane,
    view: &JournalView,
    menu: &Menu,
    theme: &Theme,
    run: &Run,
) -> DropDown {
    let chosen = view.filter.chosen(menu.column);
    let lines = menu.lines.iter().enumerate();
    let lines = lines.map(|(at, choice)| DropDownLine {
        icon: match choice {
            Some(Choice::What(topic)) => Some(sign_as_drawn(words::sign_of(*topic), theme)),
            Some(Choice::Who(_) | Choice::Where(_)) | None => None,
        },
        says: match choice {
            Some(choice) => words::choice(choice).into(),
            None => words::any(menu.column).into(),
        },
        is_at: at == menu.at,
        is_chosen: *choice == chosen,
    });
    let run = Rc::clone(run);
    DropDown::new(lines.collect(), &pane.menu_lines, move |did, window, cx| {
        let command = match did {
            DropDownDid::Chose(line) => JournalCommand::PressLine(line),
            DropDownDid::Closed => JournalCommand::CloseMenu,
        };
        run(command, window, cx);
    })
}
