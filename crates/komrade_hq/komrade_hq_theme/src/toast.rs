//! The toasts: small cards over the window and its palette, at the right, which take no room from anything and no keys.
//!
//! They are drawn from what their owner holds, and tell it what the mouse does with them.

use std::rc::Rc;

use gpui::{
    App, Div, FontWeight, IntoElement, MouseButton, SharedString, Stateful, Window, deferred, div,
    prelude::*, px,
};

use crate::icons::Icon;
use crate::theme::Theme;

const WIDTH: f32 = 360.;

/// The colour of a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Failed,
    Warning,
    Done,
}

/// One toast. It has no `Debug`, since it may show what I wrote.
#[derive(Clone, PartialEq, Eq)]
pub struct Card {
    /// What names it among the others.
    pub id: u64,
    pub tone: Tone,
    pub title: SharedString,
    pub reason: SharedString,
    /// The line over its button, which is cut where the card ends.
    pub over_the_button: Option<SharedString>,
    /// What its button says, when it has one.
    pub button: Option<SharedString>,
}

/// What the mouse did with a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardInput {
    MouseOn,
    MouseOff,
    Dismiss,
    /// Its button was pressed.
    Press,
}

/// What an input of the card of this ID does.
pub type OnCardInput = Rc<dyn Fn(u64, CardInput, &mut Window, &mut App)>;

/// Where the cards are, at the right of what they are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    Top,
    Bottom,
}

/// The cards above each other, the last one at the bottom, in `corner` over what they are in.
pub fn toasts(
    cards: Vec<Card>,
    corner: Corner,
    theme: &Theme,
    on: &OnCardInput,
) -> impl IntoElement + use<> {
    let cards = div()
        .absolute()
        .right(px(14.))
        .map(|it| match corner {
            Corner::Top => it.top(px(14.)),
            Corner::Bottom => it.bottom(px(14.)),
        })
        .w(px(WIDTH))
        .flex()
        .flex_col()
        .gap(px(8.))
        .children(cards.into_iter().map(|it| card(it, theme, on)));
    // After the palette, which is over the window too.
    deferred(cards).with_priority(2)
}

fn card(card: Card, theme: &Theme, on: &OnCardInput) -> Stateful<Div> {
    let id = card.id;
    let colour = match card.tone {
        Tone::Failed => theme.red,
        Tone::Warning => theme.orange,
        Tone::Done => theme.green,
    };
    let does = |input: CardInput| {
        let on = Rc::clone(on);
        move |window: &mut Window, cx: &mut App| on(id, input, window, cx)
    };
    let (mouse_on, mouse_off) = (does(CardInput::MouseOn), does(CardInput::MouseOff));
    let (dismiss, press) = (does(CardInput::Dismiss), does(CardInput::Press));
    let bright = theme.text;
    div()
        .id(("toast", id))
        .debug_selector(move || format!("toast:{id}"))
        // What is under a card gets no click and no scroll through it, and the keys stay where they are.
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_hover(move |hovered, window, cx| match hovered {
            true => mouse_on(window, cx),
            false => mouse_off(window, cx),
        })
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(theme.line_2)
        .bg(theme.overlay)
        .shadow_lg()
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colour)
                        .child(card.title),
                )
                .child(
                    div()
                        .id("dismiss")
                        .flex_none()
                        .p(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|style| style.bg(theme.hover))
                        .on_click(move |_, window, cx| dismiss(window, cx))
                        .child(Icon::Cross.in_colour(theme.muted)),
                ),
        )
        .child(
            div()
                .text_size(theme.small_size)
                .text_color(theme.text_2)
                .child(card.reason),
        )
        .children(card.over_the_button.map(|line| {
            div()
                .mt(px(4.))
                .pl(px(8.))
                .border_l_2()
                .border_color(theme.line_2)
                .text_size(theme.small_size)
                .text_color(theme.text)
                .truncate()
                .child(line)
        }))
        .children(card.button.map(|label| {
            div().mt(px(4.)).flex().child(
                div()
                    .id("press")
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(theme.line_2)
                    .bg(theme.raised)
                    .text_size(theme.small_size)
                    .text_color(theme.text_2)
                    .cursor_pointer()
                    .hover(move |style| style.text_color(bright))
                    .on_click(move |_, window, cx| press(window, cx))
                    .child(label),
            )
        }))
}
