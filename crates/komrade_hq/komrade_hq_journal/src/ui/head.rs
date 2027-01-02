//! The head of the place: its name, whether it lists the facts or everything, and the field of the words.

use std::rc::Rc;

use gpui::{AnyElement, Div, FontWeight, Stateful, div, prelude::*, px};
use komrade_hq_shell::{Clock, Focus, bound_to};
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::HEAD_HEIGHT;
use komrade_hq_theme::search_field::{FieldKey, search_field};

use super::meter::meters;
use super::{JournalPane, MARGIN, Run};
use crate::commands::FIELD_KEYS;
use crate::filter::Shown;
use crate::state::{JournalCommand, JournalView};
use crate::words;

/// The width of the field of the words. In a small window it gives way.
const WORDS_WIDTH: f32 = 230.;
const LEAST_WORDS: f32 = 110.;

/// The head, with `before` at its left, and `says` at its right.
pub(super) fn head(
    pane: &JournalPane,
    before: Option<AnyElement>,
    says: Option<Div>,
    view: &JournalView,
    clock: Clock,
    theme: &Theme,
    run: &Run,
) -> Div {
    let of_the_field = Rc::clone(run);
    let field = search_field(&pane.words, theme, move |key, window, cx| {
        let key = match key {
            FieldKey::Escape => "escape",
            FieldKey::Enter => "enter",
            FieldKey::Down => "down",
        };
        if let Some(command) = bound_to(&FIELD_KEYS, key, Focus::TextInPlace) {
            of_the_field(command, window, cx);
        }
    });
    let shown = [Shown::Facts, Shown::Everything];
    let shown = shown.map(|it| tab(it, view.filter.of_the_journal(), theme, run));
    div()
        .h(px(HEAD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(14.))
        .pl(px(if before.is_some() { 0. } else { MARGIN }))
        .pr(px(MARGIN))
        .children(before)
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::SEMIBOLD)
                .child("Journal"),
        )
        .child(div().flex_none().flex().gap(px(4.)).children(shown))
        .child(
            field
                .debug_selector(|| "words-of-the-journal".to_owned())
                .w(px(WORDS_WIDTH))
                .min_w(px(LEAST_WORDS)),
        )
        .child(meters(view, clock, theme, run))
        .children(says)
}

fn tab(of: Shown, shown: Option<Shown>, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let name = words::shown(of);
    let text = theme.text;
    div()
        .id(name)
        .debug_selector(move || format!("shown:{name}"))
        .occlude()
        .h(px(28.))
        .flex()
        .items_center()
        .px(px(10.))
        .rounded(px(7.))
        .cursor_pointer()
        .map(|it| match shown == Some(of) {
            true => it.bg(theme.select).text_color(theme.text),
            false => it
                .text_color(theme.muted)
                .hover(move |style| style.text_color(text)),
        })
        .on_click(move |_, window, cx| run(JournalCommand::Show(of), window, cx))
        .child(name)
}
