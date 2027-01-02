//! What somebody wrote in Markdown, drawn block by block with gpui.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, Div, Font, FontStyle, FontWeight, Hsla, InteractiveText, Pixels, SharedString,
    StrikethroughStyle, StyledText, TextRun, UnderlineStyle, Window, canvas, div, fill, font,
    linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use gpui_component::tooltip::Tooltip;
use komrade_hq_theme::Theme;

use crate::{Block, From, Marker, Span, WebPage, What};

/// What a click on a link does.
pub type Opens = Rc<dyn Fn(WebPage, &mut Window, &mut App)>;

/// How far one step sets a block in.
const INDENT: f32 = 18.;

/// How wide the shade is at the side that code goes on to.
const SHADE: Pixels = px(28.);

/// What the blocks are drawn with.
#[derive(Clone, Copy)]
pub struct Drawn<'a> {
    pub theme: &'a Theme,
    /// The colour of its words, and how strong they are.
    pub colour: Hsla,
    pub weight: FontWeight,
    /// The colour behind code.
    pub ground: Hsla,
    /// What stands over each block of code, in quiet letters.
    pub over_code: Option<&'static str>,
    pub opens: &'a Opens,
}

/// One block, whose `id` names it among the others in the window.
pub fn block(id: &str, block: &Block, look: &Drawn<'_>) -> Div {
    let theme = look.theme;
    let colour = match block.from {
        From::TheWriter => look.colour,
        From::Quoted => theme.muted,
    };
    let words = |text: &[Span], weight| line(id, text, colour, weight, look);
    let drawn = match &block.what {
        What::Text(text) => div().child(words(text, look.weight)),
        What::Heading(text) => div()
            .pt(px(6.))
            .text_size(px(15.))
            .child(words(text, FontWeight::SEMIBOLD)),
        What::Item { marker, text } => div()
            .flex()
            .gap(px(8.))
            .child(
                div()
                    .flex_none()
                    .text_color(theme.muted)
                    .child(sign(*marker)),
            )
            .child({
                let name = format!("{id}-words");
                let words = words(text, look.weight);
                div().min_w_0().debug_selector(move || name).child(words)
            }),
        // Its lines are never broken: what is wider than its room is scrolled to.
        What::Code(code) => {
            let ground = look.ground;
            let (box_of, lines_of) = (id.to_owned(), id.to_owned());
            let lines = div()
                .relative()
                .flex_none()
                .whitespace_nowrap()
                .debug_selector(move || format!("{lines_of}-lines"))
                .child(code.as_str().to_owned())
                .child(fades_where_it_goes_on(ground));
            let scrolls = div()
                .id(SharedString::from(format!("{id}-code")))
                .debug_selector(move || format!("{box_of}-code"))
                .flex()
                .w_full()
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .p(px(10.))
                .rounded(px(7.))
                .bg(ground)
                .font_family(theme.mono.clone())
                .text_size(theme.code_size)
                .text_color(theme.text_2)
                .child(lines);
            let says = look.over_code.map(|says| {
                div()
                    .pb(px(3.))
                    .text_size(theme.small_size)
                    .text_color(theme.faint)
                    .child(says)
            });
            div().children(says).child(scrolls)
        }
        What::Columns(cells) => cells_of(id, cells, FontWeight::SEMIBOLD, colour, look),
        What::Row(cells) => cells_of(id, cells, look.weight, colour, look),
        What::Rule => div().my(px(6.)).h(px(1.)).bg(theme.line),
    };
    let quoted = block.from == From::Quoted;
    let name = id.to_owned();
    div()
        .debug_selector(move || name)
        .ml(px(INDENT * block.indent as f32))
        .when(quoted, |it| {
            it.pl(px(10.)).border_l_2().border_color(theme.line_2)
        })
        .child(drawn)
}

