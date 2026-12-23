//! The menu of the worktrees that are not adopted, at the line of their factory.

use std::rc::Rc;

use gpui::{IntoElement, Pixels, ScrollHandle, Size, div, prelude::*, px};
use komrade_hq_theme::Theme;
use komrade_hq_theme::search_menu::{Lines, MenuInput, OnMenuInput, Place, SearchMenu};

use super::{Run, tiles};
use crate::state::InboxCommand;
use crate::view::{InboxView, WorktreeLine};

/// The menu while it is open and its line is in the list.
pub(super) fn menu(
    menu: &SearchMenu,
    rows: &ScrollHandle,
    inbox: &InboxView,
    window: Size<Pixels>,
    theme: &Theme,
    run: &Run,
) -> Option<impl IntoElement + use<>> {
    let open = inbox.not_adopted.as_ref()?;
    let (top, bottom) = tiles::line_of(rows, inbox, &open.group)?;
    let place = Place {
        left: rows.bounds().left() + px(tiles::ROOM),
        top,
        bottom,
        window,
    };
    let worktrees: Rc<[WorktreeLine]> = open.worktrees.clone().into();
    let on: OnMenuInput = Rc::new({
        let run = Rc::clone(run);
        let worktrees = Rc::clone(&worktrees);
        move |input, window, cx| {
            let command = match input {
                MenuInput::Next => InboxCommand::NextNotAdopted,
                MenuInput::Previous => InboxCommand::PreviousNotAdopted,
                MenuInput::Choose => InboxCommand::ChooseNotAdopted,
                MenuInput::ChooseAt(at) => match worktrees.get(at) {
                    Some(worktree) => InboxCommand::ChooseWorktree {
                        row: worktree.row.clone(),
                    },
                    None => return,
                },
                MenuInput::Close => InboxCommand::CloseNotAdopted,
            };
            run(command, window, cx);
        }
    });
    let drawn_in = theme.clone();
    let lines = Lines {
        names: worktrees
            .iter()
            .map(|worktree| worktree.row.as_str().to_owned().into())
            .collect(),
        all: open.all,
        at: open.at,
        line: Rc::new(move |at| line(&worktrees[at], &drawn_in)),
        none: "No worktree has these words".into(),
    };
    Some(menu.draw(place, lines, theme, &on))
}

fn line(worktree: &WorktreeLine, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(theme.text)
                .child(worktree.name.clone()),
        )
        .children(worktree.branch.as_ref().map(|branch| {
            div()
                .min_w_0()
                .truncate()
                .text_color(theme.muted)
                .child(branch.clone())
        }))
        .child(div().flex_1())
        .children(
            worktree
                .adopting
                .then(|| div().flex_none().text_color(theme.muted).child("adopting…")),
        )
        .children(worktree.unread.then(|| tiles::unread_dot(theme)))
}
