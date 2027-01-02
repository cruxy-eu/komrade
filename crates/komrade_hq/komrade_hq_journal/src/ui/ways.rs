//! The buttons that lead from an open entry to what it is about.

use std::rc::Rc;

use gpui::{Div, Stateful, div, prelude::*, px};
use komrade_hq_theme::bits::once;
use komrade_hq_theme::{Icon, Theme};

use super::Run;
use super::conversation::heading;
use crate::state::JournalCommand;
use crate::ways::Way;
use crate::words;

pub(super) fn ways(ways: &[Way], theme: &Theme, run: &Run) -> Option<Div> {
    (!ways.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .items_start()
            .pt(px(12.))
            .child(heading("Go to"))
            .children(ways.iter().map(|way| button(*way, theme, run)))
    })
}

fn button(way: Way, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let (id, icon) = match way {
        Way::Safehouse => ("go-to-the-safehouse", Icon::WalkieTalkie),
        Way::Session => ("go-to-the-session", Icon::Session),
        Way::Changes => ("go-to-the-changes", Icon::PullRequest),
        Way::Workspace => ("go-to-the-workspace", Icon::Stack),
    };
    let hover = theme.hover;
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .px(px(8.))
        .py(px(4.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(6.))
        .cursor_pointer()
        .text_color(theme.text_2)
        .hover(move |style| style.bg(hover))
        .child(icon.in_colour(theme.muted))
        .child(words::leads(way))
        .on_click(once(move |window, cx| {
            run(JournalCommand::GoTo(way), window, cx);
        }))
}