/// A shade at the side of a box that what is in it goes on to. It is as large as what is in the box, and `ground` is the
/// colour of the box.
fn fades_where_it_goes_on(ground: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |lines, (), window, _| {
            let room = window.content_mask().bounds;
            let sides = Sides::of(lines.left()..lines.right(), room.left()..room.right());
            let shaded = |left, angle| {
                let at = point(left, lines.top());
                let from = linear_color_stop(ground, 0.);
                let to = linear_color_stop(ground.opacity(0.), 1.);
                let wide = size(SHADE, lines.size.height);
                fill(Bounds::new(at, wide), linear_gradient(angle, from, to))
            };
            if sides.left {
                window.paint_quad(shaded(room.left(), 90.));
            }
            if sides.right {
                window.paint_quad(shaded(room.right() - SHADE, 270.));
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The sides at which lines go on out of their box.
#[derive(Debug, PartialEq, Eq)]
struct Sides {
    left: bool,
    right: bool,
}

impl Sides {
    fn of(lines: Range<Pixels>, room: Range<Pixels>) -> Self {
        Self {
            left: lines.start < room.start,
            right: lines.end > room.end,
        }
    }
}

/// What stands before a line of a list. A number has the room of two digits, whatever the letters are, so that the words
/// of a list begin under each other.
fn sign(marker: Marker) -> Div {
    match marker {
        Marker::Bullet => div().child("•"),
        Marker::Number(number) => {
            let number = format!("{number}.");
            let room = "0".repeat((number.len() - 1).max(2)) + ".";
            div()
                .relative()
                .child(div().invisible().child(room))
                .child(div().absolute().top_0().right_0().child(number))
        }
        Marker::ToDo => div().child("☐"),
        Marker::Done => div().child("☑"),
    }
}

/// A row of a table, whose cells are as wide as each other.
fn cells_of(
    id: &str,
    cells: &[Vec<Span>],
    weight: FontWeight,
    colour: Hsla,
    look: &Drawn<'_>,
) -> Div {
    let cell = |(at, text): (usize, &Vec<Span>)| {
        let words = line(&format!("{id}-{at}"), text, colour, weight, look);
        div().flex_1().min_w_0().child(words)
    };
    div()
        .flex()
        .gap(px(12.))
        .py(px(3.))
        .border_b_1()
        .border_color(look.theme.line)
        .children(cells.iter().enumerate().map(cell))
}

/// Words with their marks. A click on a link opens its page, and the mouse on it says which one that is.
fn line(
    id: &str,
    text: &[Span],
    colour: Hsla,
    weight: FontWeight,
    look: &Drawn<'_>,
) -> InteractiveText {
    let theme = look.theme;
    let mut says = String::new();
    let mut runs = Vec::new();
    let mut links = Vec::new();
    let mut pages: Vec<WebPage> = Vec::new();
    for span in text {
        let start = says.len();
        says.push_str(span.text.as_str());
        if let Some(page) = &span.page {
            links.push(start..says.len());
            pages.push(page.clone());
        }
        runs.push(run_of(span, colour, weight, theme));
    }
    let opens = Rc::clone(look.opens);
    let of_a_click = pages.clone();
    let (ranges, says) = (links.clone(), SharedString::from(says));
    InteractiveText::new(
        SharedString::from(id.to_owned()),
        StyledText::new(says).with_runs(runs),
    )
    .on_click(links, move |at, window, cx| {
        // The row under it would go there too, and does something else with a click.
        cx.stop_propagation();
        if let Some(page) = of_a_click.get(at).cloned() {
            opens(page, window, cx);
        }
    })
    .tooltip(move |character, window, cx| {
        let at = ranges.iter().position(|it| it.contains(&character))?;
        let page = SharedString::from(pages.get(at)?.as_str().to_owned());
        Some(Tooltip::new(page).build(window, cx))
    })
}

fn run_of(span: &Span, colour: Hsla, weight: FontWeight, theme: &Theme) -> TextRun {
    let style = span.style;
    let family = if style.code { &theme.mono } else { &theme.sans };
    let colour = if span.page.is_some() {
        theme.accent_text
    } else {
        colour
    };
    TextRun {
        len: span.text.as_str().len(),
        font: Font {
            weight: if style.strong {
                FontWeight::BOLD
            } else {
                weight
            },
            style: if style.emphasis {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            },
            ..font(family.clone())
        },
        color: colour,
        background_color: style.code.then_some(theme.raised),
        underline: None::<UnderlineStyle>,
        strikethrough: style.struck.then(|| StrikethroughStyle {
            thickness: px(1.),
            color: Some(colour),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_goes_on_at_the_sides_that_it_is_scrolled_from_or_too_wide_for() {
        let room = px(10.)..px(110.);
        let of = |start, end| {
            let sides = Sides::of(px(start)..px(end), room.clone());
            (sides.left, sides.right)
        };
        assert_eq!(of(20., 100.), (false, false));
        assert_eq!(of(20., 300.), (false, true));
        assert_eq!(of(-50., 200.), (true, true));
        assert_eq!(of(-180., 100.), (true, false));
    }
}
