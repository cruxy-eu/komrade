//! One row of the list. The list is to become a table: then this part gives way to its columns, and nothing else does.

use std::rc::Rc;

use gpui::{Div, Hsla, SharedString, Stateful, div, prelude::*, px};
use komrade_hq_theme::bits::once;
use komrade_hq_theme::{Icon, Theme};

use super::{Around, DIMMED, Run};
use crate::question::{ItemId, Kind};
use crate::state::{QuestionsCommand, QuestionsView, RowIs, RowView};
use crate::words;

const HEIGHT: f32 = 34.;

/// A row of what is decided has room for two lines of its question.
const DECIDED_HEIGHT: f32 = 44.;

pub(super) fn row(
    row: &RowView,
    is_at: bool,
    view: &QuestionsView,
    around: &Around,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let id = row.question.id.clone();
    // It is named after its question, so a press that began on another one is no click on this one.
    let name = match &id {
        ItemId::Question(question) => format!("question:{}", question.as_str()),
        ItemId::Terminal(session) => format!("terminal:{session}"),
    };
    let run = Rc::clone(run);
    let hover = theme.hover;
    let title = div().flex_1().min_w_0().child(words::title(&row.question));
    let quiet = |says: String| {
        div()
            .flex_none()
            .max_w(px(110.))
            .truncate()
            .text_size(px(12.5))
            .text_color(theme.muted)
            .child(says)
    };
    let line = div()
        .id(SharedString::from(name))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(9.))
        .px(px(10.))
        .rounded(px(7.))
        .cursor_pointer()
        .on_click(once(move |window, cx| {
            run(QuestionsCommand::GoTo(id.clone()), window, cx);
        }))
        .map(|it| match is_at {
            true => it.bg(theme.select).text_color(theme.text),
            false => it
                .text_color(theme.text_2)
                .hover(move |style| style.bg(hover)),
        });
    match &row.is {
        RowIs::Decided(ended) => line
            .min_h(px(DECIDED_HEIGHT))
            .py(px(6.))
            .child(title)
            .child(quiet(words::time(ended.at, around.zone))),
        RowIs::Open { sent, .. } => {
            let icon = match sent {
                Some(_) => Some((Icon::Tick, theme.green)),
                None => icon_of(row.question.kind(), theme),
            };
            line.h(px(HEIGHT))
                .child(title.truncate())
                .children(icon.map(|(icon, colour)| icon.in_colour(colour)))
                .child(quiet(words::who(row, &view.names)))
        }
        RowIs::Left => line
            .h(px(HEIGHT))
            .opacity(DIMMED)
            .child(title.truncate())
            .child(quiet(words::who(row, &view.names))),
    }
}

/// What tells it from a question that I answer with a number.
fn icon_of(kind: Kind, theme: &Theme) -> Option<(Icon, Hsla)> {
    match kind {
        Kind::Question => None,
        Kind::Final => Some((Icon::Lock, theme.muted)),
        Kind::Plan => Some((Icon::File, theme.muted)),
        Kind::Permission | Kind::SomethingElse => Some((Icon::Session, theme.muted)),
        Kind::Alarm => Some((Icon::Alert, theme.orange)),
    }
}
