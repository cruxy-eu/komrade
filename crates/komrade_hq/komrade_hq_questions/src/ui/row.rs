//! One row of the narrow list, next to the question that I am at.

use std::rc::Rc;

use crate::answers::{AnswerIs, MyAnswer};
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
    let run_of_it = run;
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
        .id(name_of(&id))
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
    let mine = row.mine.as_ref();
    let said =
        mine.and_then(|it| words::mine(&row.question, it, around.clock.now, around.clock.zone));
    if let (Some(mine), Some((says, is))) = (mine, said) {
        let undo = undo(row, mine, theme, run_of_it);
        let says = div().flex_1().min_w_0().truncate().child(says);
        let is_an_answer = matches!(mine.is, AnswerIs::Held(_) | AnswerIs::MayBeSent { .. });
        return line
            .h(px(HEIGHT))
            .child(says.when(is_an_answer, |it| it.text_color(theme.green)))
            .child(quiet(is))
            .children(undo);
    }
    let icon = match row.is_open() {
        true => icon_of(row.question.kind(), theme),
        false => Some((Icon::Tick, theme.green)),
    };
    match &row.is {
        RowIs::Decided(ended) => line
            .min_h(px(DECIDED_HEIGHT))
            .py(px(6.))
            .child(title)
            .child(quiet(words::answered_at(ended, around.clock.zone))),
        // One that I answered is over for me, also when it left the list since.
        RowIs::Open { .. } | RowIs::Left if row.mine.is_some() || row.is != RowIs::Left => line
            .h(px(HEIGHT))
            .child(
                title
                    .truncate()
                    .when(!row.is_open(), |it| it.opacity(DIMMED)),
            )
            .children(icon.map(|(icon, colour)| icon.in_colour(colour)))
            .child(quiet(words::who(row, &view.names))),
        RowIs::Open { .. } | RowIs::Left => line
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
        Kind::Plan => Some((Icon::Plan, theme.muted)),
        Kind::Permission | Kind::SomethingElse => Some((Icon::Session, theme.muted)),
        Kind::Alarm => Some((Icon::Alert, theme.orange)),
    }
}

/// It is named after its question, so a press that began on another one is no click on this one.
pub(super) fn name_of(id: &ItemId) -> SharedString {
    let name = match id {
        ItemId::Question(question) => format!("question:{}", question.as_str()),
        ItemId::Terminal { session, helper } => {
            let helper = helper.as_deref().unwrap_or_default();
            format!("terminal:{session}:{helper}")
        }
    };
    name.into()
}

/// What takes `mine` back, for as long as it can be.
pub(super) fn undo(
    row: &RowView,
    mine: &MyAnswer,
    theme: &Theme,
    run: &Run,
) -> Option<Stateful<Div>> {
    if !matches!(mine.is, AnswerIs::Held(_) | AnswerIs::Later { .. }) {
        return None;
    }
    let run = Rc::clone(run);
    let id = row.question.id.clone();
    let bright = theme.text;
    let undo = div()
        .id("undo")
        .flex_none()
        .text_color(theme.text_2)
        .hover(move |style| style.text_color(bright))
        .on_click(once(move |window, cx| {
            // The row under it would go to the question.
            cx.stop_propagation();
            run(QuestionsCommand::TakeBack(id.clone()), window, cx);
        }))
        .child("Undo");
    Some(undo)
}
